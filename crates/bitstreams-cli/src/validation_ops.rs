use crate::adat_ops::decode_adat_for_validate;
use crate::args::ValidateArgs;
use crate::metadata_helpers::{parse_protocol, same_protocol};
use crate::spdif_ops::{decode_spdif_bmc_for_validate, decode_spdif_raw_for_validate};
use bitstreams_core::format::{read_metadata, write_report, Protocol};
use bitstreams_core::validate::{validate_against_pattern, validate_against_wav};
use bitstreams_core::wav::read_wav_pcm;

pub fn run_validate(args: ValidateArgs) -> Result<(), String> {
    let protocol = parse_protocol(&args.protocol)?;
    let md = read_metadata(&args.in_meta)?;
    if !same_protocol(protocol, md.protocol) {
        return Err("requested --protocol does not match metadata protocol".to_string());
    }

    let (actual_samples, strict_errors, sample_bits) = match protocol {
        Protocol::Adat => {
            let (samples, bits) = decode_adat_for_validate(&args.in_bin, &args.in_meta)?;
            (samples, Vec::new(), bits)
        }
        Protocol::SpdifRaw => {
            decode_spdif_raw_for_validate(&args.in_bin, &args.in_meta, args.continue_on_error)?
        }
        Protocol::SpdifBmc => {
            decode_spdif_bmc_for_validate(&args.in_bin, &args.in_meta, args.continue_on_error)?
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
