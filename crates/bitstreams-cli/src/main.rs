use bitstreams_core::adat::{decode_adat_bits, encode_adat_bits, SmuxMode, ADAT_WIRE_SAMPLE_BITS};
use bitstreams_core::format::{
    checksum_xor32, read_bits_packed, read_metadata, write_bits_packed, write_metadata, write_report,
    Protocol, StreamMetadata,
};
use bitstreams_core::pattern::parse_pattern_bytes;
use bitstreams_core::spdif::{
    decode_bmc_line_samples, encode_bmc_line_samples, parse_spdif_raw_bits, pcm_to_spdif_raw_bits,
};
use bitstreams_core::validate::{validate_against_pattern, validate_against_wav};
use bitstreams_core::wav::{read_wav_pcm, write_wav_pcm, PcmData};
use clap::{Args, Parser, Subcommand};
use serde_json::json;
use std::path::PathBuf;

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
        Commands::Gen { cmd } => run_gen(cmd),
        Commands::Parse { cmd } => run_parse(cmd),
        Commands::Validate(args) => run_validate(args),
    }
}

#[derive(Parser, Debug)]
#[command(name = "bitstreams")]
#[command(about = "ADAT/SPDIF bitstream generation and validation for FPGA test workflows")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    Gen {
        #[command(subcommand)]
        cmd: GenCommands,
    },
    Parse {
        #[command(subcommand)]
        cmd: ParseCommands,
    },
    Validate(ValidateArgs),
}

#[derive(Subcommand, Debug)]
enum GenCommands {
    Adat(GenAudioArgs),
    SpdifRaw(GenAudioArgs),
    SpdifBmc(GenSpdifBmcArgs),
}

#[derive(Subcommand, Debug)]
enum ParseCommands {
    Adat(ParseAdatArgs),
    SpdifRaw(ParseArgs),
    SpdifBmc(ParseBmcArgs),
}

#[derive(Args, Debug)]
struct GenAudioArgs {
    #[arg(long)]
    input_wav: Option<PathBuf>,
    #[arg(long)]
    pattern: Option<String>,
    #[arg(long, default_value_t = 1024)]
    frames: usize,
    #[arg(long, default_value_t = 2)]
    channels: usize,
    #[arg(long, default_value_t = 48000)]
    sample_rate: u32,
    #[arg(long, default_value_t = 24)]
    sample_bits: u8,
    #[arg(long, default_value = "none")]
    smux: String,
    #[arg(long)]
    out_bin: PathBuf,
    #[arg(long)]
    out_meta: PathBuf,
}

#[derive(Args, Debug)]
struct GenSpdifBmcArgs {
    #[arg(long)]
    input_raw_bin: PathBuf,
    #[arg(long)]
    input_raw_meta: PathBuf,
    #[arg(long, default_value_t = 10_000_000.0)]
    line_fs: f64,
    #[arg(long)]
    out_bin: PathBuf,
    #[arg(long)]
    out_meta: PathBuf,
}

#[derive(Args, Debug)]
struct ParseArgs {
    #[arg(long)]
    in_bin: PathBuf,
    #[arg(long)]
    in_meta: PathBuf,
    #[arg(long)]
    out_wav: Option<PathBuf>,
}

#[derive(Args, Debug)]
struct ParseAdatArgs {
    #[arg(long)]
    in_bin: PathBuf,
    #[arg(long)]
    in_meta: PathBuf,
    #[arg(long)]
    out_wav: Option<PathBuf>,
    #[arg(long)]
    out_sample_bits: Option<u8>,
    #[arg(long)]
    out_channels: Option<String>,
}

#[derive(Args, Debug)]
struct ParseBmcArgs {
    #[arg(long)]
    in_bin: PathBuf,
    #[arg(long)]
    in_meta: PathBuf,
    #[arg(long)]
    out_wav: Option<PathBuf>,
    #[arg(long)]
    out_raw_bin: Option<PathBuf>,
    #[arg(long)]
    out_raw_meta: Option<PathBuf>,
}

