use std::path::PathBuf;
use std::process::Command;
use tempfile::TempDir;

#[test]
fn smoke_script_produces_summary_keys() {
    let tmp = TempDir::new().expect("tempdir");
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace crates")
        .parent()
        .expect("workspace root")
        .to_path_buf();

    let script = repo_root.join("scripts/smoke.sh");
    let status = Command::new("bash")
        .arg(script)
        .arg(tmp.path())
        .env("BITSTREAMS_SKIP_CARGO_TESTS", "1")
        .current_dir(&repo_root)
        .status()
        .expect("run smoke script");
    assert!(status.success(), "smoke script failed with status {status}");

    let summary_path = tmp.path().join("summary.json");
    let summary: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&summary_path).expect("summary.json missing"))
            .expect("summary json parse");

    for key in [
        "adat_base_wav_bytes",
        "adat_smux_wav_bytes",
        "spdif_wav_bytes",
        "checks",
    ] {
        assert!(summary.get(key).is_some(), "missing summary key: {key}");
    }

    let checks = summary
        .get("checks")
        .and_then(|v| v.as_object())
        .expect("checks object");
    for key in [
        "adat_base_wav_matches_pattern",
        "adat_smux_wav_matches_pattern",
        "spdif_raw_wav_equals_bmc_wav",
        "spdif_raw_bin_equals_recovered_bin",
    ] {
        assert_eq!(
            checks.get(key).and_then(|v| v.as_bool()),
            Some(true),
            "check failed: {key}"
        );
    }
}
