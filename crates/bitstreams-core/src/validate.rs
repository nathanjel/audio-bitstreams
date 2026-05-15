use crate::format::{Protocol, ValidationError, ValidationReport};
use crate::pattern::parse_pattern_bytes;
use crate::wav::PcmData;

pub fn samples_to_le_bytes(interleaved: &[i32], sample_bits: u8) -> Vec<u8> {
    let bytes_per_sample = (sample_bits / 8) as usize;
    let mut out = Vec::with_capacity(interleaved.len() * bytes_per_sample);
    for &s in interleaved {
        let le = s.to_le_bytes();
        out.extend_from_slice(&le[..bytes_per_sample]);
    }
    out
}

pub fn validate_against_pattern(
    protocol: Protocol,
    actual_samples: &[i32],
    sample_bits: u8,
    pattern_expr: &str,
    strict_errors: &[String],
) -> ValidationReport {
    let actual = samples_to_le_bytes(actual_samples, sample_bits);
    let expected = match parse_pattern_bytes(pattern_expr, actual.len()) {
        Ok(v) => v,
        Err(e) => {
            return ValidationReport {
                pass: false,
                protocol,
                compared_items: 0,
                warnings: vec![],
                errors: vec![ValidationError {
                    code: "pattern-parse".to_string(),
                    message: e,
                    at: None,
                }],
            }
        }
    };

    let mut errors = strict_errors
        .iter()
        .map(|e| ValidationError {
            code: "decode".to_string(),
            message: e.clone(),
            at: None,
        })
        .collect::<Vec<_>>();

    let mut compared = 0u64;
    for i in 0..actual.len().min(expected.len()) {
        compared += 1;
        if actual[i] != expected[i] {
            errors.push(ValidationError {
                code: "payload-mismatch".to_string(),
                message: format!(
                    "byte mismatch: got {:02x}, expected {:02x}",
                    actual[i], expected[i]
                ),
                at: Some(i as u64),
            });
            break;
        }
    }

    ValidationReport {
        pass: errors.is_empty(),
        protocol,
        compared_items: compared,
        warnings: vec![],
        errors,
    }
}

pub fn validate_against_wav(
    protocol: Protocol,
    actual_samples: &[i32],
    wav: &PcmData,
    strict_errors: &[String],
) -> ValidationReport {
    let mut errors = strict_errors
        .iter()
        .map(|e| ValidationError {
            code: "decode".to_string(),
            message: e.clone(),
            at: None,
        })
        .collect::<Vec<_>>();

    let mut compared = 0u64;
    for (i, (actual, expected)) in actual_samples
        .iter()
        .zip(wav.interleaved.iter())
        .enumerate()
    {
        compared += 1;
        if actual != expected {
            errors.push(ValidationError {
                code: "payload-mismatch".to_string(),
                message: format!("sample mismatch: got {}, expected {}", actual, expected),
                at: Some(i as u64),
            });
            break;
        }
    }

    if actual_samples.len() != wav.interleaved.len() {
        errors.push(ValidationError {
            code: "length-mismatch".to_string(),
            message: format!(
                "decoded samples {} differ from WAV samples {}",
                actual_samples.len(),
                wav.interleaved.len()
            ),
            at: None,
        });
    }

    ValidationReport {
        pass: errors.is_empty(),
        protocol,
        compared_items: compared,
        warnings: vec![],
        errors,
    }
}
