#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/lib/common.sh"
ROOT_DIR="$(repo_root_from_script "$SCRIPT_DIR")"
cd "$ROOT_DIR"

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  cat <<'USAGE'
Usage: scripts/smoke.sh [output_dir]

Runs ADAT + SPDIF smoke tests, including WAV data comparisons.
If output_dir is omitted, a unique temp directory is created under /tmp.
All artifacts are kept for inspection.
USAGE
  exit 0
fi

OUT_DIR="$(resolve_output_dir "${1:-}" "bitstreams-smoke")"

LOG_DIR="$OUT_DIR/logs"
ADAT_DIR="$OUT_DIR/adat"
SPDIF_DIR="$OUT_DIR/spdif"
mkdir -p "$LOG_DIR" "$ADAT_DIR" "$SPDIF_DIR"

MASTER_LOG="$LOG_DIR/smoke.log"
: > "$MASTER_LOG"

run_adat() {
  local log_file="$LOG_DIR/adat.log"
  : > "$log_file"

  run_cmd "$log_file" cargo run --quiet --bin bitstreams -- gen adat \
    --pattern seq:00,ff,aa \
    --frames 256 --channels 8 --sample-rate 48000 --sample-bits 24 --smux none \
    --out-bin "$ADAT_DIR/adat_base.bin" --out-meta "$ADAT_DIR/adat_base.json"

  run_cmd "$log_file" cargo run --quiet --bin bitstreams -- gen adat \
    --pattern seq:12,34,56 \
    --frames 256 --channels 4 --sample-rate 96000 --sample-bits 24 --smux 2x \
    --out-bin "$ADAT_DIR/adat_smux.bin" --out-meta "$ADAT_DIR/adat_smux.json"

  run_cmd "$log_file" cargo run --quiet --bin bitstreams -- parse adat \
    --in-bin "$ADAT_DIR/adat_base.bin" --in-meta "$ADAT_DIR/adat_base.json" \
    --out-wav "$ADAT_DIR/adat_base_decoded.wav"

  run_cmd "$log_file" cargo run --quiet --bin bitstreams -- parse adat \
    --in-bin "$ADAT_DIR/adat_smux.bin" --in-meta "$ADAT_DIR/adat_smux.json" \
    --out-wav "$ADAT_DIR/adat_smux_decoded.wav"

  run_cmd "$log_file" cargo run --quiet --bin bitstreams -- validate \
    --protocol adat \
    --in-bin "$ADAT_DIR/adat_base.bin" --in-meta "$ADAT_DIR/adat_base.json" \
    --against-pattern seq:00,ff,aa \
    --report-json "$ADAT_DIR/validate_adat_base.json"

  run_cmd "$log_file" cargo run --quiet --bin bitstreams -- validate \
    --protocol adat \
    --in-bin "$ADAT_DIR/adat_smux.bin" --in-meta "$ADAT_DIR/adat_smux.json" \
    --against-pattern seq:12,34,56 \
    --report-json "$ADAT_DIR/validate_adat_smux.json"
}

run_spdif() {
  local log_file="$LOG_DIR/spdif.log"
  : > "$log_file"

  run_cmd "$log_file" cargo run --quiet --bin bitstreams -- gen spdif-raw \
    --pattern seq:aa,55,00,ff \
    --frames 512 --channels 2 --sample-rate 48000 --sample-bits 24 \
    --out-bin "$SPDIF_DIR/spdif_raw.bin" --out-meta "$SPDIF_DIR/spdif_raw.json"

  run_cmd "$log_file" cargo run --quiet --bin bitstreams -- gen spdif-bmc \
    --input-raw-bin "$SPDIF_DIR/spdif_raw.bin" --input-raw-meta "$SPDIF_DIR/spdif_raw.json" \
    --line-fs 10000000 \
    --out-bin "$SPDIF_DIR/spdif_bmc.bin" --out-meta "$SPDIF_DIR/spdif_bmc.json"

  run_cmd "$log_file" cargo run --quiet --bin bitstreams -- parse spdif-raw \
    --in-bin "$SPDIF_DIR/spdif_raw.bin" --in-meta "$SPDIF_DIR/spdif_raw.json" \
    --out-wav "$SPDIF_DIR/spdif_from_raw.wav"

  run_cmd "$log_file" cargo run --quiet --bin bitstreams -- parse spdif-bmc \
    --in-bin "$SPDIF_DIR/spdif_bmc.bin" --in-meta "$SPDIF_DIR/spdif_bmc.json" \
    --out-wav "$SPDIF_DIR/spdif_from_bmc.wav" \
    --out-raw-bin "$SPDIF_DIR/spdif_raw_recovered.bin" \
    --out-raw-meta "$SPDIF_DIR/spdif_raw_recovered.json"

  run_cmd "$log_file" cargo run --quiet --bin bitstreams -- validate \
    --protocol spdif-raw \
    --in-bin "$SPDIF_DIR/spdif_raw.bin" --in-meta "$SPDIF_DIR/spdif_raw.json" \
    --against-pattern seq:aa,55,00,ff \
    --report-json "$SPDIF_DIR/validate_spdif_raw.json"

  run_cmd "$log_file" cargo run --quiet --bin bitstreams -- validate \
    --protocol spdif-bmc \
    --in-bin "$SPDIF_DIR/spdif_bmc.bin" --in-meta "$SPDIF_DIR/spdif_bmc.json" \
    --against-pattern seq:aa,55,00,ff \
    --report-json "$SPDIF_DIR/validate_spdif_bmc.json"
}

