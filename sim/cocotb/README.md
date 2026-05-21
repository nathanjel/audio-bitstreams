# Cocotb + Verilator SPDIF RX Stages

This directory verifies staged SPDIF receive RTL in open-source tooling:

- `stage1`: 100 MHz edge CDR (`spdif_edge_cdr_100m`)
- `stage2`: edge CDR + half-cell BMC decode
- `stage3`: edge CDR + BMC decode + SPDIF parse
- `adat_tx`: ADAT wire-slot transmitter, frame encoder, and NRZI serializer
- `adat_smux_adapter`: stereo-pair FIFO source adapter to ADAT wire slots
- `adat_smux_tx`: S/MUX source adapter integrated with ADAT TX

The CDR auto-detects these input sample rates: 44.1, 48, 88.2, 96, 176.4,
and 192 kHz. `sample_rate_code` reports `0=unknown`, then `1..6` in that
order.

## Prerequisites

- `verilator`
- `python3`
- Python packages: `cocotb` (and `pytest` if you prefer pytest wrappers)
- Rust/Cargo (used to generate golden vectors via existing `bitstreams` CLI)

## Run

From repo root:

```bash
make -C sim/cocotb STAGE=stage1 SIM=verilator
make -C sim/cocotb STAGE=stage2 SIM=verilator
make -C sim/cocotb STAGE=stage3 SIM=verilator
make -C sim/cocotb STAGE=adat_tx SIM=verilator
make -C sim/cocotb STAGE=adat_smux_adapter SIM=verilator
make -C sim/cocotb STAGE=adat_smux_tx SIM=verilator
```

To test a specific input SPDIF sample rate, set `SAMPLE_RATE_HZ` for the Python
vector builder. The RTL auto-detects the rate; there is no Verilator rate
parameter.

```bash
SAMPLE_RATE_HZ=192000 make -C sim/cocotb STAGE=stage3 SIM_BUILD=sim_build_stage3_192000
```

Golden vectors are generated at a 100 MHz line sample rate and cached under
`out/sim_vectors/`.

## Waveforms

Use the `wave` target to generate a Verilator VCD for a stage/rate. For example,
stage 1 at 44.1 kHz:

```bash
make -C sim/cocotb wave STAGE=stage1 SAMPLE_RATE_HZ=44100 WAVE_TEST=stage1_locks_and_recovers
```

This writes `sim/cocotb/dump.vcd`, which can be opened in GTKWave:

```bash
gtkwave sim/cocotb/dump.vcd
```

Omit `WAVE_TEST` to trace all tests in that stage.
