import cocotb
from cocotb.clock import Clock
from cocotb.triggers import RisingEdge

from common.bitstream_utils import find_subsequence, parse_spdif_raw_bits, subframes_to_bits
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
    for _ in range(8):
        await RisingEdge(dut.clk)
    dut.rst_n.value = 1
    for _ in range(4):
        await RisingEdge(dut.clk)


@cocotb.test()
async def stage3_parses_samples_bit_exact(dut):
    vectors = load_or_build_vectors()
    line = vectors["bmc_bits"]
    golden_raw = vectors["raw_bits"]
    golden_samples = parse_spdif_raw_bits(golden_raw, 24)
    expected_code = RATE_CODES[int(vectors["manifest"]["sample_rate_hz"])]

    cocotb.start_soon(Clock(dut.clk, 10, unit="ns").start())
    await _reset(dut)

    captured_subframes: list[int] = []
    captured_samples: list[int] = []
    parity_flags: list[int] = []

    # training + checked passes; the extra repetition leaves a complete
    # post-lock block after the next block-start preamble.
    for bit in (line * 3):
        dut.line_in.value = bit
        await RisingEdge(dut.clk)
        if int(dut.locked.value):
            assert int(dut.sample_rate_code.value) == expected_code
        if int(dut.subframe_valid.value):
            captured_subframes.append(int(dut.subframe_bits.value))
        if int(dut.sample_valid.value):
            captured_samples.append(int(dut.sample_out.value.to_signed()))
            parity_flags.append(int(dut.parity_error.value))

    assert captured_subframes, "no parsed subframes captured"
    assert captured_samples, "no parsed samples captured"

    decoded_bits = subframes_to_bits(captured_subframes)
    bit_off = find_subsequence(decoded_bits, golden_raw)
    assert bit_off >= 0, (
        "stage3 subframe stream never contains a full golden raw window "
        f"(decoded_bits={len(decoded_bits)}, golden_bits={len(golden_raw)})"
    )

    sample_off = find_subsequence(captured_samples, golden_samples)
    assert sample_off >= 0, (
        "stage3 sample stream never contains a full golden sample window "
        f"(decoded_samples={len(captured_samples)}, golden_samples={len(golden_samples)})"
    )
    parity_errors = sum(parity_flags[sample_off : sample_off + len(golden_samples)])
    assert parity_errors == 0, f"unexpected parity errors in golden window: {parity_errors}"
