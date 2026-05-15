use crate::CoreResult;
use std::str::FromStr;

pub const ADAT_SYNC: [u8; 10] = [1, 1, 1, 1, 1, 0, 0, 0, 0, 0];
pub const ADAT_WIRE_SAMPLE_BITS: u8 = 24;
pub const ADAT_WIRE_CHANNELS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmuxMode {
    X1,
    X2,
    X4,
}

impl SmuxMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SmuxMode::X1 => "1x",
            SmuxMode::X2 => "2x",
            SmuxMode::X4 => "4x",
        }
    }

    pub fn factor(self) -> usize {
        match self {
            SmuxMode::X1 => 1,
            SmuxMode::X2 => 2,
            SmuxMode::X4 => 4,
        }
    }

    pub fn max_source_channels(self) -> usize {
        ADAT_WIRE_CHANNELS / self.factor()
    }
}

impl FromStr for SmuxMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "none" | "1x" | "x1" | "smux1" => Ok(SmuxMode::X1),
            "2x" | "x2" | "smux2" => Ok(SmuxMode::X2),
            "4x" | "x4" | "smux4" => Ok(SmuxMode::X4),
            _ => Err(format!("unsupported smux mode: {s}")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AdatDecoded {
    pub frame_count: usize,
    pub channels: usize,
    pub sample_bits: u8,
    pub interleaved: Vec<i32>,
}

pub fn encode_adat_bits(
    interleaved: &[i32],
    channels: usize,
    sample_bits: u8,
    smux: SmuxMode,
) -> CoreResult<Vec<u8>> {
    if channels == 0 {
        return Err("adat encode requires channels > 0".to_string());
    }
    if sample_bits != 16 && sample_bits != 24 {
        return Err("adat sample_bits must be 16 or 24".to_string());
    }
    if !interleaved.len().is_multiple_of(channels) {
        return Err("interleaved sample count is not divisible by channels".to_string());
    }
    if channels > smux.max_source_channels() {
        return Err(format!(
            "smux {} supports at most {} source channels, got {}",
            smux.as_str(),
            smux.max_source_channels(),
            channels
        ));
    }
    let frames_in = interleaved.len() / channels;
    let factor = smux.factor();
    if !frames_in.is_multiple_of(factor) {
        return Err(format!(
            "source frame count {} must be divisible by smux factor {}",
            frames_in, factor
        ));
    }
    let wire_frames = frames_in / factor;

    let mut bits = Vec::new();
    for f in 0..wire_frames {
        bits.extend_from_slice(&ADAT_SYNC);
        for ch in 0..ADAT_WIRE_CHANNELS {
            let wire_sample =
                map_wire_slot_sample(interleaved, channels, frames_in, sample_bits, smux, f, ch);
            write_sample_bits(&mut bits, wire_sample, ADAT_WIRE_SAMPLE_BITS);
        }
    }
    Ok(bits)
}

fn map_wire_slot_sample(
    interleaved: &[i32],
    channels: usize,
    frames_in: usize,
    source_sample_bits: u8,
    smux: SmuxMode,
    frame_idx: usize,
    adat_ch: usize,
) -> i32 {
    let factor = smux.factor();
    let src_ch = adat_ch / factor;
    if src_ch >= channels {
        return 0;
    }
    let phase = adat_ch % factor;
    let src_frame = frame_idx * factor + phase;
    if src_frame >= frames_in {
        return 0;
    }
    to_wire_sample(
        interleaved[src_frame * channels + src_ch],
        source_sample_bits,
    )
}

pub fn decode_adat_bits(
    bits: &[u8],
    frame_count: usize,
    output_sample_bits: u8,
    smux: SmuxMode,
) -> CoreResult<AdatDecoded> {
    if output_sample_bits != 16 && output_sample_bits != 24 {
        return Err("adat output sample_bits must be 16 or 24".to_string());
    }
    let per_frame_bits = 10 + 8 * ADAT_WIRE_SAMPLE_BITS as usize;
    if bits.len() < per_frame_bits * frame_count {
        return Err("adat bitstream too short for declared frame count".to_string());
    }

    let mut raw = vec![0i32; frame_count * 8];
    let mut idx = 0usize;
    for f in 0..frame_count {
        let sync = &bits[idx..idx + 10];
        if sync != ADAT_SYNC {
            return Err(format!("adat sync mismatch at frame {f}"));
        }
        idx += 10;
        for ch in 0..ADAT_WIRE_CHANNELS {
            raw[f * 8 + ch] = read_sample_bits(
                &bits[idx..idx + ADAT_WIRE_SAMPLE_BITS as usize],
                ADAT_WIRE_SAMPLE_BITS,
            );
            idx += ADAT_WIRE_SAMPLE_BITS as usize;
        }
    }

    let factor = smux.factor();
    let out_channels = smux.max_source_channels();
    let out_frames = frame_count * factor;
    let mut out = vec![0i32; out_frames * out_channels];
    for wire_f in 0..frame_count {
        for adat_ch in 0..ADAT_WIRE_CHANNELS {
            let src_ch = adat_ch / factor;
            if src_ch >= out_channels {
                continue;
            }
            let phase = adat_ch % factor;
            let out_f = wire_f * factor + phase;
            out[out_f * out_channels + src_ch] = raw[wire_f * ADAT_WIRE_CHANNELS + adat_ch];
        }
    }
    Ok(AdatDecoded {
        frame_count: out_frames,
        channels: out_channels,
        sample_bits: output_sample_bits,
        interleaved: from_wire_samples(out, output_sample_bits),
    })
}

fn write_sample_bits(dst: &mut Vec<u8>, sample: i32, bits: u8) {
    for b in (0..bits).rev() {
        dst.push(((sample >> b) & 1) as u8);
    }
}

fn read_sample_bits(src: &[u8], bits: u8) -> i32 {
    let mut v = 0i32;
    for &b in src {
        v = (v << 1) | (b as i32);
    }
    sign_extend(v, bits)
}

fn sign_extend(v: i32, bits: u8) -> i32 {
    let shift = 32 - bits as i32;
    (v << shift) >> shift
}

fn clamp_to_bits(v: i32, bits: u8) -> i32 {
    let min = -(1i32 << (bits - 1));
    let max = (1i32 << (bits - 1)) - 1;
    v.clamp(min, max)
}

fn to_wire_sample(sample: i32, source_bits: u8) -> i32 {
    match source_bits {
        16 => clamp_to_bits(sample, 16) << 8,
        24 => clamp_to_bits(sample, 24),
        _ => 0,
    }
}

fn from_wire_samples(samples: Vec<i32>, output_bits: u8) -> Vec<i32> {
    match output_bits {
        16 => samples
            .into_iter()
            .map(|s| clamp_to_bits(s >> 8, 16))
            .collect(),
        24 => samples,
        _ => samples,
    }
}

#[cfg(test)]
mod tests {
    use super::{decode_adat_bits, encode_adat_bits, SmuxMode, ADAT_WIRE_SAMPLE_BITS};

    #[test]
    fn adat_round_trip_no_smux() {
        let mut samples = Vec::new();
        for _ in 0..4 {
            for ch in 0..8 {
                samples.push(ch * 3);
            }
        }
        let bits = encode_adat_bits(&samples, 8, 24, SmuxMode::X1).expect("encode");
        let dec = decode_adat_bits(&bits, 4, 24, SmuxMode::X1).expect("decode");
        assert_eq!(dec.interleaved, samples);
    }

    #[test]
    fn adat_16bit_source_uses_24bit_wire_and_decodes_back() {
        let samples = vec![-32768, -1234, -1, 0, 1, 1234, 32767, 1000];
        let bits = encode_adat_bits(&samples, 8, 16, SmuxMode::X1).expect("encode");
        assert_eq!(bits.len(), 10 + 8 * ADAT_WIRE_SAMPLE_BITS as usize);
        let dec = decode_adat_bits(&bits, 1, 16, SmuxMode::X1).expect("decode");
        assert_eq!(dec.interleaved, samples);
    }

    #[test]
    fn adat_smux_preserves_input_frame_count() {
        let frames_in = 8usize;
        let mut samples = Vec::new();
        for f in 0..frames_in {
            samples.push((f as i32) * 10 + 1);
            samples.push((f as i32) * 10 + 2);
        }
        let bits = encode_adat_bits(&samples, 2, 24, SmuxMode::X2).expect("encode");
        let per_wire_frame = 10 + 8 * ADAT_WIRE_SAMPLE_BITS as usize;
        let wire_frames = bits.len() / per_wire_frame;
        assert_eq!(wire_frames, frames_in / 2);

        let dec = decode_adat_bits(&bits, wire_frames, 24, SmuxMode::X2).expect("decode");
        assert_eq!(dec.frame_count, frames_in);
        assert_eq!(dec.channels, 4);
        for f in 0..frames_in {
            assert_eq!(dec.interleaved[f * 4], samples[f * 2]);
            assert_eq!(dec.interleaved[f * 4 + 1], samples[f * 2 + 1]);
            assert_eq!(dec.interleaved[f * 4 + 2], 0);
            assert_eq!(dec.interleaved[f * 4 + 3], 0);
        }
    }

    #[test]
    fn adat_smux4_round_trip_two_channels() {
        let frames_in = 12usize;
        let mut samples = Vec::new();
        for f in 0..frames_in {
            samples.push((f as i32) * 10 + 1);
            samples.push((f as i32) * 10 + 2);
        }
        let bits = encode_adat_bits(&samples, 2, 24, SmuxMode::X4).expect("encode");
        let per_wire_frame = 10 + 8 * ADAT_WIRE_SAMPLE_BITS as usize;
        let wire_frames = bits.len() / per_wire_frame;
        assert_eq!(wire_frames, frames_in / 4);

        let dec = decode_adat_bits(&bits, wire_frames, 24, SmuxMode::X4).expect("decode");
        assert_eq!(dec.frame_count, frames_in);
        assert_eq!(dec.channels, 2);
        assert_eq!(dec.interleaved, samples);
    }

    #[test]
    fn adat_rejects_invalid_smux_channel_capacity() {
        let samples = vec![0i32; 10 * 5];
        let err = encode_adat_bits(&samples, 5, 24, SmuxMode::X2).expect_err("must fail");
        assert!(err.contains("supports at most 4"));
    }

    #[test]
    fn adat_rejects_non_divisible_frame_count_for_smux() {
        let samples = vec![0i32; 7 * 2];
        let err = encode_adat_bits(&samples, 2, 24, SmuxMode::X4).expect_err("must fail");
        assert!(err.contains("must be divisible by smux factor 4"));
    }

    #[test]
    fn adat_smux_channel_capacity_matrix() {
        for (smux, max_ch) in [
            (SmuxMode::X1, 8usize),
            (SmuxMode::X2, 4usize),
            (SmuxMode::X4, 2usize),
        ] {
            let legal = vec![0i32; 8 * max_ch];
            encode_adat_bits(&legal, max_ch, 24, smux).expect("legal matrix must encode");

            let illegal_ch = max_ch + 1;
            let illegal = vec![0i32; 8 * illegal_ch];
            let err =
                encode_adat_bits(&illegal, illegal_ch, 24, smux).expect_err("must reject channels");
            assert!(err.contains("supports at most"));
        }
    }

    #[test]
    fn adat_smux_frame_divisibility_matrix() {
        for (smux, channels, ok_frames, bad_frames) in [
            (SmuxMode::X1, 8usize, 5usize, 5usize),
            (SmuxMode::X2, 4usize, 6usize, 5usize),
            (SmuxMode::X4, 2usize, 8usize, 6usize),
        ] {
            let ok = vec![0i32; ok_frames * channels];
            encode_adat_bits(&ok, channels, 24, smux).expect("divisible frame count must encode");

            if !bad_frames.is_multiple_of(smux.factor()) {
                let bad = vec![0i32; bad_frames * channels];
                let err = encode_adat_bits(&bad, channels, 24, smux)
                    .expect_err("must reject non-divisible");
                assert!(err.contains("must be divisible by smux factor"));
            }
        }
    }

    #[test]
    fn adat_decode_rejects_too_short_bitstream() {
        let err = decode_adat_bits(&[0; 3], 1, 24, SmuxMode::X1).expect_err("must fail");
        assert!(err.contains("too short"));
    }

    #[test]
    fn adat_decode_rejects_sync_mismatch() {
        let mut samples = Vec::new();
        for ch in 0..8 {
            samples.push(ch);
        }
        let mut bits = encode_adat_bits(&samples, 8, 24, SmuxMode::X1).expect("encode");
        bits[0] ^= 1;
        let err = decode_adat_bits(&bits, 1, 24, SmuxMode::X1).expect_err("must fail");
        assert!(err.contains("sync mismatch"));
    }

    fn lcg(seed: &mut u64) -> u32 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (*seed >> 32) as u32
    }

    #[test]
    fn adat_randomized_round_trip_smux_modes() {
        let mut seed = 0x1234_5678_9abc_def0u64;
        for (smux, channels, frames) in [
            (SmuxMode::X1, 8usize, 16usize),
            (SmuxMode::X2, 4usize, 24usize),
            (SmuxMode::X4, 2usize, 20usize),
        ] {
            let sample_bits = if (lcg(&mut seed) & 1) == 0 { 16 } else { 24 };
            let mut samples = Vec::with_capacity(frames * channels);
            for _ in 0..(frames * channels) {
                let raw = lcg(&mut seed) as i32;
                let v = if sample_bits == 16 {
                    ((raw & 0xFFFF) as i16) as i32
                } else {
                    (raw << 8) >> 8
                };
                samples.push(v);
            }

            let bits = encode_adat_bits(&samples, channels, sample_bits, smux).expect("encode");
            let per_wire_frame = 10 + 8 * ADAT_WIRE_SAMPLE_BITS as usize;
            let wire_frames = bits.len() / per_wire_frame;
            let decoded = decode_adat_bits(&bits, wire_frames, sample_bits, smux).expect("decode");

            assert_eq!(decoded.frame_count, frames);
            for f in 0..frames {
                for ch in 0..channels {
                    assert_eq!(
                        decoded.interleaved[f * decoded.channels + ch],
                        samples[f * channels + ch]
                    );
                }
            }
        }
    }
}
