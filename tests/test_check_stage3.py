"""rust/crates/greta-core/scripts/check_stage3.py on small made-up captures (no Greta needed): the Rust core gives the
face of tests/golden/, one frame every 40 ms; Java leaves every fifth number out."""
from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from reference import load, save  # noqa: E402

SCRIPT = HERE.parent / "rust" / "crates" / "greta-core" / "scripts" / "check_stage3.py"
FML = sorted(path.stem for path in (HERE / "fml").glob("*.xml"))
SAD = "07-emotion-tristesse"
PASS_FRAMES = 500


@pytest.fixture(scope="module")
def goldens() -> dict:
    return {name: load(HERE / "golden" / name) for name in FML}


@pytest.fixture
def streams() -> list[dict[str, np.ndarray]]:
    """By pass, the numbers of all face frames of both cores and when they came, 3 ms after their time."""
    made = []
    for p in range(5):
        rust = 2000 + p * PASS_FRAMES + np.arange(PASS_FRAMES, dtype=np.int32)
        java = rust[rust % 5 != 0] - 1000
        made.append({"java_frame": java, "java_arrival": java * 0.04 + 0.003,
                     "rust_frame": rust, "rust_arrival": rust * 0.04 + 0.003})
    return made


def check(folder: Path, goldens: dict, streams: list) -> tuple[int, str]:
    for p, stream in enumerate(streams, 1):
        for name, golden in goldens.items():
            save(golden, folder / str(p) / name, {})
            fap = golden.streams["fap"]
            side = {"frame": fap.frame, "arrival": fap.frame * 0.04, "mask": fap.mask, "values": fap.values,
                    "start": np.array(0.0), "end": np.array(1.0)}
            np.savez(folder / str(p) / name / "both.npz",
                     **{f"{core}_{key}": array for core in ("java", "rust") for key, array in side.items()})
        np.savez(folder / str(p) / "stream.npz", **stream)
    done = subprocess.run([sys.executable, str(SCRIPT), str(folder)], capture_output=True, text=True)
    assert done.stderr == ""
    return done.returncode, done.stdout


def test_accepts_a_steady_stream(tmp_path, goldens, streams):
    code, out = check(tmp_path, goldens, streams)
    assert code == 0, out
    assert "pass 1: 500 Rust frames, none left out; 400 of Java's" in out
    assert out.rstrip().endswith("accepted: 80 requests, 2500 Rust frames, 0 problems")


def test_reports_a_gap(tmp_path, goldens, streams):
    for key in ("rust_frame", "rust_arrival"):
        streams[1][key] = np.delete(streams[1][key], 7)
    code, out = check(tmp_path, goldens, streams)
    assert code == 1 and "pass 2: Rust frame 2508 follows 2506" in out


def test_reports_a_gap_between_two_passes(tmp_path, goldens, streams):
    for key in ("rust_frame", "rust_arrival"):
        streams[1][key] = streams[1][key][2:]
    code, out = check(tmp_path, goldens, streams)
    assert code == 1 and "pass 2: Rust frame 2502 follows 2499" in out


def test_reports_a_number_twice(tmp_path, goldens, streams):
    streams[0]["rust_frame"][8:] -= 1
    code, out = check(tmp_path, goldens, streams)
    assert code == 1 and "pass 1: Rust frame 2007 follows 2007" in out


def test_reports_late_frames(tmp_path, goldens, streams):
    streams[2]["rust_arrival"][::4] += 0.011
    code, out = check(tmp_path, goldens, streams)
    assert code == 1 and "pass 3: delays spread over 11.0 ms, Java 0.0 ms" in out


def test_reports_a_golden_problem(tmp_path, goldens, streams):
    wrong = goldens | {SAD: goldens["06-emotion-joie"]}
    code, out = check(tmp_path, wrong, streams)
    assert code == 1 and f"{SAD} pass 1: golden: fap channel" in out


def test_needs_five_passes_of_every_fml(tmp_path, goldens, streams):
    code, out = check(tmp_path, {name: goldens[name] for name in FML[1:]}, streams[:4])
    assert code == 1 and f"{SAD}: 4 passes, at least 5 needed" in out
    assert f"{FML[0]}: 0 passes, at least 5 needed" in out
