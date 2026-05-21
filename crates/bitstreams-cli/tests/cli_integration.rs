use assert_cmd::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

fn run_ok(args: &[&str]) {
    let mut cmd = Command::cargo_bin("bitstreams").expect("binary");
    cmd.args(args);
    cmd.assert().success();
}

fn run_fail(args: &[&str], needle: &str) {
    let mut cmd = Command::cargo_bin("bitstreams").expect("binary");
    cmd.args(args);
    cmd.assert().failure().stderr(pred(needle));
}

fn pred(s: &str) -> impl predicates::Predicate<str> {
    predicates::str::contains(s)
}

fn p(root: &Path, rel: &str) -> PathBuf {
    root.join(rel)
}

#[test]
fn adat_gen_parse_validate_and_strict_metadata_checks() {
    let tmp = TempDir::new().expect("tempdir");
    let adat_bin = p(tmp.path(), "adat.bin");
    let adat_meta = p(tmp.path(), "adat.json");
    let adat_wav = p(tmp.path(), "adat.wav");
    let adat_report = p(tmp.path(), "adat_validate.json");

    run_ok(&[
        "gen",
        "adat",
        "--pattern",
        "seq:12,34,56",
        "--frames",
        "96",
        "--channels",
        "4",
        "--sample-rate",
        "96000",
        "--sample-bits",
        "24",
        "--smux",
        "2x",
        "--out-bin",
        adat_bin.to_str().unwrap(),
        "--out-meta",
        adat_meta.to_str().unwrap(),
    ]);

    run_ok(&[
        "parse",
        "adat",
        "--in-bin",
        adat_bin.to_str().unwrap(),
        "--in-meta",
        adat_meta.to_str().unwrap(),
        "--out-channels",
        "2,1,2,3-3",
        "--out-wav",
        adat_wav.to_str().unwrap(),
    ]);

    run_ok(&[
        "validate",
        "--protocol",
        "adat",
        "--in-bin",
        adat_bin.to_str().unwrap(),
        "--in-meta",
        adat_meta.to_str().unwrap(),
        "--against-pattern",
        "seq:12,34,56",
        "--report-json",
        adat_report.to_str().unwrap(),
    ]);

    run_fail(
        &[
            "parse",
            "adat",
            "--in-bin",
            adat_bin.to_str().unwrap(),
            "--in-meta",
            adat_meta.to_str().unwrap(),
            "--out-channels",
            "99",
            "--out-wav",
            adat_wav.to_str().unwrap(),
        ],
        "out of range",
    );

    let mut md: serde_json::Value =
        serde_json::from_slice(&fs::read(&adat_meta).expect("read meta")).expect("json");
    md["options"]["adat_format"] = serde_json::Value::String("legacy-v1".to_string());
    fs::write(
        &adat_meta,
        serde_json::to_vec_pretty(&md).expect("serialize"),
    )
    .expect("write");

    run_fail(
        &[
            "parse",
            "adat",
            "--in-bin",
            adat_bin.to_str().unwrap(),
            "--in-meta",
            adat_meta.to_str().unwrap(),
            "--out-wav",
            adat_wav.to_str().unwrap(),
        ],
        "strict-v3",
    );
}

