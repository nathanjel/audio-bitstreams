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

fn p(root: &Path, rel: &str) -> PathBuf {
    root.join(rel)
}

fn assert_bin_and_meta_roundtrip(
    orig_bin: &Path,
    orig_meta: &Path,
    imported_bin: &Path,
    imported_meta: &Path,
) {
    let orig = fs::read(orig_bin).expect("read orig bin");
    let imp = fs::read(imported_bin).expect("read imported bin");
    assert_eq!(orig, imp, "packed binary mismatch after VCD roundtrip");

    let md_orig: serde_json::Value =
        serde_json::from_slice(&fs::read(orig_meta).expect("orig meta")).expect("orig json");
    let md_imp: serde_json::Value =
        serde_json::from_slice(&fs::read(imported_meta).expect("imp meta")).expect("imp json");

    assert_eq!(md_orig["protocol"], md_imp["protocol"]);
    assert_eq!(md_orig["checksum_xor32"], md_imp["checksum_xor32"]);
    assert_eq!(md_orig["options"], md_imp["options"]);
}

#[test]
fn wave_roundtrip_adat_spdif_raw_spdif_bmc() {
    let tmp = TempDir::new().expect("tempdir");

    // ADAT
    let adat_bin = p(tmp.path(), "adat.bin");
    let adat_meta = p(tmp.path(), "adat.json");
    run_ok(&[
        "gen",
        "adat",
        "--pattern",
        "seq:12,34,56",
        "--frames",
        "128",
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

    let adat_vcd = p(tmp.path(), "adat.vcd");
    let adat_bin_rt = p(tmp.path(), "adat_rt.bin");
    let adat_meta_rt = p(tmp.path(), "adat_rt.json");
    run_ok(&[
        "wave",
        "export",
        "--in-bin",
        adat_bin.to_str().unwrap(),
        "--in-meta",
        adat_meta.to_str().unwrap(),
        "--out-vcd",
        adat_vcd.to_str().unwrap(),
    ]);
    run_ok(&[
        "wave",
        "import",
        "--in-vcd",
        adat_vcd.to_str().unwrap(),
        "--out-bin",
        adat_bin_rt.to_str().unwrap(),
        "--out-meta",
        adat_meta_rt.to_str().unwrap(),
    ]);
    assert_bin_and_meta_roundtrip(&adat_bin, &adat_meta, &adat_bin_rt, &adat_meta_rt);

    // SPDIF raw
    let raw_bin = p(tmp.path(), "spdif_raw.bin");
    let raw_meta = p(tmp.path(), "spdif_raw.json");
    run_ok(&[
        "gen",
        "spdif-raw",
        "--pattern",
        "seq:aa,55,00,ff",
        "--frames",
        "64",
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

    let raw_vcd = p(tmp.path(), "spdif_raw.vcd");
    let raw_bin_rt = p(tmp.path(), "spdif_raw_rt.bin");
    let raw_meta_rt = p(tmp.path(), "spdif_raw_rt.json");
    run_ok(&[
        "wave",
        "export",
        "--in-bin",
        raw_bin.to_str().unwrap(),
        "--in-meta",
        raw_meta.to_str().unwrap(),
        "--out-vcd",
        raw_vcd.to_str().unwrap(),
    ]);
    run_ok(&[
        "wave",
        "import",
        "--in-vcd",
        raw_vcd.to_str().unwrap(),
        "--out-bin",
        raw_bin_rt.to_str().unwrap(),
        "--out-meta",
        raw_meta_rt.to_str().unwrap(),
    ]);
    assert_bin_and_meta_roundtrip(&raw_bin, &raw_meta, &raw_bin_rt, &raw_meta_rt);

    // SPDIF BMC
    let bmc_bin = p(tmp.path(), "spdif_bmc.bin");
    let bmc_meta = p(tmp.path(), "spdif_bmc.json");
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

    let bmc_vcd = p(tmp.path(), "spdif_bmc.vcd");
    let bmc_bin_rt = p(tmp.path(), "spdif_bmc_rt.bin");
    let bmc_meta_rt = p(tmp.path(), "spdif_bmc_rt.json");
    run_ok(&[
        "wave",
        "export",
        "--in-bin",
        bmc_bin.to_str().unwrap(),
        "--in-meta",
        bmc_meta.to_str().unwrap(),
        "--out-vcd",
        bmc_vcd.to_str().unwrap(),
    ]);
    run_ok(&[
        "wave",
        "import",
        "--in-vcd",
        bmc_vcd.to_str().unwrap(),
        "--out-bin",
        bmc_bin_rt.to_str().unwrap(),
        "--out-meta",
        bmc_meta_rt.to_str().unwrap(),
    ]);
    assert_bin_and_meta_roundtrip(&bmc_bin, &bmc_meta, &bmc_bin_rt, &bmc_meta_rt);
}
