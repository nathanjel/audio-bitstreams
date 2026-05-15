use crate::CoreResult;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct PcmData {
    pub sample_rate_hz: u32,
    pub channels: usize,
    pub sample_bits: u8,
    pub frames: usize,
    pub interleaved: Vec<i32>,
}

pub fn read_wav_pcm(path: &Path) -> CoreResult<PcmData> {
    let mut r = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = r.spec();
    if spec.sample_format != hound::SampleFormat::Int {
        return Err("only PCM int WAV is supported".to_string());
    }
    if !(spec.bits_per_sample == 16 || spec.bits_per_sample == 24) {
        return Err(format!(
            "only 16/24-bit WAV supported, got {}",
            spec.bits_per_sample
        ));
    }

    let mut interleaved = Vec::new();
    match spec.bits_per_sample {
        16 => {
            for s in r.samples::<i16>() {
                interleaved.push(s.map_err(|e| e.to_string())? as i32);
            }
        }
        24 => {
            for s in r.samples::<i32>() {
                interleaved.push(s.map_err(|e| e.to_string())?);
            }
        }
        _ => unreachable!(),
    }

    let channels = spec.channels as usize;
    if channels == 0 {
        return Err("invalid channel count".to_string());
    }
    let frames = interleaved.len() / channels;

    Ok(PcmData {
        sample_rate_hz: spec.sample_rate,
        channels,
        sample_bits: spec.bits_per_sample as u8,
        frames,
        interleaved,
    })
}

pub fn write_wav_pcm(path: &Path, pcm: &PcmData) -> CoreResult<()> {
    let spec = hound::WavSpec {
        channels: pcm.channels as u16,
        sample_rate: pcm.sample_rate_hz,
        bits_per_sample: pcm.sample_bits as u16,
        sample_format: hound::SampleFormat::Int,
    };

    let mut w = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    match pcm.sample_bits {
        16 => {
            for s in &pcm.interleaved {
                let clamped = clamp_to_bits(*s, 16);
                w.write_sample(clamped as i16).map_err(|e| e.to_string())?;
            }
        }
        24 => {
            for s in &pcm.interleaved {
                let clamped = clamp_to_bits(*s, 24);
                w.write_sample(clamped).map_err(|e| e.to_string())?;
            }
        }
        _ => return Err("write_wav_pcm supports only 16/24-bit".to_string()),
    }
    w.finalize().map_err(|e| e.to_string())
}

fn clamp_to_bits(v: i32, bits: u8) -> i32 {
    let min = -(1i32 << (bits - 1));
    let max = (1i32 << (bits - 1)) - 1;
    v.clamp(min, max)
}
