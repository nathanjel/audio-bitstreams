use crate::args::{GenAudioArgs, GenSpdifBmcArgs, ParseArgs, ParseBmcArgs};
use crate::metadata_helpers::{
    ensure_protocol, load_pcm_input, parse_spdif_bmc_options, parse_spdif_raw_options,
    write_wav_from_decoded,
};
use bitstreams_core::format::{
    checksum_xor32_bits, read_bits_packed, read_metadata, write_bits_packed, write_metadata,
    Protocol, SpdifBmcOptions, SpdifRawOptions, StreamMetadata,
};
use bitstreams_core::spdif::{
    decode_bmc_line_samples, encode_bmc_line_samples, parse_spdif_raw_bits, pcm_to_spdif_raw_bits,
};

const SPDIF_16_UPPER_ZERO_RATIO_THRESHOLD: f64 = 0.98;
const SPDIF_16_BIT15_ONE_RATIO_THRESHOLD: f64 = 0.05;

#[derive(Debug, Clone, Copy)]
struct SpdifDepthMetrics {
    upper_zero_ratio: f64,
    bit15_one_ratio: f64,
}

fn analyze_spdif_raw_depth(raw_bits: &[u8]) -> (u8, SpdifDepthMetrics) {
    let mut subframes = 0usize;
    let mut upper_zero = 0usize;
    let mut bit15_one = 0usize;

    for chunk in raw_bits.chunks_exact(32) {
        let mut sample_word = 0u32;
        for (i, &b) in chunk[4..28].iter().enumerate() {
            sample_word |= (b as u32) << i;
        }
        if ((sample_word >> 16) & 0xFF) == 0 {
            upper_zero += 1;
        }
        if ((sample_word >> 15) & 1) == 1 {
            bit15_one += 1;
        }
        subframes += 1;
    }

    let metrics = if subframes == 0 {
        SpdifDepthMetrics {
            upper_zero_ratio: 0.0,
            bit15_one_ratio: 0.0,
        }
    } else {
        SpdifDepthMetrics {
            upper_zero_ratio: upper_zero as f64 / subframes as f64,
            bit15_one_ratio: bit15_one as f64 / subframes as f64,
        }
    };

    let preferred = if metrics.upper_zero_ratio >= SPDIF_16_UPPER_ZERO_RATIO_THRESHOLD
        && metrics.bit15_one_ratio >= SPDIF_16_BIT15_ONE_RATIO_THRESHOLD
    {
        16
    } else {
        24
    };
    (preferred, metrics)
}

fn parse_spdif_raw_with_detected_depth(
    raw_bits: &[u8],
) -> Result<
    (
        bitstreams_core::spdif::SpdifDecoded,
        SpdifDepthMetrics,
        bool,
    ),
    String,
> {
    let (preferred_bits, metrics) = analyze_spdif_raw_depth(raw_bits);
    let dec24 = parse_spdif_raw_bits(raw_bits, 24);
    let dec16 = parse_spdif_raw_bits(raw_bits, 16);

    let chosen = if preferred_bits == 16 {
        match (dec16, dec24) {
            (Ok(d16), _) => Ok((d16, true)),
            (Err(_), Ok(d24)) => Ok((d24, false)),
            (Err(e16), Err(e24)) => Err(format!(
                "SPDIF raw parse failed for both depths: 16-bit: {e16}; 24-bit: {e24}"
            )),
        }
    } else {
        match (dec24, dec16) {
            (Ok(d24), _) => Ok((d24, false)),
            (Err(_), Ok(d16)) => Ok((d16, true)),
            (Err(e24), Err(e16)) => Err(format!(
                "SPDIF raw parse failed for both depths: 24-bit: {e24}; 16-bit: {e16}"
            )),
        }
    }?;

    Ok((chosen.0, metrics, chosen.1))
}

pub fn run_gen_spdif_raw(args: GenAudioArgs) -> Result<(), String> {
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
        options: serde_json::to_value(SpdifRawOptions {
            bit_len: bits.len(),
        })
        .map_err(|e| e.to_string())?,
        checksum_xor32: checksum_xor32_bits(&bits),
    };
    write_metadata(&args.out_meta, &md)
}

pub fn run_gen_spdif_bmc(args: GenSpdifBmcArgs) -> Result<(), String> {
    let raw_md = read_metadata(&args.input_raw_meta)?;
    ensure_protocol(&raw_md, Protocol::SpdifRaw, "spdif-raw")?;
    let raw_opts = parse_spdif_raw_options(&raw_md)?;

    let raw_bits = read_bits_packed(&args.input_raw_bin, raw_opts.bit_len)?;
    let bit_rate = raw_md
        .bit_rate_hz
        .ok_or_else(|| "spdif-raw metadata missing bit_rate_hz".to_string())?;
    let line_fs = args.line_fs.unwrap_or(bit_rate * 8.0);
    let line_bits = encode_bmc_line_samples(&raw_bits, bit_rate, line_fs)?;

    write_bits_packed(&args.out_bin, &line_bits)?;
    let md = StreamMetadata {
        protocol: Protocol::SpdifBmc,
        sample_rate_hz: raw_md.sample_rate_hz,
        channels: 1,
        sample_bits: 1,
        frame_count: raw_md.frame_count,
        smux: None,
        bit_rate_hz: Some(bit_rate),
        line_sample_rate_hz: Some(line_fs),
        options: serde_json::to_value(SpdifBmcOptions {
            line_bit_len: line_bits.len(),
            raw_bit_len: Some(raw_opts.bit_len),
        })
        .map_err(|e| e.to_string())?,
        checksum_xor32: checksum_xor32_bits(&line_bits),
    };
    write_metadata(&args.out_meta, &md)
}