#[derive(Args, Debug)]
struct ValidateArgs {
    #[arg(long)]
    protocol: String,
    #[arg(long)]
    in_bin: PathBuf,
    #[arg(long)]
    in_meta: PathBuf,
    #[arg(long)]
    against_pattern: Option<String>,
    #[arg(long)]
    against_wav: Option<PathBuf>,
    #[arg(long)]
    report_json: PathBuf,
    #[arg(long, default_value_t = false)]
    continue_on_error: bool,
}

fn run_gen(cmd: GenCommands) -> Result<(), String> {
    match cmd {
        GenCommands::Adat(args) => {
            let pcm = load_pcm_input(&args)?;
            let smux = SmuxMode::from_str(&args.smux)?;
            let bits = encode_adat_bits(&pcm.interleaved, pcm.channels, pcm.sample_bits, smux)?;
            let smux_factor = smux.factor();
            if !pcm.frames.is_multiple_of(smux_factor) {
                return Err(format!(
                    "source frame count {} must be divisible by smux factor {}",
                    pcm.frames, smux_factor
                ));
            }
            let wire_frame_count = pcm.frames / smux_factor;

            write_bits_packed(&args.out_bin, &bits)?;
            let md = StreamMetadata {
                protocol: Protocol::Adat,
                sample_rate_hz: pcm.sample_rate_hz,
                channels: pcm.channels as u8,
                sample_bits: ADAT_WIRE_SAMPLE_BITS,
                frame_count: wire_frame_count as u64,
                smux: Some(smux.as_str().to_string()),
                bit_rate_hz: None,
                line_sample_rate_hz: None,
                options: json!({
                    "adat_format": "strict-v2",
                    "bit_len": bits.len(),
                    "smux_factor": smux_factor,
                    "source_sample_bits": pcm.sample_bits,
                    "source_frame_count": pcm.frames,
                    "source_channel_count": pcm.channels,
                }),
                checksum_xor32: checksum_xor32(&bitstreams_core::format::pack_bits(&bits)),
            };
            write_metadata(&args.out_meta, &md)
        }
        GenCommands::SpdifRaw(args) => {
            let mut pcm = load_pcm_input(&args)?;
            if pcm.channels != 2 {
                return Err("SPDIF raw generation requires 2 channels".to_string());
            }
            if pcm.sample_bits == 16 {
                for s in &mut pcm.interleaved {
                    *s &= 0xFFFF;
                }
            }
            let bits = pcm_to_spdif_raw_bits(&pcm.interleaved, pcm.channels, pcm.sample_bits)?;
            let bit_rate = 64.0 * pcm.sample_rate_hz as f64;

            write_bits_packed(&args.out_bin, &bits)?;
            let md = StreamMetadata {
                protocol: Protocol::SpdifRaw,
                sample_rate_hz: pcm.sample_rate_hz,
                channels: pcm.channels as u8,
                sample_bits: pcm.sample_bits,
                frame_count: pcm.frames as u64,
                smux: None,
                bit_rate_hz: Some(bit_rate),
                line_sample_rate_hz: None,
                options: json!({
                    "bit_len": bits.len(),
                }),
                checksum_xor32: checksum_xor32(&bitstreams_core::format::pack_bits(&bits)),
            };
            write_metadata(&args.out_meta, &md)
        }
        GenCommands::SpdifBmc(args) => {
            let raw_md = read_metadata(&args.input_raw_meta)?;
            if !matches!(raw_md.protocol, Protocol::SpdifRaw) {
                return Err("input_raw_meta must describe spdif-raw protocol".to_string());
            }
            let raw_bit_len = raw_md
                .options
                .get("bit_len")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| "spdif-raw metadata missing options.bit_len".to_string())?
                as usize;

            let raw_bits = read_bits_packed(&args.input_raw_bin, raw_bit_len)?;
            let bit_rate = raw_md
                .bit_rate_hz
                .ok_or_else(|| "spdif-raw metadata missing bit_rate_hz".to_string())?;
            let line_bits = encode_bmc_line_samples(&raw_bits, bit_rate, args.line_fs)?;

            write_bits_packed(&args.out_bin, &line_bits)?;
            let md = StreamMetadata {
                protocol: Protocol::SpdifBmc,
                sample_rate_hz: raw_md.sample_rate_hz,
                channels: 1,
                sample_bits: 1,
                frame_count: raw_md.frame_count,
                smux: None,
                bit_rate_hz: Some(bit_rate),
                line_sample_rate_hz: Some(args.line_fs),
                options: json!({
                    "line_bit_len": line_bits.len(),
                    "raw_bit_len": raw_bit_len,
                }),
                checksum_xor32: checksum_xor32(&bitstreams_core::format::pack_bits(&line_bits)),
            };
            write_metadata(&args.out_meta, &md)
        }
    }
}

