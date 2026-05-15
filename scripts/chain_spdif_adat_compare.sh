#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  cat <<'USAGE'
Usage: scripts/chain_spdif_adat_compare.sh [output_dir]

Creates deterministic wav1, runs:
  wav1 -> SPDIF raw -> wav2 -> ADAT -> wav3
Then compares WAV data and writes summary.json.

If output_dir is omitted, a retained temp dir is created under /tmp.
USAGE
  exit 0
fi

if [[ -n "${1:-}" ]]; then
  OUT_DIR="$1"
  mkdir -p "$OUT_DIR"
else
  OUT_DIR="$(mktemp -d "${TMPDIR:-/tmp}/bitstreams-chain-XXXXXX")"
fi

LOG_FILE="$OUT_DIR/chain.log"
: > "$LOG_FILE"

log() {
  echo "[$(date -u +%Y-%m-%dT%H:%M:%SZ)] $*" | tee -a "$LOG_FILE"
}

run_cmd() {
  {
    echo
    echo "+ $*"
    "$@"
  } >> "$LOG_FILE" 2>&1
}

WAV1="$OUT_DIR/wav1.wav"
WAV2="$OUT_DIR/wav2.wav"
WAV3="$OUT_DIR/wav3.wav"
SPDIF_RAW_BIN="$OUT_DIR/spdif_raw.bin"
SPDIF_RAW_META="$OUT_DIR/spdif_raw.json"
ADAT_BIN="$OUT_DIR/adat.bin"
ADAT_META="$OUT_DIR/adat.json"
SUMMARY_JSON="$OUT_DIR/summary.json"

log "Generating deterministic wav1"
OUT_WAV="$WAV1" python3 - << 'PY' >> "$LOG_FILE" 2>&1
import math
import os
import wave

out = os.environ["OUT_WAV"]
rate = 48000
frames = 1024
channels = 2

with wave.open(out, "wb") as w:
    w.setnchannels(channels)
    w.setsampwidth(3)
    w.setframerate(rate)
    payload = bytearray()
    for n in range(frames):
        l = int(0.7 * ((1 << 23) - 1) * math.sin(2 * math.pi * 1000 * n / rate))
        r = int(0.5 * ((1 << 23) - 1) * math.sin(2 * math.pi * 3000 * n / rate + 0.4))
        payload.extend(int(l).to_bytes(3, "little", signed=True))
        payload.extend(int(r).to_bytes(3, "little", signed=True))
    w.writeframes(payload)
PY

log "Running wav1 -> SPDIF raw -> wav2"
run_cmd cargo run --quiet --bin bitstreams -- gen spdif-raw \
  --input-wav "$WAV1" \
  --out-bin "$SPDIF_RAW_BIN" --out-meta "$SPDIF_RAW_META"
run_cmd cargo run --quiet --bin bitstreams -- parse spdif-raw \
  --in-bin "$SPDIF_RAW_BIN" --in-meta "$SPDIF_RAW_META" \
  --out-wav "$WAV2"

log "Running wav2 -> ADAT -> wav3"
run_cmd cargo run --quiet --bin bitstreams -- gen adat \
  --input-wav "$WAV2" --smux none \
  --out-bin "$ADAT_BIN" --out-meta "$ADAT_META"
run_cmd cargo run --quiet --bin bitstreams -- parse adat \
  --in-bin "$ADAT_BIN" --in-meta "$ADAT_META" \
  --out-wav "$WAV3"

log "Comparing WAV payloads"
OUT_DIR="$OUT_DIR" python3 - << 'PY' >> "$LOG_FILE" 2>&1
import json
import os
import wave
from pathlib import Path

root = Path(os.environ["OUT_DIR"])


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
p2, d2 = read_wav(root / "wav2.wav")
p3, d3 = read_wav(root / "wav3.wav")

same12 = (p1 == p2 and d1 == d2)
same23_exact = (p2 == p3 and d2 == d3)

# Compare wav3 channels 1-2 against wav2 because ADAT decode is 8ch in current model.
frame_bytes3 = p3["channels"] * p3["sampwidth"]
ch12 = bytearray()
extra_zero = True
for i in range(p3["frames"]):
    frame = d3[i * frame_bytes3:(i + 1) * frame_bytes3]
    ch12.extend(frame[:6])
    if any(b != 0 for b in frame[6:]):
        extra_zero = False

same23_ch12 = (
    p2["frames"] == p3["frames"] and
    p2["framerate"] == p3["framerate"] and
    p2["sampwidth"] == p3["sampwidth"] and
    bytes(ch12) == d2
)

report = {
    "wav1_params": p1,
    "wav2_params": p2,
    "wav3_params": p3,
    "wav1_equals_wav2_exact": same12,
    "wav2_equals_wav3_exact": same23_exact,
    "wav2_equals_wav3_channels12": same23_ch12,
    "wav3_channels3to8_all_zero": extra_zero,
}

with open(root / "summary.json", "w", encoding="utf-8") as f:
    json.dump(report, f, indent=2)

print(json.dumps(report, indent=2))

if not same12:
    raise SystemExit("wav1 != wav2 (exact)")
if not same23_ch12:
    raise SystemExit("wav2 != wav3 channels 1-2")
if not extra_zero:
    raise SystemExit("wav3 channels 3-8 are not all zero")
PY

log "Chain test completed"
log "Artifacts kept at: $OUT_DIR"
printf '%s\n' "$OUT_DIR"