#[test]
fn spdif_raw_and_bmc_round_trip_validation() {
    let tmp = TempDir::new().expect("tempdir");
    let raw_bin = p(tmp.path(), "spdif_raw.bin");
    let raw_meta = p(tmp.path(), "spdif_raw.json");
    let raw_wav = p(tmp.path(), "spdif_raw.wav");
    let raw_report = p(tmp.path(), "spdif_raw_validate.json");

    run_ok(&[
        "gen",
        "spdif-raw",
        "--pattern",
        "seq:aa,55,00,ff",
        "--frames",
        "128",
        "--channels",
        "2",
        "--sample-rate",
        "48000",
        "--sample-bits",
        "24",
        "--out-bin",
        raw_bin.to_str().unwrap(),
        "--out-meta",
        raw_meta.to_str().unwrap(),
    ]);

    run_ok(&[
        "parse",
        "spdif-raw",
        "--in-bin",
        raw_bin.to_str().unwrap(),
        "--in-meta",
        raw_meta.to_str().unwrap(),
        "--out-wav",
        raw_wav.to_str().unwrap(),
    ]);

    run_ok(&[
        "validate",
        "--protocol",
        "spdif-raw",
        "--in-bin",
        raw_bin.to_str().unwrap(),
        "--in-meta",
        raw_meta.to_str().unwrap(),
        "--against-pattern",
        "seq:aa,55,00,ff",
        "--report-json",
        raw_report.to_str().unwrap(),
    ]);

    let bmc_bin = p(tmp.path(), "spdif_bmc.bin");
    let bmc_meta = p(tmp.path(), "spdif_bmc.json");
    let bmc_wav = p(tmp.path(), "spdif_bmc.wav");
    let bmc_report = p(tmp.path(), "spdif_bmc_validate.json");

    run_ok(&[
        "gen",
        "spdif-bmc",
        "--input-raw-bin",
        raw_bin.to_str().unwrap(),
        "--input-raw-meta",
        raw_meta.to_str().unwrap(),
        "--line-fs",
        "10000000",
        "--out-bin",
        bmc_bin.to_str().unwrap(),
        "--out-meta",
        bmc_meta.to_str().unwrap(),
    ]);

    run_ok(&[
        "parse",
        "spdif-bmc",
        "--in-bin",
        bmc_bin.to_str().unwrap(),
        "--in-meta",
        bmc_meta.to_str().unwrap(),
        "--out-wav",
        bmc_wav.to_str().unwrap(),
    ]);

    run_ok(&[
        "validate",
        "--protocol",
        "spdif-bmc",
        "--in-bin",
        bmc_bin.to_str().unwrap(),
        "--in-meta",
        bmc_meta.to_str().unwrap(),
        "--against-pattern",
        "seq:aa,55,00,ff",
        "--report-json",
        bmc_report.to_str().unwrap(),
    ]);

    // SPDIF 16-bit path: ensure BMC decode auto-detects and validates correctly.
    let raw16_bin = p(tmp.path(), "spdif_raw_16.bin");
    let raw16_meta = p(tmp.path(), "spdif_raw_16.json");
    let bmc16_bin = p(tmp.path(), "spdif_bmc_16.bin");
    let bmc16_meta = p(tmp.path(), "spdif_bmc_16.json");
    let bmc16_wav = p(tmp.path(), "spdif_bmc_16.wav");
    let bmc16_report = p(tmp.path(), "spdif_bmc_16_validate.json");
    let raw16_recovered_bin = p(tmp.path(), "spdif_raw_16_recovered.bin");
    let raw16_recovered_meta = p(tmp.path(), "spdif_raw_16_recovered.json");

    run_ok(&[
        "gen",
        "spdif-raw",
        "--pattern",
        "seq:00,80,ff,7f,00,00,34,12",
        "--frames",
        "128",
        "--channels",
        "2",
        "--sample-rate",
        "48000",
        "--sample-bits",
        "16",
        "--out-bin",
        raw16_bin.to_str().unwrap(),
        "--out-meta",
        raw16_meta.to_str().unwrap(),
    ]);

    run_ok(&[
        "gen",
        "spdif-bmc",
        "--input-raw-bin",
        raw16_bin.to_str().unwrap(),
        "--input-raw-meta",
        raw16_meta.to_str().unwrap(),
        "--line-fs",
        "10000000",
        "--out-bin",
        bmc16_bin.to_str().unwrap(),
        "--out-meta",
        bmc16_meta.to_str().unwrap(),
    ]);

    run_ok(&[
        "parse",
        "spdif-bmc",
        "--in-bin",
        bmc16_bin.to_str().unwrap(),
        "--in-meta",
        bmc16_meta.to_str().unwrap(),
        "--out-wav",
        bmc16_wav.to_str().unwrap(),
        "--out-raw-bin",
        raw16_recovered_bin.to_str().unwrap(),
        "--out-raw-meta",
        raw16_recovered_meta.to_str().unwrap(),
    ]);

    run_ok(&[
        "validate",
        "--protocol",
        "spdif-bmc",
        "--in-bin",
        bmc16_bin.to_str().unwrap(),
        "--in-meta",
        bmc16_meta.to_str().unwrap(),
        "--against-pattern",
        "seq:00,80,ff,7f,00,00,34,12",
        "--report-json",
        bmc16_report.to_str().unwrap(),
    ]);

    let recovered_meta: serde_json::Value =
        serde_json::from_slice(&fs::read(&raw16_recovered_meta).expect("read recovered raw meta"))
            .expect("parse recovered raw meta");
    assert_eq!(recovered_meta["sample_bits"], 16);
}