pub fn run_parse_spdif_raw(args: ParseArgs) -> Result<(), String> {
    let md = read_metadata(&args.in_meta)?;
    ensure_protocol(&md, Protocol::SpdifRaw, "spdif-raw")?;
    let opts = parse_spdif_raw_options(&md)?;

    let bits = read_bits_packed(&args.in_bin, opts.bit_len)?;
    let decoded = parse_spdif_raw_bits(&bits, md.sample_bits)?;
    if !decoded.errors.is_empty() {
        return Err(decoded.errors.join("; "));
    }

    if let Some(out) = args.out_wav {
        write_wav_from_decoded(
            &out,
            md.sample_rate_hz,
            decoded.channels,
            decoded.sample_bits,
            decoded.frames,
            decoded.interleaved,
        )?;
    }
    Ok(())
}

pub fn run_parse_spdif_bmc(args: ParseBmcArgs) -> Result<(), String> {
    let md = read_metadata(&args.in_meta)?;
    ensure_protocol(&md, Protocol::SpdifBmc, "spdif-bmc")?;
    let opts = parse_spdif_bmc_options(&md)?;
    let bit_rate = md
        .bit_rate_hz
        .ok_or_else(|| "spdif-bmc metadata missing bit_rate_hz".to_string())?;
    let line_fs = md
        .line_sample_rate_hz
        .ok_or_else(|| "spdif-bmc metadata missing line_sample_rate_hz".to_string())?;

    let line = read_bits_packed(&args.in_bin, opts.line_bit_len)?;
    let (raw_bits, errs) = decode_bmc_line_samples(&line, bit_rate, line_fs, opts.raw_bit_len)?;
    if !errs.is_empty() {
        return Err(errs.join("; "));
    }

    let (decoded, metrics, used_16bit) = parse_spdif_raw_with_detected_depth(&raw_bits)?;
    eprintln!(
        "spdif-bmc depth auto-detect: selected={} upper_zero_ratio={:.3} bit15_one_ratio={:.3}",
        if used_16bit { "16-bit" } else { "24-bit" },
        metrics.upper_zero_ratio,
        metrics.bit15_one_ratio
    );
    if !decoded.errors.is_empty() {
        return Err(decoded.errors.join("; "));
    }

    let decoded_frames = decoded.frames;
    let decoded_channels = decoded.channels;
    let decoded_sample_bits = decoded.sample_bits;

    if let Some(out) = args.out_wav {
        write_wav_from_decoded(
            &out,
            md.sample_rate_hz,
            decoded_channels,
            decoded_sample_bits,
            decoded_frames,
            decoded.interleaved,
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
                sample_bits: decoded_sample_bits,
                frame_count: decoded_frames as u64,
                smux: None,
                bit_rate_hz: Some(64.0 * md.sample_rate_hz as f64),
                line_sample_rate_hz: None,
                options: serde_json::to_value(SpdifRawOptions {
                    bit_len: raw_bits.len(),
                })
                .map_err(|e| e.to_string())?,
                checksum_xor32: checksum_xor32_bits(&raw_bits),
            },
        )?;
    }

    Ok(())
}

pub fn decode_spdif_raw_for_validate(
    in_bin: &std::path::Path,
    in_meta: &std::path::Path,
    continue_on_error: bool,
) -> Result<(Vec<i32>, Vec<String>, u8), String> {
    let md = read_metadata(in_meta)?;
    ensure_protocol(&md, Protocol::SpdifRaw, "spdif-raw")?;
    let opts = parse_spdif_raw_options(&md)?;

    let bits = read_bits_packed(in_bin, opts.bit_len)?;
    let decoded = parse_spdif_raw_bits(&bits, md.sample_bits)?;
    let strict_errors = crate::metadata_helpers::prune_errors(decoded.errors, continue_on_error);
    Ok((decoded.interleaved, strict_errors, decoded.sample_bits))
}

pub fn decode_spdif_bmc_for_validate(
    in_bin: &std::path::Path,
    in_meta: &std::path::Path,
    continue_on_error: bool,
) -> Result<(Vec<i32>, Vec<String>, u8), String> {
    let md = read_metadata(in_meta)?;
    ensure_protocol(&md, Protocol::SpdifBmc, "spdif-bmc")?;
    let opts = parse_spdif_bmc_options(&md)?;
    let bit_rate = md
        .bit_rate_hz
        .ok_or_else(|| "spdif-bmc metadata missing bit_rate_hz".to_string())?;
    let line_fs = md
        .line_sample_rate_hz
        .ok_or_else(|| "spdif-bmc metadata missing line_sample_rate_hz".to_string())?;

    let line = read_bits_packed(in_bin, opts.line_bit_len)?;
    let (raw_bits, mut errs) = decode_bmc_line_samples(&line, bit_rate, line_fs, opts.raw_bit_len)?;
    let (mut decoded, _, _) = parse_spdif_raw_with_detected_depth(&raw_bits)?;
    errs.append(&mut decoded.errors);

    let strict_errors = crate::metadata_helpers::prune_errors(errs, continue_on_error);
    Ok((decoded.interleaved, strict_errors, decoded.sample_bits))
}
