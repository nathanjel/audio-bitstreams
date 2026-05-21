use crate::args::{GenAudioArgs, ParseAdatArgs};
use crate::metadata_helpers::{
    ensure_protocol, load_pcm_input, parse_adat_options, write_wav_from_decoded,
};
use bitstreams_core::adat::{
    decode_adat_bits, encode_adat_bits, SmuxMode, ADAT_FRAME_SYMBOL_BITS, ADAT_USER_BITS_MODE,
    ADAT_WIRE_ENCODING, ADAT_WIRE_SAMPLE_BITS,
};
use bitstreams_core::format::{
    checksum_xor32_bits, read_bits_packed, write_bits_packed, write_metadata, AdatOptions,
    Protocol, StreamMetadata,
};
use std::collections::HashSet;
use std::str::FromStr;

pub fn run_gen_adat(args: GenAudioArgs) -> Result<(), String> {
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
    let options = AdatOptions {
        adat_format: "strict-v3".to_string(),
        bit_len: bits.len(),
        smux_factor,
        wire_encoding: ADAT_WIRE_ENCODING.to_string(),
        frame_symbol_len: ADAT_FRAME_SYMBOL_BITS,
        user_bits_mode: ADAT_USER_BITS_MODE.to_string(),
        source_sample_bits: pcm.sample_bits,
        source_frame_count: pcm.frames,
        source_channel_count: pcm.channels,
    };
    let md = StreamMetadata {
        protocol: Protocol::Adat,
        sample_rate_hz: pcm.sample_rate_hz,
        channels: pcm.channels as u8,
        sample_bits: ADAT_WIRE_SAMPLE_BITS,
        frame_count: wire_frame_count as u64,
        smux: Some(smux.as_str().to_string()),
        bit_rate_hz: None,
        line_sample_rate_hz: None,
        options: serde_json::to_value(options).map_err(|e| e.to_string())?,
        checksum_xor32: checksum_xor32_bits(&bits),
    };
    write_metadata(&args.out_meta, &md)
}

pub fn run_parse_adat(args: ParseAdatArgs) -> Result<(), String> {
    let (decoded, sample_rate_hz) =
        decode_adat_from_files(&args.in_bin, &args.in_meta, args.out_sample_bits)?;

    if let Some(out) = args.out_wav {
        let selected = parse_channel_selection(args.out_channels.as_deref(), decoded.channels)?;
        let selected_samples =
            extract_selected_channels(&decoded.interleaved, decoded.channels, &selected)?;
        write_wav_from_decoded(
            &out,
            sample_rate_hz,
            selected.len(),
            decoded.sample_bits,
            decoded.frame_count,
            selected_samples,
        )?;
    }
    Ok(())
}

pub fn decode_adat_for_validate(
    in_bin: &std::path::Path,
    in_meta: &std::path::Path,
) -> Result<(Vec<i32>, u8), String> {
    let (decoded, _) = decode_adat_from_files(in_bin, in_meta, None)?;
    Ok((decoded.interleaved, decoded.sample_bits))
}

fn decode_adat_from_files(
    in_bin: &std::path::Path,
    in_meta: &std::path::Path,
    out_sample_bits: Option<u8>,
) -> Result<(bitstreams_core::adat::AdatDecoded, u32), String> {
    let md = bitstreams_core::format::read_metadata(in_meta)?;
    ensure_protocol(&md, Protocol::Adat, "adat")?;
    let opts = parse_adat_options(&md)?;

    let sample_bits = out_sample_bits.unwrap_or(opts.source_sample_bits);
    if sample_bits != 16 && sample_bits != 24 {
        return Err("ADAT out_sample_bits must be 16 or 24".to_string());
    }

    let smux = SmuxMode::from_str(md.smux.as_deref().unwrap_or("none"))?;
    let bits = read_bits_packed(in_bin, opts.bit_len)?;
    let decoded = decode_adat_bits(&bits, md.frame_count as usize, sample_bits, smux)?;
    Ok((decoded, md.sample_rate_hz))
}

fn parse_channel_selection(
    spec: Option<&str>,
    available_channels: usize,
) -> Result<Vec<usize>, String> {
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
    let mut seen = HashSet::<usize>::new();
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
                push_channel(&mut selected, &mut seen, ch, available_channels)?;
            }
        } else {
            let ch = tok
                .parse::<usize>()
                .map_err(|_| format!("invalid channel: {tok}"))?;
            push_channel(&mut selected, &mut seen, ch, available_channels)?;
        }
    }
    if selected.is_empty() {
        return Err("channel selection is empty".to_string());
    }
    Ok(selected)
}

fn push_channel(
    selected: &mut Vec<usize>,
    seen: &mut HashSet<usize>,
    one_based: usize,
    available_channels: usize,
) -> Result<(), String> {
    if one_based == 0 || one_based > available_channels {
        return Err(format!(
            "channel {} out of range (1..={})",
            one_based, available_channels
        ));
    }
    let zero_based = one_based - 1;
    if seen.insert(zero_based) {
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
mod tests {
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
