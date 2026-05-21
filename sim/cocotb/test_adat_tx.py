import json
import subprocess
from pathlib import Path

import cocotb
from cocotb.clock import Clock
from cocotb.triggers import RisingEdge

from common.bitstream_utils import load_packed_bits


def _repo_root() -> Path:
    return Path(__file__).resolve().parents[2]


def _signed24(value: int) -> int:
    value &= 0xFFFFFF
    if value & 0x800000:
        value -= 0x1000000
    return value


def _wire_slot_frames(frame_count: int) -> list[list[int]]:
    frames: list[list[int]] = []
    for frame_idx in range(frame_count):
        row = []
        for slot in range(8):
            raw = 0x10203 + frame_idx * 0x1011 + slot * 0x20305
            if (frame_idx + slot) % 5 == 0:
                raw = -raw
            row.append(_signed24(raw))
        frames.append(row)
    return frames


def _pack_wire_slots(slots: list[int]) -> int:
    value = 0
    for slot, sample in enumerate(slots):
        value |= (sample & 0xFFFFFF) << (slot * 24)
    return value


def _pattern_for_rust(frames: list[list[int]]) -> str:
    bytes_out: list[int] = []
    for frame in frames:
        for sample in frame:
            raw = sample & 0xFFFFFF
            bytes_out.extend([raw & 0xFF, (raw >> 8) & 0xFF, (raw >> 16) & 0xFF])
    return "seq:" + ",".join(f"{b:02x}" for b in bytes_out)


def _wire_slots_as_smux2_source_frames(frames: list[list[int]]) -> list[list[int]]:
    source: list[list[int]] = []
    for slots in frames:
        source.append([slots[0], slots[2], slots[4], slots[6]])
        source.append([slots[1], slots[3], slots[5], slots[7]])
    return source


def _rust_adat_bits(
    tmp_name: str,
    frames: list[list[int]],
    sample_rate_hz: int = 48000,
    smux: str = "1x",
) -> list[int]:
    root = _repo_root()
    out_dir = root / "out" / "sim_vectors" / "adat_tx"
    out_dir.mkdir(parents=True, exist_ok=True)
    out_bin = out_dir / f"{tmp_name}.bin"
    out_meta = out_dir / f"{tmp_name}.json"

    cmd = [
        "cargo",
        "run",
        "--quiet",
        "--bin",
        "bitstreams",
        "--",
        "gen",
        "adat",
        "--pattern",
        _pattern_for_rust(frames),
        "--frames",
        str(len(frames)),
        "--channels",
        str(len(frames[0])),
        "--sample-rate",
        str(sample_rate_hz),
        "--sample-bits",
        "24",
        "--smux",
        smux,
        "--out-bin",
        str(out_bin),
        "--out-meta",
        str(out_meta),
    ]
    subprocess.run(cmd, cwd=str(root), check=True)
    meta = json.loads(out_meta.read_text(encoding="utf-8"))
    return load_packed_bits(out_bin, int(meta["options"]["bit_len"]))


def _nrzi_reencode_from_level(line_bits: list[int], initial_level: int) -> list[int]:
    prev = 0
    symbols: list[int] = []
    for bit in line_bits:
        symbols.append(prev ^ bit)
        prev = bit

    level = initial_level
    out: list[int] = []
    for symbol in symbols:
        if symbol:
            level ^= 1
        out.append(level)
    return out


async def _reset(dut):
    dut.rst_n.value = 0
    dut.enable.value = 0
    dut.smux_active.value = 0
    dut.rate_family.value = 1
    dut.wire_valid.value = 0
    dut.wire_samples_flat.value = 0
    for _ in range(8):
        await RisingEdge(dut.adat_bit_clk)
    dut.rst_n.value = 1
    for _ in range(4):
        await RisingEdge(dut.adat_bit_clk)


async def _drive_wire_frames(dut, frames: list[list[int]]):
    for frame in frames:
        dut.wire_samples_flat.value = _pack_wire_slots(frame)
        dut.wire_valid.value = 1
        while True:
            await RisingEdge(dut.adat_bit_clk)
            if int(dut.wire_ready.value):
                break
    dut.wire_valid.value = 0


async def _capture_wire_frames(dut, wire_frames: int) -> list[int]:
    captured: list[int] = []
    pulses = 0
    while pulses < wire_frames:
        await RisingEdge(dut.adat_bit_clk)
        captured.append(int(dut.adat_out.value))
        if int(dut.frame_pulse.value):
            pulses += 1
    return captured


async def _run_frames(dut, frames: list[list[int]], smux_active: int = 0):
    rust_frames = _wire_slots_as_smux2_source_frames(frames) if smux_active else frames
    golden = _rust_adat_bits(
        f"wire_slots_{len(frames)}_{smux_active}",
        rust_frames,
        smux="2x" if smux_active else "1x",
    )

    cocotb.start_soon(Clock(dut.adat_bit_clk, 80, unit="ns").start())
    await _reset(dut)

    dut.smux_active.value = smux_active
    dut.rate_family.value = 1

    drive_frames = frames + [frames[-1]]
    drive_task = cocotb.start_soon(_drive_wire_frames(dut, drive_frames))
    dut.enable.value = 1
    captured = await _capture_wire_frames(dut, len(frames))
    await drive_task

    assert int(dut.underrun.value) == 0
    assert captured[-len(golden) :] == golden


@cocotb.test()
async def adat_tx_encodes_prepacked_wire_slots(dut):
    await _run_frames(dut, _wire_slot_frames(8), smux_active=0)


@cocotb.test()
async def adat_tx_sets_smux_user_bit_without_remapping_slots(dut):
    await _run_frames(dut, _wire_slot_frames(8), smux_active=1)


@cocotb.test()
async def adat_tx_outputs_silence_and_flags_underrun(dut):
    cocotb.start_soon(Clock(dut.adat_bit_clk, 80, unit="ns").start())
    await _reset(dut)

    initial = _wire_slot_frames(2)
    drive_task = cocotb.start_soon(_drive_wire_frames(dut, initial))
    dut.enable.value = 1

    captured = await _capture_wire_frames(dut, 3)
    await drive_task

    assert int(dut.underrun.value) == 1

    silence = _rust_adat_bits(
        "silence_48k_1x",
        [[0 for _ in range(8)]],
        smux="1x",
    )
    expected_silence = _nrzi_reencode_from_level(silence, captured[-257])
    assert captured[-256:] == expected_silence