fn run_parse(cmd: ParseCommands) -> Result<(), String> {
    match cmd {
        ParseCommands::Adat(args) => {
            let md = read_metadata(&args.in_meta)?;
            if !matches!(md.protocol, Protocol::Adat) {
                return Err("metadata protocol is not adat".to_string());
            }
            let adat_format = md.options.get("adat_format").and_then(|v| v.as_str());
            if adat_format != Some("strict-v2") {
                return Err("ADAT metadata format must be strict-v2".to_string());
            }
            let smux = SmuxMode::from_str(md.smux.as_deref().unwrap_or("none"))?;
            ensure_adat_smux_factor_matches_metadata(&md, smux)?;
            let out_sample_bits = args
                .out_sample_bits
                .or_else(|| md.options.get("source_sample_bits").and_then(|v| v.as_u64()).map(|v| v as u8))
                .unwrap_or(24);
            if out_sample_bits != 16 && out_sample_bits != 24 {
                return Err("ADAT out_sample_bits must be 16 or 24".to_string());
            }
            let per_frame_bits = 10 + 8 * ADAT_WIRE_SAMPLE_BITS as usize;
            let bit_len = md
                .options
                .get("bit_len")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .unwrap_or((md.frame_count as usize) * per_frame_bits);
            let bits = read_bits_packed(&args.in_bin, bit_len)?;
            let decoded = decode_adat_bits(&bits, md.frame_count as usize, out_sample_bits, smux)?;

            if let Some(out) = args.out_wav {
                let selected = parse_channel_selection(args.out_channels.as_deref(), decoded.channels)?;
                let selected_samples =
                    extract_selected_channels(&decoded.interleaved, decoded.channels, &selected)?;
                write_wav_pcm(
                    &out,
                    &PcmData {
                        sample_rate_hz: md.sample_rate_hz,
                        channels: selected.len(),
                        sample_bits: decoded.sample_bits,
                        frames: decoded.frame_count,
                        interleaved: selected_samples,
                    },
                )?;
            }
            Ok(())
        }
        ParseCommands::SpdifRaw(args) => {
            let md = read_metadata(&args.in_meta)?;
            if !matches!(md.protocol, Protocol::SpdifRaw) {
                return Err("metadata protocol is not spdif-raw".to_string());
            }
            let bit_len = md
                .options
                .get("bit_len")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| "spdif-raw metadata missing options.bit_len".to_string())?
                as usize;

            let bits = read_bits_packed(&args.in_bin, bit_len)?;
            let decoded = parse_spdif_raw_bits(&bits, md.sample_bits)?;
            if !decoded.errors.is_empty() {
                return Err(decoded.errors.join("; "));
            }

            if let Some(out) = args.out_wav {
                write_wav_pcm(
                    &out,
                    &PcmData {
                        sample_rate_hz: md.sample_rate_hz,
                        channels: decoded.channels,
                        sample_bits: decoded.sample_bits,
                        frames: decoded.frames,
                        interleaved: decoded.interleaved,
                    },
                )?;
            }
            Ok(())
        }
        ParseCommands::SpdifBmc(args) => {
            let md = read_metadata(&args.in_meta)?;
            if !matches!(md.protocol, Protocol::SpdifBmc) {
                return Err("metadata protocol is not spdif-bmc".to_string());
            }
            let line_len = md
                .options
                .get("line_bit_len")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| "spdif-bmc metadata missing options.line_bit_len".to_string())?
                as usize;
            let raw_bit_len = md
                .options
                .get("raw_bit_len")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let bit_rate = md
                .bit_rate_hz
                .ok_or_else(|| "spdif-bmc metadata missing bit_rate_hz".to_string())?;
            let line_fs = md
                .line_sample_rate_hz
                .ok_or_else(|| "spdif-bmc metadata missing line_sample_rate_hz".to_string())?;

            let samples = read_bits_packed(&args.in_bin, line_len)?;
            let (raw_bits, errs) = decode_bmc_line_samples(&samples, bit_rate, line_fs, raw_bit_len)?;
            if !errs.is_empty() {
                return Err(errs.join("; "));
            }

            let decoded = parse_spdif_raw_bits(&raw_bits, 24).or_else(|_| parse_spdif_raw_bits(&raw_bits, 16))?;
            if !decoded.errors.is_empty() {
                return Err(decoded.errors.join("; "));
            }

            if let Some(out) = args.out_wav {
                write_wav_pcm(
                    &out,
                    &PcmData {
                        sample_rate_hz: md.sample_rate_hz,
                        channels: decoded.channels,
                        sample_bits: decoded.sample_bits,
                        frames: decoded.frames,
                        interleaved: decoded.interleaved.clone(),
                    },
                )?;
            }

            if let (Some(raw_bin), Some(raw_meta)) = (args.out_raw_bin, args.out_raw_meta) {
                write_bits_packed(&raw_bin, &raw_bits)?;
                write_metadata(
                    &raw_meta,
                    &StreamMetadata {
                        protocol: Protocol::SpdifRaw,
                        sample_rate_hz: md.sample_rate_hz,
                        channels: 2,
                        sample_bits: decoded.sample_bits,
                        frame_count: decoded.frames as u64,
                        smux: None,
                        bit_rate_hz: Some(64.0 * md.sample_rate_hz as f64),
                        line_sample_rate_hz: None,
                        options: json!({"bit_len": raw_bits.len()}),
                        checksum_xor32: checksum_xor32(&bitstreams_core::format::pack_bits(&raw_bits)),
                    },
                )?;
            }

            Ok(())
        }
    }
}

