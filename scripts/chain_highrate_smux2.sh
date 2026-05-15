#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/lib/common.sh"
ROOT_DIR="$(repo_root_from_script "$SCRIPT_DIR")"
cd "$ROOT_DIR"

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  cat <<'USAGE'
Usage: scripts/chain_highrate_smux2.sh [output_dir] [sample_rate] [line_fs] [smux]

High-rate 2ch end-to-end chain:
  wav1 -> SPDIF raw -> SPDIF BMC -> wav2 -> ADAT (S/MUX) -> wav3

Defaults:
  sample_rate = 96000
  line_fs     = 25000000
  smux        = 2x

Writes summary.json with strict equality checks and keeps all artifacts.
USAGE
  exit 0
fi

OUT_DIR="$(resolve_output_dir "${1:-}" "bitstreams-highrate-smux2")"

SAMPLE_RATE="${2:-96000}"
LINE_FS="${3:-25000000}"
SMUX_MODE="${4:-2x}"
case "$SMUX_MODE" in
  none|1x|x1|smux1) SMUX_MODE="1x"; SMUX_FACTOR=1 ;;
  2x|x2|smux2) SMUX_MODE="2x"; SMUX_FACTOR=2 ;;
  4x|x4|smux4) SMUX_MODE="4x"; SMUX_FACTOR=4 ;;
  *) echo "Unsupported smux mode: $SMUX_MODE" >&2; exit 1 ;;
esac

LOG_FILE="$OUT_DIR/chain.log"
: > "$LOG_FILE"

WAV1="$OUT_DIR/wav1.wav"
WAV2_RAW="$OUT_DIR/wav2_from_spdif_raw.wav"
WAV2_BMC="$OUT_DIR/wav2_from_spdif_bmc.wav"
WAV3_FULL="$OUT_DIR/wav3_from_adat_smux_full.wav"
WAV3_ST="$OUT_DIR/wav3_from_adat_smux_stereo.wav"

SPDIF_RAW_BIN="$OUT_DIR/spdif_raw.bin"
SPDIF_RAW_META="$OUT_DIR/spdif_raw.json"
SPDIF_BMC_BIN="$OUT_DIR/spdif_bmc.bin"
SPDIF_BMC_META="$OUT_DIR/spdif_bmc.json"
SPDIF_REC_RAW_BIN="$OUT_DIR/spdif_raw_recovered.bin"
SPDIF_REC_RAW_META="$OUT_DIR/spdif_raw_recovered.json"

ADAT_BIN="$OUT_DIR/adat_smux.bin"
ADAT_META="$OUT_DIR/adat_smux.json"

log_msg "$LOG_FILE" "Generating deterministic high-rate source WAV (2ch, ${SAMPLE_RATE} Hz)"
OUT_WAV="$WAV1" SAMPLE_RATE="$SAMPLE_RATE" python3 - << 'PY' >> "$LOG_FILE" 2>&1
import math
import os
import wave

out = os.environ["OUT_WAV"]
rate = int(os.environ["SAMPLE_RATE"])
frames = 2048

with wave.open(out, "wb") as w:
    w.setnchannels(2)
    w.setsampwidth(3)
    w.setframerate(rate)
    payload = bytearray()
    for n in range(frames):
        l = int(0.72 * ((1 << 23) - 1) * math.sin(2 * math.pi * 3000 * n / rate))
        r = int(0.61 * ((1 << 23) - 1) * math.sin(2 * math.pi * 7000 * n / rate + 0.37))
        payload.extend(int(l).to_bytes(3, "little", signed=True))
        payload.extend(int(r).to_bytes(3, "little", signed=True))
    w.writeframes(payload)
PY

log_msg "$LOG_FILE" "SPDIF raw encode/decode"
run_cmd "$LOG_FILE" cargo run --quiet --bin bitstreams -- gen spdif-raw \
  --input-wav "$WAV1" \
  --out-bin "$SPDIF_RAW_BIN" --out-meta "$SPDIF_RAW_META"
run_cmd "$LOG_FILE" cargo run --quiet --bin bitstreams -- parse spdif-raw \
  --in-bin "$SPDIF_RAW_BIN" --in-meta "$SPDIF_RAW_META" \
  --out-wav "$WAV2_RAW"

log_msg "$LOG_FILE" "SPDIF BMC encode/decode at line_fs=${LINE_FS}"
run_cmd "$LOG_FILE" cargo run --quiet --bin bitstreams -- gen spdif-bmc \
  --input-raw-bin "$SPDIF_RAW_BIN" --input-raw-meta "$SPDIF_RAW_META" \
  --line-fs "$LINE_FS" \
  --out-bin "$SPDIF_BMC_BIN" --out-meta "$SPDIF_BMC_META"
