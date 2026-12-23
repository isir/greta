"""rust/crates/greta-core/scripts/check_stage2.py on small made-up captures (no Greta needed): both cores give the
frames of tests/golden/, or almost."""
from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from reference import load, save  # noqa: E402

SCRIPT = HERE.parent / "rust" / "crates" / "greta-core" / "scripts" / "check_stage2.py"
FML = sorted(path.stem for path in (HERE / "fml").glob("*.xml"))
GESTURE = "05-geste-iconique"
ARM = 36  # a channel of an arm, set in all frames but the first of 05
NECK = 52


@pytest.fixture(scope="module")
def goldens() -> dict:
    return {name: load(HERE / "golden" / name) for name in FML}


@pytest.fixture
def both(goldens) -> dict[str, dict[str, np.ndarray]]:
    """By FML, both cores' frames: Java's from frame 1000 on, Rust's from 2000 on, each 3 ms after its time."""
    made = {}
    for name, golden in goldens.items():
        bap, made[name] = golden.streams["bap"], {}
        for side, first in (("java", 1000), ("rust", 2000)):
            frame = first + np.arange(len(bap.frame), dtype=np.int32)
            made[name] |= {f"{side}_frame": frame, f"{side}_mask": bap.mask.copy(), f"{side}_values": bap.values.copy(),
                           f"{side}_arrival": frame * 0.04 + 0.003, f"{side}_start": np.array(first * 0.04)}
    return made


def check(folder: Path, goldens: dict, both: dict, passes: int = 5) -> tuple[int, str]:
    for p in range(1, passes + 1):
        for name, arrays in both.items():
            save(goldens[name], folder / str(p) / name, {})
            np.savez(folder / str(p) / name / "both.npz", **arrays)
    done = subprocess.run([sys.executable, str(SCRIPT), str(folder)], capture_output=True, text=True)
    assert done.stderr == ""
    return done.returncode, done.stdout


def test_accepts_equal_streams(tmp_path, goldens, both):
    both[GESTURE]["rust_values"][3, ARM] += 1
    both[GESTURE]["rust_values"][3, NECK] += 900  # a drawn head
    code, out = check(tmp_path, goldens, both)
    assert code == 0, out
    assert "accepted: 80 requests" in out
    assert " 0 requests left out, 0 requests one frame longer for one core, 0 problems" in out


def test_reports_a_wrong_mask(tmp_path, goldens, both):
    assert both[GESTURE]["rust_mask"][3, ARM]
    both[GESTURE]["rust_mask"][3, ARM] = False
    code, out = check(tmp_path, goldens, both)
    assert code == 1 and f"{GESTURE} pass 1: channel {ARM}: set by one core only in 1 frames, first in number 3" in out


def test_reports_two_units(tmp_path, goldens, both):
    both[GESTURE]["rust_values"][3, ARM] -= 2
    code, out = check(tmp_path, goldens, both)
    assert code == 1 and f"{GESTURE} pass 5: channel {ARM}: 1 frames more than 1 off, by up to 2" in out
    assert out.rstrip().endswith("5 problems")


def cut(arrays: dict, side: str, frames: int) -> None:
    for name in ("frame", "mask", "values", "arrival"):
        arrays[f"{side}_{name}"] = arrays[f"{side}_{name}"][:-frames]


@pytest.mark.parametrize("side", ["java", "rust"])
def test_allows_one_frame_less_and_compares_the_others(tmp_path, goldens, both, side):
    cut(both[GESTURE], side, 1)
    code, out = check(tmp_path, goldens, both)
    assert code == 0, out
    assert " 5 requests one frame longer for one core" in out
    both[GESTURE]["rust_values"][3, ARM] -= 2
    code, out = check(tmp_path / "other", goldens, both)
    assert code == 1 and f"{GESTURE} pass 5: channel {ARM}: 1 frames more than 1 off, by up to 2" in out


def test_reports_two_missing_frames(tmp_path, goldens, both):
    cut(both[GESTURE], "rust", 2)
    code, out = check(tmp_path, goldens, both)
    n = len(both[GESTURE]["java_frame"])
    assert code == 1 and f"{GESTURE} pass 1: {n - 2} frames, Java {n}" in out


@pytest.mark.parametrize("side", ["java", "rust"])
def test_leaves_out_a_half_frame_start(tmp_path, goldens, both, side):
    both[GESTURE]["rust_values"][3, ARM] -= 2
    both[GESTURE][f"{side}_start"] += 0.02
    code, out = check(tmp_path, goldens, both)
    assert code == 0, out
    assert " 5 requests left out" in out


def test_reports_late_frames(tmp_path, goldens, both):
    both[GESTURE]["rust_arrival"][::4] += 0.011
    code, out = check(tmp_path, goldens, both)
    assert code == 1 and "delays spread over 11.0 ms, Java 0.0 ms" in out


def test_reports_frames_out_of_order(tmp_path, goldens, both):
    both[GESTURE]["rust_frame"][[4, 5]] = both[GESTURE]["rust_frame"][[5, 4]]
    code, out = check(tmp_path, goldens, both)
    assert code == 1 and f"{GESTURE} pass 1: frames out of order" in out


def test_compares_with_the_goldens(tmp_path, goldens, both):
    wrong = dict(goldens)
    wrong[GESTURE] = goldens["04-geste-battement"]
    code, out = check(tmp_path, wrong, both)
    assert code == 1 and f"{GESTURE} pass 1: golden: bap" in out


def test_needs_five_passes_of_every_fml(tmp_path, goldens, both):
    code, out = check(tmp_path, goldens, both, passes=4)
    assert code == 1 and f"{GESTURE}: 4 passes, at least 5 needed" in out
    del both[GESTURE]
    code, out = check(tmp_path / "other", goldens, both)
    assert code == 1 and f"{GESTURE}: 0 passes, at least 5 needed" in out
