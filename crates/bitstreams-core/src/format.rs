use crate::CoreResult;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Protocol {
    Adat,
    SpdifRaw,
    SpdifBmc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamMetadata {
    pub protocol: Protocol,
    pub sample_rate_hz: u32,
    pub channels: u8,
    pub sample_bits: u8,
    pub frame_count: u64,
    #[serde(default)]
    pub smux: Option<String>,
    #[serde(default)]
    pub bit_rate_hz: Option<f64>,
    #[serde(default)]
    pub line_sample_rate_hz: Option<f64>,
    #[serde(default)]
    pub options: serde_json::Value,
    pub checksum_xor32: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdatOptions {
    pub adat_format: String,
    pub bit_len: usize,
    pub smux_factor: usize,
    pub wire_encoding: String,
    pub frame_symbol_len: usize,
    pub user_bits_mode: String,
    pub source_sample_bits: u8,
    pub source_frame_count: usize,
    pub source_channel_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpdifRawOptions {
    pub bit_len: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpdifBmcOptions {
    pub line_bit_len: usize,
    #[serde(default)]
    pub raw_bit_len: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationError {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub at: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationReport {
    pub pass: bool,
    pub protocol: Protocol,
    pub compared_items: u64,
    pub warnings: Vec<String>,
    pub errors: Vec<ValidationError>,
}

pub fn write_metadata(path: &Path, md: &StreamMetadata) -> CoreResult<()> {
    let content = serde_json::to_string_pretty(md).map_err(|e| e.to_string())?;
    fs::write(path, content).map_err(|e| e.to_string())
}

pub fn read_metadata(path: &Path) -> CoreResult<StreamMetadata> {
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&content).map_err(|e| e.to_string())
}

pub fn write_report(path: &Path, report: &ValidationReport) -> CoreResult<()> {
    let content = serde_json::to_string_pretty(report).map_err(|e| e.to_string())?;
    fs::write(path, content).map_err(|e| e.to_string())
}

pub fn checksum_xor32(bytes: &[u8]) -> u32 {
    let mut acc = 0u32;
    let mut idx = 0usize;
    while idx < bytes.len() {
        let mut chunk = [0u8; 4];
        let take = (bytes.len() - idx).min(4);
        chunk[..take].copy_from_slice(&bytes[idx..idx + take]);
        acc ^= u32::from_le_bytes(chunk);
        idx += take;
    }
    acc
}

pub fn checksum_xor32_bits(bits: &[u8]) -> u32 {
    checksum_xor32(&pack_bits(bits))
}

pub fn pack_bits(bits: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bits.len().div_ceil(8));
    let mut byte = 0u8;
    for (i, bit) in bits.iter().enumerate() {
        let shift = 7 - (i % 8);
        byte |= (*bit & 1) << shift;
        if (i + 1) % 8 == 0 {
            out.push(byte);
            byte = 0;
        }
    }
    if !bits.len().is_multiple_of(8) {
        out.push(byte);
    }
    out
}

pub fn unpack_bits(bytes: &[u8], bit_len: usize) -> Vec<u8> {
    let mut bits = Vec::with_capacity(bit_len);
    for i in 0..bit_len {
        let byte = bytes[i / 8];
        let shift = 7 - (i % 8);
        bits.push((byte >> shift) & 1);
    }
    bits
}

pub fn write_bits_packed(path: &Path, bits: &[u8]) -> CoreResult<()> {
    let packed = pack_bits(bits);
    fs::write(path, packed).map_err(|e| e.to_string())
}

pub fn read_bits_packed(path: &Path, bit_len: usize) -> CoreResult<Vec<u8>> {
    let packed = fs::read(path).map_err(|e| e.to_string())?;
    let needed = bit_len.div_ceil(8);
    if packed.len() < needed {
        return Err(format!(
            "packed data too short: have {} bytes, need {}",
            packed.len(),
            needed
        ));
    }
    Ok(unpack_bits(&packed[..needed], bit_len))
}

#[cfg(test)]
mod tests {
    use super::{pack_bits, unpack_bits};

    #[test]
    fn pack_unpack_round_trip() {
        let bits = vec![1, 0, 1, 1, 0, 0, 1, 1, 1, 0, 0];
        let packed = pack_bits(&bits);
        let restored = unpack_bits(&packed, bits.len());
        assert_eq!(restored, bits);
    }
}