fn run_validate(args: ValidateArgs) -> Result<(), String> {
    let protocol = parse_protocol(&args.protocol)?;
    let md = read_metadata(&args.in_meta)?;
    if !same_protocol(protocol, md.protocol) {
        return Err("requested --protocol does not match metadata protocol".to_string());
    }

    let (actual_samples, strict_errors, sample_bits) = match protocol {
        Protocol::Adat => {
            let adat_format = md.options.get("adat_format").and_then(|v| v.as_str());
            if adat_format != Some("strict-v2") {
                return Err("ADAT metadata format must be strict-v2".to_string());
            }
            let smux = SmuxMode::from_str(md.smux.as_deref().unwrap_or("none"))?;
            ensure_adat_smux_factor_matches_metadata(&md, smux)?;
            let decode_sample_bits = md
                .options
                .get("source_sample_bits")
                .and_then(|v| v.as_u64())
                .map(|v| v as u8)
                .unwrap_or(24);
            let per_frame_bits = 10 + 8 * ADAT_WIRE_SAMPLE_BITS as usize;
            let bit_len = md
                .options
                .get("bit_len")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .unwrap_or((md.frame_count as usize) * per_frame_bits);
            let bits = read_bits_packed(&args.in_bin, bit_len)?;
            let decoded = decode_adat_bits(&bits, md.frame_count as usize, decode_sample_bits, smux)?;
            (decoded.interleaved, Vec::new(), decoded.sample_bits)
        }
        Protocol::SpdifRaw => {
            let bit_len = md
                .options
                .get("bit_len")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| "spdif-raw metadata missing options.bit_len".to_string())?
                as usize;
            let bits = read_bits_packed(&args.in_bin, bit_len)?;
            let decoded = parse_spdif_raw_bits(&bits, md.sample_bits)?;
            (decoded.interleaved, prune_errors(decoded.errors, args.continue_on_error), decoded.sample_bits)
        }
        Protocol::SpdifBmc => {
            let line_len = md
                .options
                .get("line_bit_len")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| "spdif-bmc metadata missing options.line_bit_len".to_string())?
                as usize;
            let raw_len = md
                .options
                .get("raw_bit_len")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let bit_rate = md
                .bit_rate_hz
                .ok_or_else(|| "spdif-bmc metadata missing bit_rate_hz".to_string())?;
            let line_fs = md
                .line_sample_rate_hz
                .ok_or_else(|| "spdif-bmc metadata missing line_sample_rate_hz".to_string())?;

            let line = read_bits_packed(&args.in_bin, line_len)?;
            let (raw_bits, mut errs) = decode_bmc_line_samples(&line, bit_rate, line_fs, raw_len)?;
            let mut decoded = parse_spdif_raw_bits(&raw_bits, 24).or_else(|_| parse_spdif_raw_bits(&raw_bits, 16))?;
            errs.extend(decoded.errors.drain(..));
            (decoded.interleaved, prune_errors(errs, args.continue_on_error), decoded.sample_bits)
        }
    };

    let report = if let Some(p) = &args.against_pattern {
        validate_against_pattern(protocol, &actual_samples, sample_bits, p, &strict_errors)
    } else if let Some(wav_path) = &args.against_wav {
        let wav = read_wav_pcm(wav_path)?;
        validate_against_wav(protocol, &actual_samples, &wav, &strict_errors)
    } else {
        return Err("one of --against-pattern or --against-wav must be provided".to_string());
    };

    write_report(&args.report_json, &report)?;
    println!(
        "validation {}: compared={} errors={}",
        if report.pass { "PASS" } else { "FAIL" },
        report.compared_items,
        report.errors.len()
    );
    Ok(())
}

