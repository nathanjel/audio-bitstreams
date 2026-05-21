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

## HDL Integration Notes

The HDL blocks under `hdl/` are intentionally split by clock and data contract. The
ADAT transmitter side is driven by an accurate external ADAT bit clock; SPDIF RX
uses a faster local sampling clock and recovers timing from line transitions.

### ADAT TX

`adat_tx` is a small wire-slot transmitter. It does not perform S/MUX mapping or
PCM source scheduling.

- Clock: `adat_bit_clk` is the only TX clock and must be externally accurate.
  - 48 kHz family ADAT: `12.288 MHz`
  - 44.1 kHz family ADAT: `11.2896 MHz`
- Input contract:
  - `wire_samples_flat[8*24-1:0]` is one complete ADAT wire frame payload.
  - Slot packing is little-endian by slot: slot `n` is
    `wire_samples_flat[n*24 +: 24]`.
  - Each slot is signed 24-bit PCM, transmitted MSB-first by the encoder.
  - `wire_valid && wire_ready` transfers one complete 8-slot frame.
- Output contract:
  - `adat_out` is the NRZI ADAT line level, updated on `adat_bit_clk`.
  - `frame_pulse` pulses once per emitted 256-symbol ADAT frame.
- Underrun behavior:
  - The transmitter waits for the first input frame before starting.
  - After start, if a new frame is unavailable at the next frame boundary, it emits
    a valid all-silence ADAT frame and sets sticky `underrun`.
- `smux_active` only sets the ADAT user bit. It does not rearrange samples.
- `rate_family` is informational in the current HDL; actual timing comes from
  `adat_bit_clk`.

### ADAT S/MUX Source Adapter

`adat_smux_source_adapter` sits before `adat_tx`. It consumes up to four
stereo-pair FIFO read ports and produces one packed `8*24` ADAT wire frame.

- Clock: `clk` should be the same `adat_bit_clk` used by `adat_tx`.
- FIFO read-side contract:
  - The FIFO read ports are first-word-fall-through style in the adapter clock
    domain.
  - When `fifo_empty[i] == 0`, `fifo{i}_data` already presents the current head
    word.
  - `fifo_rd_en[i]` pulses for one `clk` cycle to consume that head word.
  - Each FIFO word is `{right[23:0], left[23:0]}`.
- Inputs:
  - `fifo0_data`, `fifo1_data`, `fifo2_data`, `fifo3_data`: four independent
    48-bit stereo-pair FIFO heads.
  - `fifo_empty[3:0]`: per-FIFO empty status.
  - `active_pair_mask[3:0]`: enables stereo pairs 0..3.
  - `smux_mode`: `0=1x`, `1=2x`, `2=4x`.
- Mapping:
  - `1x`: FIFO0 -> slots 0/1, FIFO1 -> 2/3, FIFO2 -> 4/5, FIFO3 -> 6/7.
  - `2x`: FIFO0 and FIFO1 are read over two phases; FIFO2/3 are ignored.
    FIFO0 left phases -> slots 0/1, FIFO0 right phases -> 2/3, FIFO1 left
    phases -> 4/5, FIFO1 right phases -> 6/7.
  - `4x`: FIFO0 is read over four phases; left phases -> slots 0..3, right
    phases -> slots 4..7. FIFO1/2/3 are ignored.
- Inactive pairs and empty active FIFOs are zero-filled in the generated ADAT
  wire frame.
- Empty active FIFO reads set sticky adapter `underrun`; the adapter still emits
  a frame on time.
- Runtime mode changes should be done with `enable=0`, upstream FIFO state reset
  or flushed as needed, then re-enable.

### SPDIF RX

The SPDIF receive HDL is a staged pipeline:

- `spdif_edge_cdr_100m`: samples the incoming BMC line and emits recovered
  half-cell levels.
- `stage2_bmc_decoder`: decodes half-cells into 32-bit raw SPDIF subframes.
- `stage3_spdif_parser`: extracts PCM samples, channel indication, frame start,
  flags, and parity status.
- `spdif_rx_pipeline`: wires all three stages together.

Clock/input requirements:

- Clock: `clk` is a local oversampling/system clock. The default and tested
  configuration is `CLK_HZ=100_000_000`.
- Input: `line_in` is the SPDIF BMC line level sampled by `clk`.
  - `line_in` is synchronized internally in the CDR stage.
  - The line source must be stable enough for edge intervals to fall within the
    configured tolerance.
- Supported auto-detected sample-rate families are:
  - `1=44.1k`, `2=48k`, `3=88.2k`, `4=96k`, `5=176.4k`, `6=192k`
  - `0` means unknown/unlocked.
- `locked` qualifies the recovered stream. When unlocked, downstream subframe
  collection is reset.
- `sample_valid` pulses when `stage3_spdif_parser` has a decoded sample.
- `SAMPLE_BITS` selects whether output samples are sign-extended from the 16-bit
  or 24-bit PCM field.
- `parity_error` is reported per parsed subframe.

### Cocotb HDL Targets

From repo root:

```bash
UV_CACHE_DIR=/tmp/uv-cache CCACHE_DISABLE=1 uv run make -C sim/cocotb STAGE=adat_tx
UV_CACHE_DIR=/tmp/uv-cache CCACHE_DISABLE=1 uv run make -C sim/cocotb STAGE=adat_smux_adapter
UV_CACHE_DIR=/tmp/uv-cache CCACHE_DISABLE=1 uv run make -C sim/cocotb STAGE=adat_smux_tx
UV_CACHE_DIR=/tmp/uv-cache CCACHE_DISABLE=1 uv run make -C sim/cocotb STAGE=stage1
UV_CACHE_DIR=/tmp/uv-cache CCACHE_DISABLE=1 uv run make -C sim/cocotb STAGE=stage2
UV_CACHE_DIR=/tmp/uv-cache CCACHE_DISABLE=1 uv run make -C sim/cocotb STAGE=stage3
```
