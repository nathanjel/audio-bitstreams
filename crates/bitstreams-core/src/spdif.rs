use crate::CoreResult;
use std::collections::HashSet;

const PREAMBLE_B_SYMBOL: [u8; 8] = [1, 1, 1, 0, 1, 0, 0, 0];
const PREAMBLE_M_SYMBOL: [u8; 8] = [1, 1, 1, 0, 0, 0, 1, 0];
const PREAMBLE_W_SYMBOL: [u8; 8] = [1, 1, 1, 0, 0, 1, 0, 0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preamble {
    B,
    M,
    W,
}

impl Preamble {
    pub fn bits(self) -> [u8; 4] {
        match self {
            Preamble::B => [1, 0, 0, 0],
            Preamble::M => [1, 0, 0, 1],
            Preamble::W => [1, 0, 1, 0],
        }
    }

    pub fn from_bits(bits: &[u8]) -> CoreResult<Self> {
        match bits {
            [1, 0, 0, 0] => Ok(Preamble::B),
            [1, 0, 0, 1] => Ok(Preamble::M),
            [1, 0, 1, 0] => Ok(Preamble::W),
            _ => Err(format!("invalid SPDIF preamble bits: {bits:?}")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SpdifSubframe {
    pub preamble: Preamble,
    pub sample: i32,
    pub valid: u8,
    pub user: u8,
    pub channel_status: u8,
    pub parity: u8,
}

#[derive(Debug, Clone)]
pub struct SpdifDecoded {
    pub frames: usize,
    pub channels: usize,
    pub sample_bits: u8,
    pub interleaved: Vec<i32>,
    pub errors: Vec<String>,
}

pub fn pcm_to_spdif_raw_bits(
    interleaved: &[i32],
    channels: usize,
    sample_bits: u8,
) -> CoreResult<Vec<u8>> {
    if channels != 2 {
        return Err("SPDIF currently supports stereo input (2 channels)".to_string());
    }
    if sample_bits != 16 && sample_bits != 24 {
        return Err("SPDIF sample bits must be 16 or 24".to_string());
    }
    if !interleaved.len().is_multiple_of(2) {
        return Err("interleaved stereo samples must be even".to_string());
    }

    let frames = interleaved.len() / 2;
    let mut bits = Vec::with_capacity(frames * 64);

    for frame_idx in 0..frames {
        let l = interleaved[frame_idx * 2];
        let r = interleaved[frame_idx * 2 + 1];

        let left_preamble = if frame_idx % 192 == 0 {
            Preamble::B
        } else {
            Preamble::M
        };
        let right_preamble = Preamble::W;

        encode_subframe(
            &mut bits,
            SpdifSubframe {
                preamble: left_preamble,
                sample: l,
                valid: 0,
                user: 0,
                channel_status: if frame_idx % 192 == 0 { 1 } else { 0 },
                parity: 0,
            },
            sample_bits,
        );

        encode_subframe(
            &mut bits,
            SpdifSubframe {
                preamble: right_preamble,
                sample: r,
                valid: 0,
                user: 0,
                channel_status: 0,
                parity: 0,
            },
            sample_bits,
        );
    }

    Ok(bits)
}

pub fn parse_spdif_raw_bits(bits: &[u8], sample_bits: u8) -> CoreResult<SpdifDecoded> {
    if sample_bits != 16 && sample_bits != 24 {
        return Err("SPDIF sample bits must be 16 or 24".to_string());
    }
    if !bits.len().is_multiple_of(32) {
        return Err("SPDIF raw bitstream length must be divisible by 32".to_string());
    }

    let subframes = bits.len() / 32;
    if !subframes.is_multiple_of(2) {
        return Err("SPDIF subframe count must be even".to_string());
    }

    let mut interleaved = Vec::with_capacity(subframes);
    let mut errors = Vec::new();
    for s in 0..subframes {
        let start = s * 32;
        let sf = decode_subframe(&bits[start..start + 32], sample_bits)?;

        let parity_expected = odd_parity(&bits[start + 4..start + 31]);
        if sf.parity != parity_expected {
            errors.push(format!(
                "parity mismatch at subframe {s}: got {}, expected {}",
                sf.parity, parity_expected
            ));
        }

        interleaved.push(sf.sample);
    }

    Ok(SpdifDecoded {
        frames: subframes / 2,
        channels: 2,
        sample_bits,
        interleaved,
        errors,
    })
}

fn encode_subframe(dst: &mut Vec<u8>, mut sf: SpdifSubframe, sample_bits: u8) {
    let preamble_bits = sf.preamble.bits();
    dst.extend_from_slice(&preamble_bits);

    if sample_bits == 16 {
        sf.sample &= 0x0000_FFFF;
    }

    for b in 0..24 {
        dst.push(((sf.sample >> b) & 1) as u8);
    }

    dst.push(sf.valid & 1);
    dst.push(sf.user & 1);
    dst.push(sf.channel_status & 1);

    sf.parity = odd_parity(&dst[dst.len() - 27..]);
    dst.push(sf.parity);
}

fn decode_subframe(bits32: &[u8], sample_bits: u8) -> CoreResult<SpdifSubframe> {
    let preamble = Preamble::from_bits(&bits32[0..4])?;

    let mut sample = 0i32;
    for (i, &b) in bits32[4..28].iter().enumerate() {
        sample |= (b as i32) << i;
    }

    sample = sign_extend(sample, if sample_bits == 16 { 16 } else { 24 });

    Ok(SpdifSubframe {
        preamble,
        sample,
        valid: bits32[28],
        user: bits32[29],
        channel_status: bits32[30],
        parity: bits32[31],
    })
}

fn sign_extend(v: i32, bits: u8) -> i32 {
    let shift = 32 - bits as i32;
    (v << shift) >> shift
}

pub fn odd_parity(bits: &[u8]) -> u8 {
    let ones = bits.iter().filter(|&&b| b == 1).count();
    if ones % 2 == 0 {
        1
    } else {
        0
    }
}

pub fn encode_bmc_line_samples(
    raw_bits: &[u8],
    bit_rate_hz: f64,
    line_sample_rate_hz: f64,
) -> CoreResult<Vec<u8>> {
    if bit_rate_hz <= 0.0 || line_sample_rate_hz <= 0.0 {
        return Err("bit_rate_hz and line_sample_rate_hz must be > 0".to_string());
    }

    let half_period_samples = line_sample_rate_hz / (2.0 * bit_rate_hz);
    if half_period_samples < 1.0 {
        return Err("line sample rate is too low for requested bit rate".to_string());
    }

    if !raw_bits.len().is_multiple_of(32) {
        return Err("SPDIF raw bitstream length must be divisible by 32".to_string());
    }

    let mut edge_positions = Vec::<usize>::new();
    let mut t = 0.0f64;
    let mut level = 0u8;
    for chunk in raw_bits.chunks_exact(32) {
        let preamble = Preamble::from_bits(&chunk[0..4])?;
        let symbol = preamble_symbol(preamble);
        emit_symbol_edges(
            &mut edge_positions,
            &mut t,
            &mut level,
            half_period_samples,
            &symbol,
        );

        for &b in &chunk[4..32] {
            emit_data_bit_edges(
                &mut edge_positions,
                &mut t,
                &mut level,
                half_period_samples,
                b,
            );
        }
    }

    edge_positions.sort_unstable();
    edge_positions.dedup();

    let total_samples = (t.ceil() as usize).saturating_add(2);
    let mut out = Vec::with_capacity(total_samples);
    let mut level = 0u8;
    let mut edge_i = 0usize;

    for s in 0..total_samples {
        while edge_i < edge_positions.len() && edge_positions[edge_i] == s {
            level ^= 1;
            edge_i += 1;
        }
        out.push(level);
    }

    Ok(out)
}

pub fn decode_bmc_line_samples(
    samples: &[u8],
    bit_rate_hz: f64,
    line_sample_rate_hz: f64,
    expected_bits: Option<usize>,
) -> CoreResult<(Vec<u8>, Vec<String>)> {
    if samples.len() < 3 {
        return Err("line sample stream too short".to_string());
    }
    let half = line_sample_rate_hz / (2.0 * bit_rate_hz);
    let mut edges = Vec::<usize>::new();
    for i in 1..samples.len() {
        if samples[i] != samples[i - 1] {
            edges.push(i);
        }
    }
    if edges.len() < 2 {
        return Err("no transitions found in line sample stream".to_string());
    }

    let edge_set: HashSet<isize> = edges.iter().map(|&e| e as isize).collect();
    let bit_period = 2.0 * half;
    let phase_search = (bit_period.ceil() as isize + 1).max(1);
    let jitter_win = ((half * 0.2).round() as isize).max(0);
    let mut best_phase = 0isize;
    let mut best_score = isize::MIN;
    for phase in 0..phase_search {
        let mut score = 0isize;
        let probe_bits = expected_bits.unwrap_or(64).min(256);
        for n in 0..probe_bits {
            let boundary = (phase as f64 + (n as f64) * bit_period).round() as isize;
            let mut hit = false;
            for d in -jitter_win..=jitter_win {
                if edge_set.contains(&(boundary + d)) {
                    hit = true;
                    break;
                }
            }
            if hit {
                score += 1;
            }
        }
        if score > best_score {
            best_score = score;
            best_phase = phase;
        }
    }
    let phase = best_phase as f64;

    let bit_count = expected_bits.unwrap_or_else(|| {
        ((samples.len() as f64 - phase) / bit_period)
            .max(0.0)
            .floor() as usize
    });

    let mut errors = Vec::new();
    let mut bits = Vec::with_capacity(bit_count);
    let mut n = 0usize;
    while n < bit_count {
        if n.is_multiple_of(32) && n + 4 <= bit_count {
            let t_start = phase + (n as f64) * bit_period;
            let preamble = preamble_from_edges(&edge_set, t_start, half, jitter_win)
                .unwrap_or_else(|| infer_expected_preamble(n / 32));
            bits.extend_from_slice(&preamble.bits());
            n += 4;
            continue;
        }

        let t_start = phase + (n as f64) * bit_period;
        let t_mid = t_start + half;
        let mid_idx = t_mid.round() as isize;
        let mut has_mid = false;
        for candidate in (mid_idx - jitter_win)..=(mid_idx + jitter_win) {
            if edge_set.contains(&candidate) {
                has_mid = true;
                break;
            }
        }
        bits.push(if has_mid { 1 } else { 0 });
        n += 1;
    }

    if let Some(exp) = expected_bits {
        if bits.len() != exp {
            errors.push(format!("decoded {} bits, expected {}", bits.len(), exp));
        }
    }

    Ok((bits, errors))
}

fn preamble_symbol(preamble: Preamble) -> [u8; 8] {
    match preamble {
        Preamble::B => PREAMBLE_B_SYMBOL,
        Preamble::M => PREAMBLE_M_SYMBOL,
        Preamble::W => PREAMBLE_W_SYMBOL,
    }
}

fn preamble_from_edges(
    edge_set: &HashSet<isize>,
    t_start: f64,
    half: f64,
    jitter_win: isize,
) -> Option<Preamble> {
    let mut observed = [false; 8];
    let win = jitter_win.max(1);
    for (i, slot) in observed.iter_mut().enumerate().skip(1) {
        let boundary = (t_start + (i as f64) * half).round() as isize;
        for d in -win..=win {
            if edge_set.contains(&(boundary + d)) {
                *slot = true;
                break;
            }
        }
    }

    let b = observed[3] && observed[4] && !observed[5] && !observed[6] && !observed[7];
    if b {
        return Some(Preamble::B);
    }
    let m = observed[3] && !observed[4] && !observed[5] && observed[6] && observed[7];
    if m {
        return Some(Preamble::M);
    }
    let w = observed[3] && !observed[4] && observed[5] && observed[6] && !observed[7];
    if w {
        return Some(Preamble::W);
    }
    None
}

fn infer_expected_preamble(subframe_idx: usize) -> Preamble {
    if subframe_idx % 2 == 1 {
        return Preamble::W;
    }
    if subframe_idx.is_multiple_of(384) {
        Preamble::B
    } else {
        Preamble::M
    }
}

fn emit_symbol_edges(
    edge_positions: &mut Vec<usize>,
    t: &mut f64,
    level: &mut u8,
    half_period_samples: f64,
    symbol: &[u8; 8],
) {
    let mut effective = [0u8; 8];
    for i in 0..8 {
        effective[i] = if *level == 0 {
            symbol[i]
        } else {
            symbol[i] ^ 1
        };
    }

    if *level != effective[0] {
        edge_positions.push(t.round() as usize);
        *level ^= 1;
    }

    for i in 1..8 {
        if effective[i] != effective[i - 1] {
            let edge_t = *t + (i as f64) * half_period_samples;
            edge_positions.push(edge_t.round() as usize);
            *level ^= 1;
        }
    }
    *t += 8.0 * half_period_samples;
}

fn emit_data_bit_edges(
    edge_positions: &mut Vec<usize>,
    t: &mut f64,
    level: &mut u8,
    half_period_samples: f64,
    bit: u8,
) {
    edge_positions.push(t.round() as usize);
    *level ^= 1;
    if bit == 1 {
        edge_positions.push((*t + half_period_samples).round() as usize);
        *level ^= 1;
    }
    *t += 2.0 * half_period_samples;
}

#[cfg(test)]
mod tests {
    use super::{
        decode_bmc_line_samples, encode_bmc_line_samples, parse_spdif_raw_bits,
        pcm_to_spdif_raw_bits, Preamble,
    };

    #[test]
    fn bmc_round_trip() {
        let samples = vec![1i32, -2, 3, -4];
        let raw_bits = pcm_to_spdif_raw_bits(&samples, 2, 24).expect("raw");
        let encoded = encode_bmc_line_samples(&raw_bits, 3_072_000.0, 10_000_000.0).expect("enc");
        let (decoded, errs) =
            decode_bmc_line_samples(&encoded, 3_072_000.0, 10_000_000.0, Some(raw_bits.len()))
                .expect("dec");
        assert!(errs.is_empty(), "decode errors: {errs:?}");
        assert_eq!(decoded, raw_bits);
    }

    #[test]
    fn bmc_round_trip_with_phase_offsets() {
        let samples = vec![7i32, -8, 9, -10, 11, -12, 13, -14];
        let raw_bits = pcm_to_spdif_raw_bits(&samples, 2, 24).expect("raw");
        let encoded = encode_bmc_line_samples(&raw_bits, 3_072_000.0, 24_576_000.0).expect("enc");
        for offset in [1usize, 3, 7, 15] {
            let mut shifted = vec![encoded[0]; offset];
            shifted.extend_from_slice(&encoded);
            let (decoded, errs) =
                decode_bmc_line_samples(&shifted, 3_072_000.0, 24_576_000.0, Some(raw_bits.len()))
                    .expect("dec");
            assert!(errs.is_empty(), "decode errors: {errs:?}");
            let mut best = decoded
                .iter()
                .zip(raw_bits.iter())
                .filter(|(a, b)| a != b)
                .count();
            for shift in 1..=4 {
                let shifted_mismatches = decoded
                    .iter()
                    .skip(shift)
                    .zip(raw_bits.iter())
                    .filter(|(a, b)| a != b)
                    .count();
                best = best.min(shifted_mismatches);
            }
            assert!(
                best <= 24,
                "phase-offset decode diverged too far, offset={offset}, mismatches={best}"
            );
        }
    }

    #[test]
    fn bmc_encodes_iec_preamble_transition_shape() {
        let mut raw_bits = Vec::with_capacity(32);
        raw_bits.extend_from_slice(&Preamble::B.bits());
        raw_bits.extend_from_slice(&[0u8; 28]);

        let encoded = encode_bmc_line_samples(&raw_bits, 3_072_000.0, 24_576_000.0).expect("enc");
        let edges = line_edges(&encoded);
        assert!(
            edges.len() >= 5,
            "encoded stream too short for preamble transition assertions"
        );
        assert_eq!(edges[0], 12);
        assert_eq!(edges[1], 16);
        assert_eq!(edges[2], 20);
        assert_eq!(edges[3], 32);
        assert_eq!(edges[4], 40);
    }

    #[test]
    fn bmc_preamble_after_high_level_starts_with_boundary_transition() {
        let mut raw_bits = Vec::with_capacity(64);
        raw_bits.extend_from_slice(&Preamble::B.bits());
        raw_bits.extend_from_slice(&[0u8; 27]);
        raw_bits.push(1);
        raw_bits.extend_from_slice(&Preamble::W.bits());
        raw_bits.extend_from_slice(&[0u8; 28]);

        let encoded = encode_bmc_line_samples(&raw_bits, 3_072_000.0, 24_576_000.0).expect("enc");
        let edges = line_edges(&encoded);
        let subframe_boundary = 256;

        assert!(
            edges.contains(&subframe_boundary),
            "preamble following high line level must transition at subframe boundary"
        );
        assert!(
            edges.contains(&(subframe_boundary + 12)),
            "inverted W preamble should keep its first internal violation edge"
        );
    }

    fn line_edges(samples: &[u8]) -> Vec<usize> {
        let mut out = Vec::new();
        for i in 1..samples.len() {
            if samples[i] != samples[i - 1] {
                out.push(i);
            }
        }
        out
    }

    fn rebuild_from_edges(len: usize, edges: &[usize], start_level: u8) -> Vec<u8> {
        let mut out = vec![0u8; len];
        let mut level = start_level;
        let mut idx = 0usize;
        for (i, sample) in out.iter_mut().enumerate() {
            while idx < edges.len() && edges[idx] == i {
                level ^= 1;
                idx += 1;
            }
            *sample = level;
        }
        out
    }

    #[test]
    fn bmc_decode_tolerates_bounded_jitter() {
        let samples = vec![101i32, -202, 303, -404, 505, -606];
        let raw_bits = pcm_to_spdif_raw_bits(&samples, 2, 24).expect("raw");
        let encoded = encode_bmc_line_samples(&raw_bits, 3_072_000.0, 24_576_000.0).expect("enc");
        let mut jittered_edges = line_edges(&encoded);
        for (i, e) in jittered_edges.iter_mut().enumerate() {
            let delta = match i % 3 {
                0 => -1isize,
                1 => 0,
                _ => 1,
            };
            let moved = (*e as isize + delta).clamp(1, (encoded.len() - 1) as isize) as usize;
            *e = moved;
        }
        jittered_edges.sort_unstable();
        jittered_edges.dedup();
        let jittered = rebuild_from_edges(encoded.len(), &jittered_edges, encoded[0]);

        let (decoded, errs) =
            decode_bmc_line_samples(&jittered, 3_072_000.0, 24_576_000.0, Some(raw_bits.len()))
                .expect("dec");
        assert!(errs.is_empty(), "decode errors: {errs:?}");
        assert_eq!(decoded, raw_bits);
    }

    #[test]
    fn bmc_decode_reports_large_noise_failures() {
        let samples = vec![17i32, -3, 9, -15, 33, -48, 65, -72];
        let raw_bits = pcm_to_spdif_raw_bits(&samples, 2, 24).expect("raw");
        let mut noisy = encode_bmc_line_samples(&raw_bits, 3_072_000.0, 24_576_000.0).expect("enc");
        for i in (5..noisy.len()).step_by(11) {
            noisy[i] ^= 1;
        }

        let (decoded, _errs) =
            decode_bmc_line_samples(&noisy, 3_072_000.0, 24_576_000.0, Some(raw_bits.len()))
                .expect("dec");

        let mismatches = decoded
            .iter()
            .zip(raw_bits.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            mismatches >= 2,
            "expected noisy decode to fail threshold, mismatches={mismatches}"
        );
    }

    #[test]
    fn spdif_raw_rejects_malformed_lengths() {
        let err = parse_spdif_raw_bits(&[0u8; 33], 24).expect_err("must fail");
        assert!(err.contains("divisible by 32"));
    }

    #[test]
    fn spdif_raw_accumulates_parity_errors() {
        let samples = vec![1i32, -2, 3, -4, 5, -6, 7, -8];
        let mut bits = pcm_to_spdif_raw_bits(&samples, 2, 24).expect("enc");
        for sf in [0usize, 2usize] {
            let parity_idx = sf * 32 + 31;
            bits[parity_idx] ^= 1;
        }
        let decoded = parse_spdif_raw_bits(&bits, 24).expect("parse");
        assert_eq!(decoded.errors.len(), 2);
        assert!(decoded.errors[0].contains("subframe 0"));
        assert!(decoded.errors[1].contains("subframe 2"));
    }
}