fn load_pcm_input(args: &GenAudioArgs) -> Result<PcmData, String> {
    if let Some(wav) = &args.input_wav {
        return read_wav_pcm(wav);
    }

    let pattern = args
        .pattern
        .as_deref()
        .ok_or_else(|| "provide --input-wav or --pattern".to_string())?;

    let bytes_per_sample = (args.sample_bits / 8) as usize;
    let total_samples = args.frames * args.channels;
    let total_bytes = total_samples * bytes_per_sample;
    let bytes = parse_pattern_bytes(pattern, total_bytes)?;

    let mut interleaved = Vec::with_capacity(total_samples);
    for chunk in bytes.chunks_exact(bytes_per_sample) {
        let v = match bytes_per_sample {
            2 => i16::from_le_bytes([chunk[0], chunk[1]]) as i32,
            3 => {
                let sign = if (chunk[2] & 0x80) != 0 { 0xFF } else { 0x00 };
                i32::from_le_bytes([chunk[0], chunk[1], chunk[2], sign])
            }
            _ => return Err("sample_bits must be 16 or 24".to_string()),
        };
        interleaved.push(v);
    }

    Ok(PcmData {
        sample_rate_hz: args.sample_rate,
        channels: args.channels,
        sample_bits: args.sample_bits,
        frames: args.frames,
        interleaved,
    })
}

fn parse_protocol(s: &str) -> Result<Protocol, String> {
    match s {
        "adat" => Ok(Protocol::Adat),
        "spdif-raw" => Ok(Protocol::SpdifRaw),
        "spdif-bmc" => Ok(Protocol::SpdifBmc),
        _ => Err("protocol must be adat|spdif-raw|spdif-bmc".to_string()),
    }
}

fn prune_errors(mut errs: Vec<String>, continue_on_error: bool) -> Vec<String> {
    if continue_on_error {
        return errs;
    }
    if errs.len() > 1 {
        errs.truncate(1);
    }
    errs
}

fn same_protocol(a: Protocol, b: Protocol) -> bool {
    matches!(
        (a, b),
        (Protocol::Adat, Protocol::Adat)
            | (Protocol::SpdifRaw, Protocol::SpdifRaw)
            | (Protocol::SpdifBmc, Protocol::SpdifBmc)
    )
}

