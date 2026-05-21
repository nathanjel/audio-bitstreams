# bitstreams

Local CLI toolkit for generating, parsing, and validating ADAT and SPDIF bitstreams for FPGA/HDL verification.

## Scope (v1)

- ADAT strict-v3 wire model (NRZI line-level storage, 256-symbol frames).
- ADAT on-wire channel slots are fixed 24-bit (8 slots/frame) with fixed 4 user bits.
- SPDIF raw subframes (PCM-focused IEC60958 fields: preamble/sample/VUCP/parity).
- SPDIF BMC line-sampled representation at configurable line sampling rate (default `8x` raw bit-rate).
- Input from WAV (`16/24-bit PCM`) or pattern DSL.
- Validation against pattern DSL or WAV references.

## Build

```bash
cargo build --release
```

## Quality Checks

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

CI runs the same checks and installs `rustfmt`/`clippy` components automatically.

## Pattern DSL

- `zeros`
- `ones`
- `byte:0xaa`
- `repeat:0x55,1024`
- `seq:00,ff,aa`

## Example Flows

Generate ADAT from pattern:

```bash
bitstreams gen adat \
  --pattern seq:00,ff,aa \
  --frames 1024 --channels 8 --sample-rate 48000 --sample-bits 24 \
  --smux none \
  --out-bin out/adat.bin --out-meta out/adat.json
```

Generate SPDIF raw and BMC line-sampled:

```bash
bitstreams gen spdif-raw \
  --input-wav fixtures/stereo.wav \
  --out-bin out/spdif_raw.bin --out-meta out/spdif_raw.json

bitstreams gen spdif-bmc \
  --input-raw-bin out/spdif_raw.bin \
  --input-raw-meta out/spdif_raw.json \
  --line-fs 24576000 \
  --out-bin out/spdif_bmc.bin --out-meta out/spdif_bmc.json
```

Parse back to WAV:

```bash
bitstreams parse adat \
  --in-bin out/adat.bin --in-meta out/adat.json \
  --out-wav out/adat_decoded.wav

# Optional: choose decoded ADAT output width (16 or 24)
bitstreams parse adat \
  --in-bin out/adat.bin --in-meta out/adat.json \
  --out-sample-bits 16 \
  --out-wav out/adat_decoded_16bit.wav

# Optional: export only selected decoded channels (1-based list/ranges, or `all`)
bitstreams parse adat \
  --in-bin out/adat.bin --in-meta out/adat.json \
  --out-channels 1-2 \
  --out-wav out/adat_decoded_stereo.wav

bitstreams parse spdif-bmc \
  --in-bin out/spdif_bmc.bin --in-meta out/spdif_bmc.json \
  --out-wav out/spdif_decoded.wav \
  --out-raw-bin out/spdif_raw_recovered.bin \
  --out-raw-meta out/spdif_raw_recovered.json

# Export/import Vivado-friendly VCD waveforms (bit-exact roundtrip)
bitstreams wave export \
  --in-bin out/spdif_bmc.bin --in-meta out/spdif_bmc.json \
  --out-vcd out/spdif_bmc.vcd

bitstreams wave import \
  --in-vcd out/spdif_bmc.vcd \
  --out-bin out/spdif_bmc_roundtrip.bin \
  --out-meta out/spdif_bmc_roundtrip.json

# Launch local waveform viewer (auto-picks a free port)
bitstreams view \
  --in-bin out/spdif_bmc.bin --in-meta out/spdif_bmc.json

# Deterministic bind + disable browser auto-open
bitstreams view \
  --in-bin out/spdif_bmc.bin --in-meta out/spdif_bmc.json \
  --host 127.0.0.1 --port 8080 --no-open
```

Validate against source WAV or pattern:

```bash
bitstreams validate \
  --protocol spdif-bmc \
  --in-bin out/spdif_bmc.bin --in-meta out/spdif_bmc.json \
  --against-wav fixtures/stereo.wav \
  --report-json out/validate_spdif_bmc.json

bitstreams validate \
  --protocol adat \
  --in-bin out/adat.bin --in-meta out/adat.json \
  --against-pattern seq:00,ff,aa \
  --report-json out/validate_adat.json
```

## Full Smoke Script

Run full ADAT+SPDIF smoke tests with artifact retention:

```bash
scripts/smoke.sh
```

- Creates a unique temp folder under `/tmp/bitstreams-smoke-*`.
- Keeps all generated bitstreams, metadata, WAV files, logs, and `summary.json`.
- Runs ADAT/SPDIF flows in parallel.
- Performs WAV data comparisons:
  - ADAT decoded WAV payload vs expected pattern payload (base + S/MUX).
  - SPDIF raw-decoded WAV payload vs SPDIF BMC-decoded WAV payload.
  - SPDIF recovered raw binary vs original raw binary.

You can also choose the output directory explicitly:

```bash
scripts/smoke.sh /tmp/my-bitstreams-smoke
```

## High-Rate S/MUX2 E2E Script

Run a high-rate 2-channel end-to-end SPDIF/ADAT S/MUX chain:

```bash
scripts/chain_highrate_smux2.sh
```

Defaults:
- sample rate: `96000`
- SPDIF line sample rate for BMC: `25000000`
- S/MUX mode: `2x`

Optional arguments:

```bash
scripts/chain_highrate_smux2.sh /tmp/my-highrate-run 96000 25000000 4x
```

This script verifies:
- `wav1 == wav2_from_spdif_raw` (exact)
- `wav2_from_spdif_raw == wav2_from_spdif_bmc` (exact)
- `wav2_from_spdif_bmc == wav3_from_adat_smux_stereo` (exact)
- `wav1 == wav3_from_adat_smux_stereo` (exact)
- recovered SPDIF raw bitstream equals original

## ADAT S/MUX Modes

- `1x` (or `none`): up to 8 channels
- `2x`: up to 4 channels
- `4x`: up to 2 channels

ADAT metadata is strict format `adat_format=strict-v3` (NRZI wire-level, 256-symbol frames); older ADAT metadata is intentionally rejected.

## ADAT Wire Format (strict-v3)

- Stored ADAT `.bin` bits represent the physical lightpipe line state per bit cell (NRZI level domain), not legacy logical payload bits.
- One ADAT frame is exactly `256` symbols:
  - sync `00000000001` (11 symbols),
  - coded payload `245` symbols (`196` payload bits encoded as `4b + forced-1` groups).
- Payload layout before `4b+1` coding:
  - `8 x 24` audio bits (192),
  - `4` user bits: `[timecode=0, midi=0, smux_indicator, reserved=0]`.
- `parse adat` accepts strict-v3 NRZI wire bits only, and `gen adat` always emits strict-v3.
