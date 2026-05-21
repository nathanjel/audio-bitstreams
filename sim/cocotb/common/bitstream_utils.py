import json
from pathlib import Path


def unpack_bits_msb_first(data: bytes, bit_len: int) -> list[int]:
    bits: list[int] = []
    for i in range(bit_len):
        b = data[i // 8]
        shift = 7 - (i % 8)
        bits.append((b >> shift) & 1)
    return bits


def load_packed_bits(bin_path: Path, bit_len: int) -> list[int]:
    packed = bin_path.read_bytes()
    needed = (bit_len + 7) // 8
    if len(packed) < needed:
        raise ValueError(f"{bin_path} too short: {len(packed)} < {needed}")
    return unpack_bits_msb_first(packed[:needed], bit_len)


def load_metadata(meta_path: Path) -> dict:
    return json.loads(meta_path.read_text(encoding="utf-8"))


def subframes_to_bits(subframes: list[int]) -> list[int]:
    bits: list[int] = []
    for sf in subframes:
        for i in range(32):
            bits.append((sf >> i) & 1)
    return bits


def parse_spdif_raw_bits(raw_bits: list[int], sample_bits: int) -> list[int]:
    if sample_bits not in (16, 24):
        raise ValueError("sample_bits must be 16 or 24")
    if len(raw_bits) % 32 != 0:
        raise ValueError("raw bitstream length must be divisible by 32")

    out: list[int] = []
    for s in range(0, len(raw_bits), 32):
        sf = raw_bits[s : s + 32]
        sample = 0
        for i, b in enumerate(sf[4:28]):
            sample |= (b & 1) << i
        if sample_bits == 16:
            sample &= 0xFFFF
            if sample & 0x8000:
                sample -= 0x10000
        else:
            sample &= 0xFFFFFF
            if sample & 0x800000:
                sample -= 0x1000000
        out.append(sample)
    return out


def find_subsequence(haystack: list[int], needle: list[int]) -> int:
    if not needle:
        return 0
    if len(needle) > len(haystack):
        return -1
    last = len(haystack) - len(needle)
    first = needle[0]
    for i in range(last + 1):
        if haystack[i] != first:
            continue
        if haystack[i : i + len(needle)] == needle:
            return i
    return -1