fn ensure_adat_smux_factor_matches_metadata(md: &StreamMetadata, smux: SmuxMode) -> Result<(), String> {
    let factor = md
        .options
        .get("smux_factor")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| "ADAT metadata missing options.smux_factor".to_string())?;
    if factor as usize != smux.factor() {
        return Err(format!(
            "ADAT metadata smux mismatch: options.smux_factor={} but smux={}",
            factor,
            smux.as_str()
        ));
    }
    Ok(())
}

fn parse_channel_selection(spec: Option<&str>, available_channels: usize) -> Result<Vec<usize>, String> {
    if available_channels == 0 {
        return Err("no channels available to select".to_string());
    }
    let Some(spec) = spec else {
        return Ok((0..available_channels).collect());
    };
    if spec.trim().eq_ignore_ascii_case("all") {
        return Ok((0..available_channels).collect());
    }

    let mut selected = Vec::<usize>::new();
    for tok in spec.split(',') {
        let tok = tok.trim();
        if tok.is_empty() {
            continue;
        }
        if let Some((a, b)) = tok.split_once('-') {
            let start = a
                .trim()
                .parse::<usize>()
                .map_err(|_| format!("invalid channel in range: {tok}"))?;
            let end = b
                .trim()
                .parse::<usize>()
                .map_err(|_| format!("invalid channel in range: {tok}"))?;
            if start == 0 || end == 0 || start > end {
                return Err(format!("invalid channel range: {tok}"));
            }
            for ch in start..=end {
                push_channel(&mut selected, ch, available_channels)?;
            }
        } else {
            let ch = tok
                .parse::<usize>()
                .map_err(|_| format!("invalid channel: {tok}"))?;
            push_channel(&mut selected, ch, available_channels)?;
        }
    }
    if selected.is_empty() {
        return Err("channel selection is empty".to_string());
    }
    Ok(selected)
}

fn push_channel(selected: &mut Vec<usize>, one_based: usize, available_channels: usize) -> Result<(), String> {
    if one_based == 0 || one_based > available_channels {
        return Err(format!(
            "channel {} out of range (1..={})",
            one_based, available_channels
        ));
    }
    let zero_based = one_based - 1;
    if !selected.contains(&zero_based) {
        selected.push(zero_based);
    }
    Ok(())
}

fn extract_selected_channels(
    interleaved: &[i32],
    input_channels: usize,
    selected_channels: &[usize],
) -> Result<Vec<i32>, String> {
    if input_channels == 0 {
        return Err("input_channels must be > 0".to_string());
    }
    if !interleaved.len().is_multiple_of(input_channels) {
        return Err("interleaved input is not divisible by channel count".to_string());
    }
    let frames = interleaved.len() / input_channels;
    let mut out = Vec::with_capacity(frames * selected_channels.len());
    for f in 0..frames {
        let base = f * input_channels;
        for &ch in selected_channels {
            if ch >= input_channels {
                return Err(format!("selected channel {} out of range", ch + 1));
            }
            out.push(interleaved[base + ch]);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod cli_tests {
    use super::{extract_selected_channels, parse_channel_selection};

    #[test]
    fn parse_channels_all_default() {
        let ch = parse_channel_selection(None, 4).expect("parse");
        assert_eq!(ch, vec![0, 1, 2, 3]);
    }

    #[test]
    fn parse_channels_list_and_range() {
        let ch = parse_channel_selection(Some("2,4-5,2"), 6).expect("parse");
        assert_eq!(ch, vec![1, 3, 4]);
    }

    #[test]
    fn extract_channels_from_interleaved() {
        let interleaved = vec![
            10, 20, 30, 40, // frame 0, ch1..4
            11, 21, 31, 41, // frame 1, ch1..4
        ];
        let out = extract_selected_channels(&interleaved, 4, &[0, 2]).expect("extract");
        assert_eq!(out, vec![10, 30, 11, 31]);
    }
}
