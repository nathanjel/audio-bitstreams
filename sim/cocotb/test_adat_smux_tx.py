import json
import subprocess
from pathlib import Path

import cocotb
from cocotb.clock import Clock
from cocotb.triggers import RisingEdge

from common.bitstream_utils import load_packed_bits


SMUX_1X = 0
SMUX_2X = 1
SMUX_4X = 2


def _repo_root() -> Path:
    return Path(__file__).resolve().parents[2]


def _pair_word(left: int, right: int) -> int:
    return (right & 0xFFFFFF) << 24 | (left & 0xFFFFFF)


def _fifo_word_for_queue(queue: list[tuple[int, int]]) -> int:
    if not queue:
        return 0
    return _pair_word(*queue[0])


def _drive_fifo_heads(dut, queues: list[list[tuple[int, int]]]):
    dut.fifo0_data.value = _fifo_word_for_queue(queues[0])
    dut.fifo1_data.value = _fifo_word_for_queue(queues[1])
    dut.fifo2_data.value = _fifo_word_for_queue(queues[2])
    dut.fifo3_data.value = _fifo_word_for_queue(queues[3])


def _fifo_empty(queues: list[list[tuple[int, int]]]) -> int:
    value = 0
    for pair, queue in enumerate(queues):
        if not queue:
            value |= 1 << pair
    return value


def _pattern_for_rust(frames: list[list[int]]) -> str:
    bytes_out: list[int] = []
    for frame in frames:
        for sample in frame:
            raw = sample & 0xFFFFFF
            bytes_out.extend([raw & 0xFF, (raw >> 8) & 0xFF, (raw >> 16) & 0xFF])
    return "seq:" + ",".join(f"{b:02x}" for b in bytes_out)


def _rust_adat_bits(name: str, frames: list[list[int]], smux: str) -> list[int]:
    root = _repo_root()
    out_dir = root / "out" / "sim_vectors" / "adat_smux_tx"
    out_dir.mkdir(parents=True, exist_ok=True)
    out_bin = out_dir / f"{name}.bin"
    out_meta = out_dir / f"{name}.json"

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
        "48000",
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


def _source_frames(smux: str, wire_frames: int) -> list[list[int]]:
    channels = {"1x": 8, "2x": 4, "4x": 2}[smux]
    factor = {"1x": 1, "2x": 2, "4x": 4}[smux]
    frames = []
    for frame_idx in range(wire_frames * factor):
        row = []
        for ch in range(channels):
            row.append(0x1000 + frame_idx * 0x31 + ch * 0x101)
        frames.append(row)
    return frames


def _queues_from_source(source: list[list[int]], smux: str) -> list[list[tuple[int, int]]]:
    queues: list[list[tuple[int, int]]] = [[], [], [], []]
    if smux == "1x":
        for frame in source:
            queues[0].append((frame[0], frame[1]))
            queues[1].append((frame[2], frame[3]))
            queues[2].append((frame[4], frame[5]))
            queues[3].append((frame[6], frame[7]))
    elif smux == "2x":
        for frame in source:
            queues[0].append((frame[0], frame[1]))
            queues[1].append((frame[2], frame[3]))
    else:
        for frame in source:
            queues[0].append((frame[0], frame[1]))
    return queues


async def _reset(dut):
    dut.rst_n.value = 0
    dut.enable.value = 0
    dut.smux_mode.value = 0
    dut.active_pair_mask.value = 0
    dut.fifo_empty.value = 0xF
    dut.fifo0_data.value = 0
    dut.fifo1_data.value = 0
    dut.fifo2_data.value = 0
    dut.fifo3_data.value = 0
    dut.rate_family.value = 1
    for _ in range(8):
        await RisingEdge(dut.clk)
    dut.rst_n.value = 1
    for _ in range(4):
        await RisingEdge(dut.clk)


async def _drive_fifo_model(dut, queues: list[list[tuple[int, int]]]):
    dut.fifo_empty.value = _fifo_empty(queues)
    _drive_fifo_heads(dut, queues)
    while True:
        await RisingEdge(dut.clk)
        rd_en = int(dut.fifo_rd_en.value)
        for pair in range(4):
            if rd_en & (1 << pair):
                assert queues[pair], f"adapter read empty test queue {pair}"
                queues[pair].pop(0)
        dut.fifo_empty.value = _fifo_empty(queues)
        _drive_fifo_heads(dut, queues)


async def _capture_wire_bits(dut, wire_frames: int) -> list[int]:
    captured: list[int] = []
    pulses = 0
    while pulses < wire_frames:
        await RisingEdge(dut.clk)
        captured.append(int(dut.adat_out.value))
        if int(dut.frame_pulse.value):
            pulses += 1
    return captured


async def _run_integration(dut, smux: str, mode: int, active_mask: int):
    cocotb.start_soon(Clock(dut.clk, 80, unit="ns").start())
    await _reset(dut)

    wire_frames = 4
    source = _source_frames(smux, wire_frames + 8)
    queues = _queues_from_source(source, smux)
    golden = _rust_adat_bits(f"{smux}_{wire_frames}", source[: wire_frames * {"1x": 1, "2x": 2, "4x": 4}[smux]], smux)

    dut.smux_mode.value = mode
    dut.active_pair_mask.value = active_mask
    dut.rate_family.value = 1
    dut.fifo_empty.value = _fifo_empty(queues)
    _drive_fifo_heads(dut, queues)
    cocotb.start_soon(_drive_fifo_model(dut, queues))
    dut.enable.value = 1

    captured = await _capture_wire_bits(dut, wire_frames)

    assert int(dut.adapter_underrun.value) == 0
    assert int(dut.tx_underrun.value) == 0
    assert captured[-len(golden) :] == golden


@cocotb.test()
async def smux_adapter_to_tx_matches_rust_1x(dut):
    await _run_integration(dut, "1x", SMUX_1X, 0xF)


@cocotb.test()
async def smux_adapter_to_tx_matches_rust_2x(dut):
    await _run_integration(dut, "2x", SMUX_2X, 0x3)


@cocotb.test()
async def smux_adapter_to_tx_matches_rust_4x(dut):
    await _run_integration(dut, "4x", SMUX_4X, 0x1)
