import cocotb
from cocotb.clock import Clock
from cocotb.triggers import RisingEdge


SMUX_1X = 0
SMUX_2X = 1
SMUX_4X = 2


def _signed24(value: int) -> int:
    value &= 0xFFFFFF
    if value & 0x800000:
        value -= 0x1000000
    return value


def _pair_word(left: int, right: int) -> int:
    return (right & 0xFFFFFF) << 24 | (left & 0xFFFFFF)


def _unpack_slots(value: int) -> list[int]:
    slots = []
    for slot in range(8):
        raw = (value >> (slot * 24)) & 0xFFFFFF
        slots.append(_signed24(raw))
    return slots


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
    dut.wire_ready.value = 1
    for _ in range(4):
        await RisingEdge(dut.clk)
    dut.rst_n.value = 1
    for _ in range(2):
        await RisingEdge(dut.clk)


async def _run_adapter(
    dut,
    smux_mode: int,
    active_mask: int,
    queues: list[list[tuple[int, int]]],
    frame_count: int,
) -> list[list[int]]:
    cocotb.start_soon(Clock(dut.clk, 10, unit="ns").start())
    await _reset(dut)

    dut.smux_mode.value = smux_mode
    dut.active_pair_mask.value = active_mask
    dut.fifo_empty.value = _fifo_empty(queues)
    _drive_fifo_heads(dut, queues)
    dut.enable.value = 1

    frames: list[list[int]] = []
    while len(frames) < frame_count:
        await RisingEdge(dut.clk)

        if int(dut.wire_valid.value):
            frames.append(_unpack_slots(int(dut.wire_samples_flat.value)))

        rd_en = int(dut.fifo_rd_en.value)
        for pair in range(4):
            if rd_en & (1 << pair):
                assert queues[pair], f"adapter read empty test queue {pair}"
                queues[pair].pop(0)

        dut.fifo_empty.value = _fifo_empty(queues)
        _drive_fifo_heads(dut, queues)

    return frames


@cocotb.test()
async def smux_adapter_maps_1x_four_stereo_pairs(dut):
    queues = [
        [(10, 11), (20, 21)],
        [(30, 31), (40, 41)],
        [(50, 51), (60, 61)],
        [(70, 71), (80, 81)],
    ]
    frames = await _run_adapter(dut, SMUX_1X, 0xF, queues, 2)

    assert frames == [
        [10, 11, 30, 31, 50, 51, 70, 71],
        [20, 21, 40, 41, 60, 61, 80, 81],
    ]
    assert int(dut.underrun.value) == 0


@cocotb.test()
async def smux_adapter_zero_fills_inactive_pairs(dut):
    queues = [
        [(10, 11)],
        [(30, 31)],
        [(50, 51)],
        [(70, 71)],
    ]
    frames = await _run_adapter(dut, SMUX_1X, 0x5, queues, 1)

    assert frames == [[10, 11, 0, 0, 50, 51, 0, 0]]
    assert int(dut.underrun.value) == 0


@cocotb.test()
async def smux_adapter_maps_2x_two_phases(dut):
    queues = [
        [(100, 200), (101, 201), (102, 202), (103, 203)],
        [(300, 400), (301, 401), (302, 402), (303, 403)],
        [(900, 901)],
        [(902, 903)],
    ]
    frames = await _run_adapter(dut, SMUX_2X, 0xF, queues, 2)

    assert frames == [
        [100, 101, 200, 201, 300, 301, 400, 401],
        [102, 103, 202, 203, 302, 303, 402, 403],
    ]
    assert int(dut.underrun.value) == 0


@cocotb.test()
async def smux_adapter_maps_4x_four_phases(dut):
    queues = [
        [(10, 20), (11, 21), (12, 22), (13, 23), (14, 24), (15, 25), (16, 26), (17, 27)],
        [(900, 901)],
        [(902, 903)],
        [(904, 905)],
    ]
    frames = await _run_adapter(dut, SMUX_4X, 0xF, queues, 2)

    assert frames == [
        [10, 11, 12, 13, 20, 21, 22, 23],
        [14, 15, 16, 17, 24, 25, 26, 27],
    ]
    assert int(dut.underrun.value) == 0


@cocotb.test()
async def smux_adapter_zero_fills_empty_active_fifo_and_flags_underrun(dut):
    queues = [
        [(10, 11)],
        [],
        [(50, 51)],
        [(70, 71)],
    ]
    frames = await _run_adapter(dut, SMUX_1X, 0xF, queues, 1)

    assert frames == [[10, 11, 0, 0, 50, 51, 70, 71]]
    assert int(dut.underrun.value) == 1
