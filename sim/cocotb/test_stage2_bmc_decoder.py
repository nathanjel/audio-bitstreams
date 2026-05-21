import cocotb
from cocotb.clock import Clock
from cocotb.triggers import RisingEdge

from common.bitstream_utils import find_subsequence, subframes_to_bits
from common.vector_builder import load_or_build_vectors

RATE_CODES = {
    44100: 1,
    48000: 2,
    88200: 3,
    96000: 4,
    176400: 5,
    192000: 6,
}


async def _reset(dut):
    dut.rst_n.value = 0
    dut.line_in.value = 0
    dut.direct_mode.value = 0
    dut.direct_halfcell_valid.value = 0
    dut.direct_halfcell_level.value = 0
    for _ in range(8):
        await RisingEdge(dut.clk)
    dut.rst_n.value = 1
    for _ in range(4):
        await RisingEdge(dut.clk)


@cocotb.test()
async def stage2_decodes_raw_bits(dut):
    vectors = load_or_build_vectors()
    line = vectors["bmc_bits"]
    golden_raw = vectors["raw_bits"]
    expected_code = RATE_CODES[int(vectors["manifest"]["sample_rate_hz"])]

    cocotb.start_soon(Clock(dut.clk, 10, unit="ns").start())
    await _reset(dut)

    captured_subframes: list[int] = []
    for bit in (line * 3):
        dut.line_in.value = bit
        await RisingEdge(dut.clk)
        if int(dut.locked.value):
            assert int(dut.sample_rate_code.value) == expected_code
        if int(dut.subframe_valid.value):
            captured_subframes.append(int(dut.subframe_bits.value))

    assert captured_subframes, "no decoded subframes captured"
    decoded_bits = subframes_to_bits(captured_subframes)
    off = find_subsequence(decoded_bits, golden_raw)
    assert off >= 0, (
        "decoded stream never contains a full golden raw window "
        f"(decoded_bits={len(decoded_bits)}, golden_bits={len(golden_raw)})"
    )


@cocotb.test()
async def stage2_decodes_synthetic_halfcells(dut):
    cocotb.start_soon(Clock(dut.clk, 10, unit="ns").start())
    await _reset(dut)

    raw = 0
    raw |= 0b0001
    for i, bit in enumerate([1, 0, 1, 1, 0, 0, 1, 0] * 3 + [1, 0, 1, 0]):
        raw |= bit << (4 + i)

    preamble_b = [1, 1, 1, 0, 1, 0, 0, 0]
    halfcells = list(preamble_b)
    for bit_index in range(4, 32):
        bit = (raw >> bit_index) & 1
        halfcells.extend([0, bit])

    dut.direct_mode.value = 1
    await RisingEdge(dut.clk)

    captured = []
    for level in halfcells:
        dut.direct_halfcell_level.value = level
        dut.direct_halfcell_valid.value = 1
        await RisingEdge(dut.clk)
        dut.direct_halfcell_valid.value = 0
        if int(dut.subframe_valid.value):
            captured.append(int(dut.subframe_bits.value))
        await RisingEdge(dut.clk)
        if int(dut.subframe_valid.value):
            captured.append(int(dut.subframe_bits.value))

    for _ in range(4):
        await RisingEdge(dut.clk)
        if int(dut.subframe_valid.value):
            captured.append(int(dut.subframe_bits.value))

    assert captured == [raw], f"synthetic decode mismatch: {captured!r} != {[raw]!r}"