if [[ "${BITSTREAMS_SKIP_CARGO_TESTS:-0}" == "1" ]]; then
  log_msg "$MASTER_LOG" "Skipping cargo tests (BITSTREAMS_SKIP_CARGO_TESTS=1)"
else
  log_msg "$MASTER_LOG" "Running cargo tests"
  cargo test >> "$MASTER_LOG" 2>&1
fi

log_msg "$MASTER_LOG" "Running ADAT and SPDIF smoke flows in parallel"
run_adat &
ADAT_PID=$!
run_spdif &
SPDIF_PID=$!

wait "$ADAT_PID"
wait "$SPDIF_PID"

log_msg "$MASTER_LOG" "Running binary/WAV comparisons"
OUT_DIR="$OUT_DIR" python3 - << 'PY' >> "$MASTER_LOG" 2>&1
import json
import os
import pathlib
import wave

root = pathlib.Path(os.environ["OUT_DIR"])
adat = root / "adat"
spdif = root / "spdif"


def read_wav_payload(path):
    with wave.open(str(path), "rb") as w:
        params = {
            "channels": w.getnchannels(),
            "sampwidth": w.getsampwidth(),
            "framerate": w.getframerate(),
            "frames": w.getnframes(),
        }
        payload = w.readframes(w.getnframes())
    return params, payload


def pattern_bytes(expr, total_len):
    if expr == "zeros":
        return bytes([0] * total_len)
    if expr == "ones":
        return bytes([0xFF] * total_len)
    if expr.startswith("seq:"):
        seq = [int(x.strip().replace("0x", ""), 16) for x in expr[4:].split(",")]
        out = bytearray()
        while len(out) < total_len:
            rem = total_len - len(out)
            out.extend(seq[:rem])
        return bytes(out)
    raise ValueError(f"unsupported pattern {expr}")


def assert_eq(a, b, msg):
    if a != b:
        raise AssertionError(msg)

# ADAT base WAV comparison against expected pattern bytes
base_params, base_payload = read_wav_payload(adat / "adat_base_decoded.wav")
assert_eq(base_params["channels"], 8, "ADAT base channels mismatch")
assert_eq(base_params["sampwidth"], 3, "ADAT base sample width mismatch")
assert_eq(base_params["framerate"], 48000, "ADAT base sample rate mismatch")
base_expected = pattern_bytes("seq:00,ff,aa", len(base_payload))
assert_eq(base_payload, base_expected, "ADAT base WAV payload mismatch vs pattern")

# ADAT S/MUX WAV comparison against expected pattern bytes (decode is half frame count at 2x)
smux_params, smux_payload = read_wav_payload(adat / "adat_smux_decoded.wav")
assert_eq(smux_params["channels"], 4, "ADAT smux channels mismatch")
assert_eq(smux_params["sampwidth"], 3, "ADAT smux sample width mismatch")
assert_eq(smux_params["framerate"], 96000, "ADAT smux sample rate mismatch")
smux_expected = pattern_bytes("seq:12,34,56", len(smux_payload))
assert_eq(smux_payload, smux_expected, "ADAT smux WAV payload mismatch vs pattern")

# SPDIF WAV-to-WAV comparison
raw_params, raw_payload = read_wav_payload(spdif / "spdif_from_raw.wav")
bmc_params, bmc_payload = read_wav_payload(spdif / "spdif_from_bmc.wav")
assert_eq(raw_params, bmc_params, "SPDIF WAV parameter mismatch (raw vs bmc)")
assert_eq(raw_payload, bmc_payload, "SPDIF WAV payload mismatch (raw vs bmc)")

# SPDIF recovered raw binary should match original raw binary
with open(spdif / "spdif_raw.bin", "rb") as f:
    original_raw = f.read()
with open(spdif / "spdif_raw_recovered.bin", "rb") as f:
    recovered_raw = f.read()
assert_eq(original_raw, recovered_raw, "Recovered SPDIF raw binary mismatch")

summary = {
    "adat_base_wav_bytes": len(base_payload),
    "adat_smux_wav_bytes": len(smux_payload),
    "spdif_wav_bytes": len(raw_payload),
    "checks": {
        "adat_base_wav_matches_pattern": True,
        "adat_smux_wav_matches_pattern": True,
        "spdif_raw_wav_equals_bmc_wav": True,
        "spdif_raw_bin_equals_recovered_bin": True,
    },
}

with open(root / "summary.json", "w", encoding="utf-8") as f:
    json.dump(summary, f, indent=2)

print("WAV/binary comparisons passed")
PY

log_msg "$MASTER_LOG" "Smoke run completed successfully"
log_msg "$MASTER_LOG" "Artifacts kept at: $OUT_DIR"

printf '%s\n' "$OUT_DIR"
