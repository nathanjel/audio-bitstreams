import cocotb
from cocotb.clock import Clock
from cocotb.triggers import RisingEdge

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


def _jitter_line_edges(line: list[int]) -> list[int]:
    shifts = [0, 1, 1, 0, 0, -1, -1, 0]
    edges = [i for i in range(1, len(line)) if line[i] != line[i - 1]]
    moved_edges = []
    last_edge = 0
    for idx, edge in enumerate(edges):
        shifted = edge + shifts[idx % len(shifts)]
        shifted = max(last_edge + 2, min(shifted, len(line) - 1))
        moved_edges.append(shifted)
        last_edge = shifted

    out = []
    level = line[0]
    edge_idx = 0
    for i in range(len(line)):
        while edge_idx < len(moved_edges) and moved_edges[edge_idx] == i:
            level ^= 1
            edge_idx += 1
        out.append(level)
    return out


async def _drive_until_lock(dut, line: list[int], expected_code: int) -> int | None:
    lock_cycle = None
    for cycle, bit in enumerate(line, start=1):
        dut.line_in.value = bit
        await RisingEdge(dut.clk)
        if int(dut.locked.value):
            lock_cycle = cycle
            assert int(dut.sample_rate_code.value) == expected_code, (
                f"wrong detected rate code: {int(dut.sample_rate_code.value)} != {expected_code}"
            )
            break
    return lock_cycle


async def _check_lock_recovery(dut, line: list[int], expected_code: int):
    lock_cycle = None
    clean_invalid_intervals = 0
    halfcells_after_lock = 0

    for cycle, bit in enumerate(line, start=1):
        dut.line_in.value = bit
        await RisingEdge(dut.clk)
        if int(dut.locked.value) and lock_cycle is None:
            lock_cycle = cycle
        if int(dut.locked.value):
            assert int(dut.sample_rate_code.value) == expected_code, (
                f"wrong detected rate code: {int(dut.sample_rate_code.value)} != {expected_code}"
            )
            clean_invalid_intervals += int(dut.invalid_interval.value)
        if int(dut.halfcell_valid.value):
            halfcells_after_lock += 1

    assert lock_cycle is not None, "stage1 never acquired lock"
    assert lock_cycle < 3000, f"lock acquisition too slow: {lock_cycle} cycles"
    assert halfcells_after_lock > 256, "too few recovered half-cells after lock"
    assert clean_invalid_intervals == 0, (
        f"unexpected invalid intervals on clean vector: {clean_invalid_intervals}"
    )


@cocotb.test()
async def stage1_locks_and_recovers(dut):
    vectors = load_or_build_vectors()
    line = vectors["bmc_bits"]
    expected_code = RATE_CODES[int(vectors["manifest"]["sample_rate_hz"])]

    cocotb.start_soon(Clock(dut.clk, 10, unit="ns").start())
    await _reset(dut)

    lock_drop_seen = False
    lock_recovered = False

    await _check_lock_recovery(dut, line, expected_code)

    # dropout window to force unlock
    for _ in range(1200):
        dut.line_in.value = int(dut.line_in.value)
        await RisingEdge(dut.clk)
        if int(dut.locked.value) == 0:
            lock_drop_seen = True
            assert int(dut.sample_rate_code.value) == 0, "rate code did not clear on unlock"

    # active signal again, must relock
    for bit in line:
        dut.line_in.value = bit
        await RisingEdge(dut.clk)
        if lock_drop_seen and int(dut.locked.value):
            assert int(dut.sample_rate_code.value) == expected_code
            lock_recovered = True
            break

    assert lock_drop_seen, "dropout did not cause unlock"
    assert lock_recovered, "stage1 did not recover lock after dropout"


@cocotb.test()
async def stage1_locks_with_bounded_jitter(dut):
    vectors = load_or_build_vectors()
    line = _jitter_line_edges(vectors["bmc_bits"])
    expected_code = RATE_CODES[int(vectors["manifest"]["sample_rate_hz"])]

    cocotb.start_soon(Clock(dut.clk, 10, unit="ns").start())
    await _reset(dut)

    lock_cycle = await _drive_until_lock(dut, line, expected_code)
    assert lock_cycle is not None, "stage1 never acquired lock on jittered vector"
    assert lock_cycle < 3000, f"jittered lock acquisition too slow: {lock_cycle} cycles"


@cocotb.test()
async def stage1_redetects_after_rate_change_dropout(dut):
    first_rate = 48000
    second_rate = 192000
    first = load_or_build_vectors(first_rate)["bmc_bits"]
    second = load_or_build_vectors(second_rate)["bmc_bits"]

    cocotb.start_soon(Clock(dut.clk, 10, unit="ns").start())
    await _reset(dut)

    assert await _drive_until_lock(dut, first, RATE_CODES[first_rate]) is not None

    unlocked = False
    for _ in range(1200):
        dut.line_in.value = int(dut.line_in.value)
        await RisingEdge(dut.clk)
        if int(dut.locked.value) == 0:
            unlocked = True
            assert int(dut.sample_rate_code.value) == 0
            break
    assert unlocked, "dropout did not unlock before rate change"

    assert await _drive_until_lock(dut, second, RATE_CODES[second_rate]) is not None
