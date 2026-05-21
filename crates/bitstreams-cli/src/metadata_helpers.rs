use crate::args::GenAudioArgs;
use bitstreams_core::adat::{
    SmuxMode, ADAT_FRAME_SYMBOL_BITS, ADAT_USER_BITS_MODE, ADAT_WIRE_ENCODING,
};
use bitstreams_core::format::{
    AdatOptions, Protocol, SpdifBmcOptions, SpdifRawOptions, StreamMetadata,
};
use bitstreams_core::pattern::parse_pattern_bytes;
use bitstreams_core::wav::{read_wav_pcm, write_wav_pcm, PcmData};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::path::Path;
use std::str::FromStr;

pub fn ensure_protocol(md: &StreamMetadata, expected: Protocol, label: &str) -> Result<(), String> {
    if same_protocol(md.protocol, expected) {
        return Ok(());
    }
    Err(format!("metadata protocol is not {label}"))
}

pub fn parse_adat_options(md: &StreamMetadata) -> Result<AdatOptions, String> {
    let opts: AdatOptions = parse_options(&md.options, "ADAT")?;
    if opts.adat_format != "strict-v3" {
        return Err("ADAT metadata format must be strict-v3".to_string());
    }
    let smux = SmuxMode::from_str(md.smux.as_deref().unwrap_or("none"))?;
    if opts.smux_factor != smux.factor() {
        return Err(format!(
            "ADAT metadata smux mismatch: options.smux_factor={} but smux={}",
            opts.smux_factor,
            smux.as_str()
        ));
    }
    if opts.wire_encoding != ADAT_WIRE_ENCODING {
        return Err(format!(
            "ADAT metadata wire encoding must be {ADAT_WIRE_ENCODING}"
        ));
    }
    if opts.frame_symbol_len != ADAT_FRAME_SYMBOL_BITS {
        return Err(format!(
            "ADAT metadata frame_symbol_len must be {ADAT_FRAME_SYMBOL_BITS}"
        ));
    }
    if opts.user_bits_mode != ADAT_USER_BITS_MODE {
        return Err(format!(
            "ADAT metadata user_bits_mode must be {ADAT_USER_BITS_MODE}"
        ));
    }
    Ok(opts)
}

pub fn parse_spdif_raw_options(md: &StreamMetadata) -> Result<SpdifRawOptions, String> {
    parse_options(&md.options, "SPDIF raw")
}

pub fn parse_spdif_bmc_options(md: &StreamMetadata) -> Result<SpdifBmcOptions, String> {
    parse_options(&md.options, "SPDIF BMC")
}

pub fn bit_len_from_metadata(md: &StreamMetadata) -> Result<usize, String> {
    match md.protocol {
        Protocol::Adat => Ok(parse_adat_options(md)?.bit_len),
        Protocol::SpdifRaw => Ok(parse_spdif_raw_options(md)?.bit_len),
        Protocol::SpdifBmc => Ok(parse_spdif_bmc_options(md)?.line_bit_len),
    }
}

fn parse_options<T: DeserializeOwned>(value: &Value, label: &str) -> Result<T, String> {
    serde_json::from_value(value.clone())
        .map_err(|e| format!("{label} metadata options parse error: {e}"))
}

pub fn write_wav_from_decoded(
    path: &Path,
    sample_rate_hz: u32,
    channels: usize,
    sample_bits: u8,
    frames: usize,
    interleaved: Vec<i32>,
) -> Result<(), String> {
    write_wav_pcm(
        path,
        &PcmData {
            sample_rate_hz,
            channels,
            sample_bits,
            frames,
            interleaved,
        },
    )
}

pub fn load_pcm_input(args: &GenAudioArgs) -> Result<PcmData, String> {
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

pub fn parse_protocol(s: &str) -> Result<Protocol, String> {
    match s {
        "adat" => Ok(Protocol::Adat),
        "spdif-raw" => Ok(Protocol::SpdifRaw),
        "spdif-bmc" => Ok(Protocol::SpdifBmc),
        _ => Err("protocol must be adat|spdif-raw|spdif-bmc".to_string()),
    }
}

pub fn same_protocol(a: Protocol, b: Protocol) -> bool {
    matches!(
        (a, b),
        (Protocol::Adat, Protocol::Adat)
            | (Protocol::SpdifRaw, Protocol::SpdifRaw)
            | (Protocol::SpdifBmc, Protocol::SpdifBmc)
    )
}

pub fn prune_errors(mut errs: Vec<String>, continue_on_error: bool) -> Vec<String> {
    if continue_on_error {
        return errs;
    }
    if errs.len() > 1 {
        errs.truncate(1);
    }
    errs
}
