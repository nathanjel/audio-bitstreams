use crate::adat::{ADAT_FRAME_SYMBOL_BITS, ADAT_SYNC_SYMBOLS};
use crate::format::{
    checksum_xor32_bits, AdatOptions, Protocol, SpdifBmcOptions, SpdifRawOptions, StreamMetadata,
};
use crate::CoreResult;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

const METADATA_PREFIX: &str = "BITSTREAMS_METADATA_JSON ";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WaveProtocol {
    Adat,
    SpdifRaw,
    SpdifBmc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaveHeader {
    pub metadata: StreamMetadata,
    pub protocol: WaveProtocol,
}

#[derive(Debug, Clone)]
struct SignalIds {
    bit_clk: String,
    sample_strobe: String,
    data: String,
    bit_index: String,
    frame_start: Option<String>,
    adat_slot: Option<String>,
    subframe_start: Option<String>,
    channel_lr: Option<String>,
    line_index: Option<String>,
}

#[derive(Debug, Clone)]
struct ParsedVcd {
    header: WaveHeader,
    ids: SignalIds,
    events: Vec<(u64, String)>,
}

pub fn write_vcd(
    path: &Path,
    bits: &[u8],
    md: &StreamMetadata,
    timescale_ns: u64,
) -> CoreResult<()> {
    if timescale_ns == 0 {
        return Err("timescale_ns must be > 0".to_string());
    }
    let protocol = match md.protocol {
        Protocol::Adat => WaveProtocol::Adat,
        Protocol::SpdifRaw => WaveProtocol::SpdifRaw,
        Protocol::SpdifBmc => WaveProtocol::SpdifBmc,
    };
    let header = WaveHeader {
        metadata: md.clone(),
        protocol,
    };
    let md_json = serde_json::to_string(&header).map_err(|e| e.to_string())?;

    let ids = ids_for_protocol(protocol);
    let period_ns = derive_bit_period_ns(md, bits.len(), timescale_ns)?;
    let half_period_ns = (period_ns / 2).max(1);
    let pulse_ns = (period_ns / 4).max(1);

    let mut out = String::new();
    out.push_str("$version bitstreams $end\n");
    out.push_str("$timescale 1ns $end\n");
    out.push_str("$comment ");
    out.push_str(METADATA_PREFIX);
    out.push_str(&md_json);
    out.push_str(" $end\n");
    out.push_str("$scope module bitstreams $end\n");
    out.push_str(&format!("$var wire 1 {} bit_clk $end\n", ids.bit_clk));
    out.push_str(&format!(
        "$var wire 1 {} sample_strobe $end\n",
        ids.sample_strobe
    ));
    out.push_str(&format!("$var wire 1 {} data $end\n", ids.data));
    out.push_str(&format!("$var wire 32 {} bit_index $end\n", ids.bit_index));
    if let Some(id) = &ids.frame_start {
        out.push_str(&format!("$var wire 1 {} frame_start $end\n", id));
    }
    if let Some(id) = &ids.adat_slot {
        out.push_str(&format!("$var wire 3 {} adat_slot $end\n", id));
    }
    if let Some(id) = &ids.subframe_start {
        out.push_str(&format!("$var wire 1 {} subframe_start $end\n", id));
    }
    if let Some(id) = &ids.channel_lr {
        out.push_str(&format!("$var wire 1 {} channel_lr $end\n", id));
    }
    if let Some(id) = &ids.line_index {
        out.push_str(&format!("$var wire 32 {} line_index $end\n", id));
    }
    out.push_str("$upscope $end\n");
    out.push_str("$enddefinitions $end\n");

    out.push_str("#0\n");
    out.push_str(&format!("0{}\n", ids.bit_clk));
    out.push_str(&format!("0{}\n", ids.sample_strobe));
    out.push_str(&format!("0{}\n", ids.data));
    out.push_str(&format!("b0 {}\n", ids.bit_index));
    if let Some(id) = &ids.frame_start {
        out.push_str(&format!("0{}\n", id));
    }
    if let Some(id) = &ids.adat_slot {
        out.push_str(&format!("b0 {}\n", id));
    }
    if let Some(id) = &ids.subframe_start {
        out.push_str(&format!("0{}\n", id));
    }
    if let Some(id) = &ids.channel_lr {
        out.push_str(&format!("0{}\n", id));
    }
    if let Some(id) = &ids.line_index {
        out.push_str(&format!("b0 {}\n", id));
    }

    for (i, bit) in bits.iter().enumerate() {
        let t = i as u64 * period_ns;
        out.push_str(&format!("#{}\n", t));
        out.push_str(&format!(
            "{}{}\n",
            if *bit == 0 { '0' } else { '1' },
            ids.data
        ));
        out.push_str(&format!("b{:b} {}\n", i as u32, ids.bit_index));
        out.push_str(&format!("1{}\n", ids.sample_strobe));

        emit_protocol_markers(&mut out, protocol, &ids, i);

        out.push_str(&format!("#{}\n", t + pulse_ns));
        out.push_str(&format!("0{}\n", ids.sample_strobe));
        emit_protocol_marker_falls(&mut out, protocol, &ids, i);

        out.push_str(&format!("#{}\n", t + half_period_ns));
        out.push_str(&format!("1{}\n", ids.bit_clk));
        out.push_str(&format!("#{}\n", t + period_ns));
        out.push_str(&format!("0{}\n", ids.bit_clk));
    }

    fs::write(path, out).map_err(|e| e.to_string())
}

fn emit_protocol_markers(
    out: &mut String,
    protocol: WaveProtocol,
    ids: &SignalIds,
    bit_idx: usize,
) {
    match protocol {
        WaveProtocol::Adat => {
            let frame_bits = ADAT_FRAME_SYMBOL_BITS;
            if let Some(id) = &ids.frame_start {
                if bit_idx.is_multiple_of(frame_bits) {
                    out.push_str(&format!("1{}\n", id));
                }
            }
            if let Some(id) = &ids.adat_slot {
                let within = bit_idx % frame_bits;
                let slot = if within < ADAT_SYNC_SYMBOLS.len() {
                    0usize
                } else {
                    let coded = within - ADAT_SYNC_SYMBOLS.len();
                    if coded >= 240 {
                        7
                    } else {
                        coded / 30
                    }
                };
                out.push_str(&format!("b{:b} {}\n", (slot.min(7)) as u8, id));
            }
        }
        WaveProtocol::SpdifRaw => {
            if let Some(id) = &ids.subframe_start {
                if bit_idx.is_multiple_of(32) {
                    out.push_str(&format!("1{}\n", id));
                }
            }
            if let Some(id) = &ids.channel_lr {
                let lr = ((bit_idx / 32) % 2) as u8;
                out.push_str(&format!("{}{}\n", if lr == 0 { '0' } else { '1' }, id));
            }
        }
        WaveProtocol::SpdifBmc => {
            if let Some(id) = &ids.line_index {
                out.push_str(&format!("b{:b} {}\n", bit_idx as u32, id));
            }
        }
    }
}

fn emit_protocol_marker_falls(
    out: &mut String,
    protocol: WaveProtocol,
    ids: &SignalIds,
    bit_idx: usize,
) {
    match protocol {
        WaveProtocol::Adat => {
            let frame_bits = ADAT_FRAME_SYMBOL_BITS;
            if let Some(id) = &ids.frame_start {
                if bit_idx.is_multiple_of(frame_bits) {
                    out.push_str(&format!("0{}\n", id));
                }
            }
        }
        WaveProtocol::SpdifRaw => {
            if let Some(id) = &ids.subframe_start {
                if bit_idx.is_multiple_of(32) {
                    out.push_str(&format!("0{}\n", id));
                }
            }
        }
        WaveProtocol::SpdifBmc => {}
    }
}

fn ids_for_protocol(protocol: WaveProtocol) -> SignalIds {
    match protocol {
        WaveProtocol::Adat => SignalIds {
            bit_clk: "a".to_string(),
            sample_strobe: "b".to_string(),
            data: "c".to_string(),
            bit_index: "d".to_string(),
            frame_start: Some("e".to_string()),
            adat_slot: Some("f".to_string()),
            subframe_start: None,
            channel_lr: None,
            line_index: None,
        },
        WaveProtocol::SpdifRaw => SignalIds {
            bit_clk: "a".to_string(),
            sample_strobe: "b".to_string(),
            data: "c".to_string(),
            bit_index: "d".to_string(),
            frame_start: None,
            adat_slot: None,
            subframe_start: Some("e".to_string()),
            channel_lr: Some("f".to_string()),
            line_index: None,
        },
        WaveProtocol::SpdifBmc => SignalIds {
            bit_clk: "a".to_string(),
            sample_strobe: "b".to_string(),
            data: "c".to_string(),
            bit_index: "d".to_string(),
            frame_start: None,
            adat_slot: None,
            subframe_start: None,
            channel_lr: None,
            line_index: None,
        },
    }
}

pub fn derive_bit_period_ns(
    md: &StreamMetadata,
    bit_len: usize,
    timescale_ns: u64,
) -> CoreResult<u64> {
    let period = match md.protocol {
        Protocol::SpdifRaw => {
            let bit_rate = md.bit_rate_hz.unwrap_or(64.0 * md.sample_rate_hz as f64);
            1_000_000_000.0 / bit_rate
        }
        Protocol::SpdifBmc => {
            let line = md
                .line_sample_rate_hz
                .ok_or_else(|| "spdif-bmc metadata missing line_sample_rate_hz".to_string())?;
            1_000_000_000.0 / line
        }
        Protocol::Adat => {
            let opts: AdatOptions =
                serde_json::from_value(md.options.clone()).map_err(|e| e.to_string())?;
            let smux_factor = opts.smux_factor.max(1) as f64;
            let wire_frames_per_sec = md.sample_rate_hz as f64 / smux_factor;
            1_000_000_000.0 / (wire_frames_per_sec * ADAT_FRAME_SYMBOL_BITS as f64)
        }
    };

    let rounded = (period / timescale_ns as f64).round() as u64;
    let clamped = rounded.max(1) * timescale_ns;
    if bit_len > 0 && clamped == 0 {
        return Err("invalid VCD period computed".to_string());
    }
    Ok(clamped)
}

pub fn read_vcd(path: &Path) -> CoreResult<(Vec<u8>, StreamMetadata)> {
    let parsed = parse_vcd(path)?;

    let mut bits = Vec::<u8>::new();
    let mut values = HashMap::<String, char>::new();
    values.insert(parsed.ids.data.clone(), '0');
    values.insert(parsed.ids.sample_strobe.clone(), '0');

    for (_time, event) in parsed.events {
        if event.starts_with('b') {
            let mut split = event.split_whitespace();
            let _ = split.next();
            let id = split
                .next()
                .ok_or_else(|| "malformed vector event in VCD".to_string())?
                .to_string();
            let token = event
                .split_whitespace()
                .next()
                .ok_or_else(|| "malformed vector token".to_string())?;
            let bit = token
                .chars()
                .nth(1)
                .ok_or_else(|| "malformed vector value".to_string())?;
            values.insert(id, bit);
            continue;
        }

        if event.len() < 2 {
            return Err("malformed scalar event in VCD".to_string());
        }
        let mut chars = event.chars();
        let value = chars.next().unwrap_or('x');
        let id: String = chars.collect();
        let prev = values.insert(id.clone(), value).unwrap_or('0');

        if id == parsed.ids.sample_strobe && prev == '0' && value == '1' {
            let data = *values
                .get(&parsed.ids.data)
                .ok_or_else(|| "data signal missing while sampling".to_string())?;
            match data {
                '0' => bits.push(0),
                '1' => bits.push(1),
                _ => return Err("sampled data is not 0/1".to_string()),
            }
        }
    }

    if bits.is_empty() {
        return Err("no sampled bits found in VCD".to_string());
    }

    let md = parsed.header.metadata;
    verify_imported_bits(&bits, &md)?;
    Ok((bits, md))
}

fn verify_imported_bits(bits: &[u8], md: &StreamMetadata) -> CoreResult<()> {
    let expected_len = match md.protocol {
        Protocol::Adat => {
            let opts: AdatOptions =
                serde_json::from_value(md.options.clone()).map_err(|e| e.to_string())?;
            opts.bit_len
        }
        Protocol::SpdifRaw => {
            let opts: SpdifRawOptions =
                serde_json::from_value(md.options.clone()).map_err(|e| e.to_string())?;
            opts.bit_len
        }
        Protocol::SpdifBmc => {
            let opts: SpdifBmcOptions =
                serde_json::from_value(md.options.clone()).map_err(|e| e.to_string())?;
            opts.line_bit_len
        }
    };
    if bits.len() != expected_len {
        return Err(format!(
            "imported bit count {} does not match metadata bit count {}",
            bits.len(),
            expected_len
        ));
    }

    let checksum = checksum_xor32_bits(bits);
    if checksum != md.checksum_xor32 {
        return Err(format!(
            "imported checksum mismatch: got {checksum:#010x}, expected {:#010x}",
            md.checksum_xor32
        ));
    }
    Ok(())
}

fn parse_vcd(path: &Path) -> CoreResult<ParsedVcd> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut metadata_json = None::<String>;
    let mut in_defs = true;
    let mut declared = HashMap::<String, String>::new();
    let mut events = Vec::<(u64, String)>::new();
    let mut current_time = 0u64;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if in_defs {
            if line.starts_with("$comment") && line.contains(METADATA_PREFIX) {
                let start = line
                    .find(METADATA_PREFIX)
                    .ok_or_else(|| "missing metadata prefix".to_string())?
                    + METADATA_PREFIX.len();
                let end = line
                    .rfind(" $end")
                    .ok_or_else(|| "metadata comment missing $end".to_string())?;
                metadata_json = Some(line[start..end].to_string());
            }
            if line.starts_with("$var") {
                let parts = line.split_whitespace().collect::<Vec<_>>();
                if parts.len() < 6 {
                    return Err(format!("malformed $var line: {line}"));
                }
                let id = parts[3].to_string();
                let name = parts[4].to_string();
                declared.insert(name, id);
            }
            if line.starts_with("$enddefinitions") {
                in_defs = false;
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix('#') {
            current_time = rest
                .parse::<u64>()
                .map_err(|_| format!("invalid VCD timestamp: {line}"))?;
            continue;
        }
        events.push((current_time, line.to_string()));
    }

    let md_json =
        metadata_json.ok_or_else(|| "missing BITSTREAMS_METADATA_JSON comment".to_string())?;
    let header: WaveHeader = serde_json::from_str(&md_json).map_err(|e| e.to_string())?;
    let ids = ids_for_protocol(header.protocol);

    require_declared(&declared, "bit_clk", &ids.bit_clk)?;
    require_declared(&declared, "sample_strobe", &ids.sample_strobe)?;
    require_declared(&declared, "data", &ids.data)?;
    require_declared(&declared, "bit_index", &ids.bit_index)?;
    if let Some(id) = &ids.frame_start {
        require_declared(&declared, "frame_start", id)?;
    }
    if let Some(id) = &ids.adat_slot {
        require_declared(&declared, "adat_slot", id)?;
    }
    if let Some(id) = &ids.subframe_start {
        require_declared(&declared, "subframe_start", id)?;
    }
    if let Some(id) = &ids.channel_lr {
        require_declared(&declared, "channel_lr", id)?;
    }
    if let Some(id) = &ids.line_index {
        require_declared(&declared, "line_index", id)?;
    }

    Ok(ParsedVcd {
        header,
        ids,
        events,
    })
}

fn require_declared(
    declared: &HashMap<String, String>,
    signal_name: &str,
    expected_id: &str,
) -> CoreResult<()> {
    let id = declared
        .get(signal_name)
        .ok_or_else(|| format!("VCD missing required signal declaration: {signal_name}"))?;
    if id != expected_id {
        return Err(format!(
            "VCD signal id mismatch for {signal_name}: got {id}, expected {expected_id}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{read_vcd, write_vcd};
    use crate::adat::ADAT_FRAME_SYMBOL_BITS;
    use crate::format::{AdatOptions, Protocol, SpdifBmcOptions, StreamMetadata};
    use std::fs;

    #[test]
    fn vcd_round_trip_bits_and_metadata() {
        let bits = vec![1, 0, 1, 1, 0, 0, 1, 0, 1, 0];
        let md = StreamMetadata {
            protocol: Protocol::Adat,
            sample_rate_hz: 48_000,
            channels: 8,
            sample_bits: 24,
            frame_count: 1,
            smux: Some("1x".to_string()),
            bit_rate_hz: None,
            line_sample_rate_hz: None,
            options: serde_json::to_value(AdatOptions {
                adat_format: "strict-v3".to_string(),
                bit_len: bits.len(),
                smux_factor: 1,
                wire_encoding: "nrzi-level".to_string(),
                frame_symbol_len: ADAT_FRAME_SYMBOL_BITS,
                user_bits_mode: "fixed-tc0-midi0-smux-res0".to_string(),
                source_sample_bits: 24,
                source_frame_count: 1,
                source_channel_count: 8,
            })
            .expect("opts"),
            checksum_xor32: crate::format::checksum_xor32_bits(&bits),
        };

        let tmp = tempfile::NamedTempFile::new().expect("tmp");
        write_vcd(tmp.path(), &bits, &md, 1).expect("write vcd");
        let (decoded, imported_md) = read_vcd(tmp.path()).expect("read vcd");
        assert_eq!(decoded, bits);
        assert_eq!(imported_md.checksum_xor32, md.checksum_xor32);
        assert!(matches!(imported_md.protocol, Protocol::Adat));
    }

    #[test]
    fn spdif_bmc_vcd_does_not_emit_line_index_signal() {
        let bits = vec![1, 0, 1, 1, 0, 0, 1, 0];
        let md = StreamMetadata {
            protocol: Protocol::SpdifBmc,
            sample_rate_hz: 48_000,
            channels: 2,
            sample_bits: 24,
            frame_count: 1,
            smux: None,
            bit_rate_hz: None,
            line_sample_rate_hz: Some(10_000_000.0),
            options: serde_json::to_value(SpdifBmcOptions {
                line_bit_len: bits.len(),
                raw_bit_len: None,
            })
            .expect("opts"),
            checksum_xor32: crate::format::checksum_xor32_bits(&bits),
        };

        let tmp = tempfile::NamedTempFile::new().expect("tmp");
        write_vcd(tmp.path(), &bits, &md, 1).expect("write vcd");
        let text = fs::read_to_string(tmp.path()).expect("read text");
        assert!(
            !text.contains("line_index"),
            "spdif-bmc VCD should avoid extra 32-bit line_index vector to remain PulseView-compatible"
        );
    }

    #[test]
    fn adat_vcd_timestamps_are_monotonic() {
        let bits = vec![0u8; ADAT_FRAME_SYMBOL_BITS * 3];
        let md = StreamMetadata {
            protocol: Protocol::Adat,
            sample_rate_hz: 48_000,
            channels: 8,
            sample_bits: 24,
            frame_count: 3,
            smux: Some("1x".to_string()),
            bit_rate_hz: None,
            line_sample_rate_hz: None,
            options: serde_json::to_value(AdatOptions {
                adat_format: "strict-v3".to_string(),
                bit_len: bits.len(),
                smux_factor: 1,
                wire_encoding: "nrzi-level".to_string(),
                frame_symbol_len: ADAT_FRAME_SYMBOL_BITS,
                user_bits_mode: "fixed-tc0-midi0-smux-res0".to_string(),
                source_sample_bits: 24,
                source_frame_count: 3,
                source_channel_count: 8,
            })
            .expect("opts"),
            checksum_xor32: crate::format::checksum_xor32_bits(&bits),
        };

        let tmp = tempfile::NamedTempFile::new().expect("tmp");
        write_vcd(tmp.path(), &bits, &md, 1).expect("write vcd");
        let text = fs::read_to_string(tmp.path()).expect("read text");

        let mut prev = None::<u64>;
        for line in text.lines() {
            if let Some(ts_raw) = line.strip_prefix('#') {
                let ts = ts_raw.parse::<u64>().expect("timestamp parse");
                if let Some(last) = prev {
                    assert!(ts >= last, "non-monotonic timestamp in VCD: {last} -> {ts}");
                }
                prev = Some(ts);
            }
        }
    }
}