run_cmd "$LOG_FILE" cargo run --quiet --bin bitstreams -- parse spdif-bmc \
  --in-bin "$SPDIF_BMC_BIN" --in-meta "$SPDIF_BMC_META" \
  --out-wav "$WAV2_BMC" \
  --out-raw-bin "$SPDIF_REC_RAW_BIN" --out-raw-meta "$SPDIF_REC_RAW_META"

log_msg "$LOG_FILE" "ADAT S/MUX ${SMUX_MODE} encode/decode (2ch source)"
run_cmd "$LOG_FILE" cargo run --quiet --bin bitstreams -- gen adat \
  --input-wav "$WAV2_BMC" \
  --smux "$SMUX_MODE" \
  --out-bin "$ADAT_BIN" --out-meta "$ADAT_META"
run_cmd "$LOG_FILE" cargo run --quiet --bin bitstreams -- parse adat \
  --in-bin "$ADAT_BIN" --in-meta "$ADAT_META" \
  --out-wav "$WAV3_FULL"
run_cmd "$LOG_FILE" cargo run --quiet --bin bitstreams -- parse adat \
  --in-bin "$ADAT_BIN" --in-meta "$ADAT_META" \
  --out-channels 1-2 \
  --out-wav "$WAV3_ST"

log_msg "$LOG_FILE" "Comparing WAVs and recovered bitstreams"
OUT_DIR="$OUT_DIR" SMUX_FACTOR="$SMUX_FACTOR" python3 - << 'PY' >> "$LOG_FILE" 2>&1
import json
import os
import wave
from pathlib import Path

root = Path(os.environ["OUT_DIR"])
smux_factor = int(os.environ["SMUX_FACTOR"])


def read_wav(path: Path):
    with wave.open(str(path), "rb") as w:
        params = {
            "channels": w.getnchannels(),
            "sampwidth": w.getsampwidth(),
            "framerate": w.getframerate(),
            "frames": w.getnframes(),
        }
        payload = w.readframes(w.getnframes())
    return params, payload

p1, d1 = read_wav(root / "wav1.wav")
p2r, d2r = read_wav(root / "wav2_from_spdif_raw.wav")
p2b, d2b = read_wav(root / "wav2_from_spdif_bmc.wav")
p3f, d3f = read_wav(root / "wav3_from_adat_smux_full.wav")
p3s, d3s = read_wav(root / "wav3_from_adat_smux_stereo.wav")

with open(root / "spdif_raw.bin", "rb") as f:
    raw = f.read()
with open(root / "spdif_raw_recovered.bin", "rb") as f:
    recovered = f.read()

report = {
    "wav1_params": p1,
    "wav2_raw_params": p2r,
    "wav2_bmc_params": p2b,
    "wav3_full_params": p3f,
    "wav3_stereo_params": p3s,
    "checks": {
        "wav1_equals_wav2_raw_exact": p1 == p2r and d1 == d2r,
        "wav2_raw_equals_wav2_bmc_exact": p2r == p2b and d2r == d2b,
        "wav2_bmc_equals_wav3_stereo_exact": p2b == p3s and d2b == d3s,
        "wav1_equals_wav3_stereo_exact": p1 == p3s and d1 == d3s,
        "spdif_raw_equals_recovered_raw": raw == recovered,
        "adat_smux_full_has_expected_channels": p3f["channels"] == (8 // smux_factor),
        "adat_smux_extra_channels_zero": False,
    },
}

# confirm channels above first two are zero for 2ch source model
frame_bytes = p3f["channels"] * p3f["sampwidth"]
zero = True
for i in range(p3f["frames"]):
    frame = d3f[i * frame_bytes:(i + 1) * frame_bytes]
    if any(b != 0 for b in frame[6:]):
        zero = False
        break
report["checks"]["adat_smux_extra_channels_zero"] = zero

with open(root / "summary.json", "w", encoding="utf-8") as f:
    json.dump(report, f, indent=2)

print(json.dumps(report, indent=2))

must_pass = [
    "wav1_equals_wav2_raw_exact",
    "wav2_raw_equals_wav2_bmc_exact",
    "wav2_bmc_equals_wav3_stereo_exact",
    "wav1_equals_wav3_stereo_exact",
    "spdif_raw_equals_recovered_raw",
    "adat_smux_full_has_expected_channels",
    "adat_smux_extra_channels_zero",
]
for k in must_pass:
    if not report["checks"][k]:
        raise SystemExit(f"FAILED: {k}")
PY

log_msg "$LOG_FILE" "High-rate S/MUX ${SMUX_MODE} chain completed"
log_msg "$LOG_FILE" "Artifacts kept at: $OUT_DIR"
printf '%s\n' "$OUT_DIR"
