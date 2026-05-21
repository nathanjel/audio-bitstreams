import json
import os
import subprocess
from pathlib import Path

from common.bitstream_utils import load_metadata, load_packed_bits


def _run(cmd: list[str], cwd: Path) -> None:
    subprocess.run(cmd, cwd=str(cwd), check=True)


def _repo_root() -> Path:
    return Path(__file__).resolve().parents[3]


def build_vectors(out_dir: Path, sample_rate_hz: int) -> dict:
    out_dir.mkdir(parents=True, exist_ok=True)
    root = _repo_root()

    raw_bin = out_dir / "spdif_raw.bin"
    raw_meta = out_dir / "spdif_raw.json"
    bmc_bin = out_dir / "spdif_bmc.bin"
    bmc_meta = out_dir / "spdif_bmc.json"

    _run(
        [
            "cargo",
            "run",
            "--quiet",
            "--bin",
            "bitstreams",
            "--",
            "gen",
            "spdif-raw",
            "--pattern",
            "seq:11,22,33,44,55,66,77,88",
            "--frames",
            "65",
            "--channels",
            "2",
            "--sample-rate",
            str(sample_rate_hz),
            "--sample-bits",
            "24",
            "--out-bin",
            str(raw_bin),
            "--out-meta",
            str(raw_meta),
        ],
        root,
    )
    _run(
        [
            "cargo",
            "run",
            "--quiet",
            "--bin",
            "bitstreams",
            "--",
            "gen",
            "spdif-bmc",
            "--input-raw-bin",
            str(raw_bin),
            "--input-raw-meta",
            str(raw_meta),
            "--line-fs",
            "100000000",
            "--out-bin",
            str(bmc_bin),
            "--out-meta",
            str(bmc_meta),
        ],
        root,
    )

    raw_md = load_metadata(raw_meta)
    bmc_md = load_metadata(bmc_meta)
    raw_len = raw_md["options"]["bit_len"]
    bmc_len = bmc_md["options"]["line_bit_len"]

    compare_raw_len = raw_len - 64
    raw_bits = load_packed_bits(raw_bin, compare_raw_len)
    bmc_bits = load_packed_bits(bmc_bin, bmc_len)

    bit_rate = float(raw_md["bit_rate_hz"])
    line_rate = float(bmc_md["line_sample_rate_hz"])
    half_period = int(round(line_rate / (2.0 * bit_rate)))

    manifest = {
        "raw_bits_len": len(raw_bits),
        "encoded_raw_bits_len": raw_len,
        "bmc_bits_len": len(bmc_bits),
        "bit_rate_hz": bit_rate,
        "line_sample_rate_hz": line_rate,
        "half_period_clks": half_period,
        "sample_rate_hz": sample_rate_hz,
    }
    (out_dir / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")

    return {
        "raw_bits": raw_bits,
        "bmc_bits": bmc_bits,
        "half_period_clks": half_period,
        "manifest": manifest,
    }


def vectors_dir(sample_rate_hz: int) -> Path:
    root = _repo_root()
    d = root / "out" / "sim_vectors" / f"spdif_{sample_rate_hz}_100m"
    d.mkdir(parents=True, exist_ok=True)
    return d


def configured_sample_rate() -> int:
    return int(os.getenv("SAMPLE_RATE_HZ", "48000"))


def load_or_build_vectors(sample_rate_hz: int | None = None) -> dict:
    if sample_rate_hz is None:
        sample_rate_hz = configured_sample_rate()
    d = vectors_dir(sample_rate_hz)
    manifest = d / "manifest.json"
    if manifest.exists():
        data = json.loads(manifest.read_text(encoding="utf-8"))
        if (
            int(data.get("sample_rate_hz", 0)) == sample_rate_hz
            and "encoded_raw_bits_len" in data
        ):
            raw_bits = load_packed_bits(d / "spdif_raw.bin", int(data["raw_bits_len"]))
            bmc_bits = load_packed_bits(d / "spdif_bmc.bin", int(data["bmc_bits_len"]))
            return {
                "raw_bits": raw_bits,
                "bmc_bits": bmc_bits,
                "half_period_clks": int(data["half_period_clks"]),
                "manifest": data,
            }
    return build_vectors(d, sample_rate_hz)

