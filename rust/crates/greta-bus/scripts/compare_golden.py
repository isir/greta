"""Compare captures written by greta-capture with tests/golden/, through tests/reference.py unchanged.

    cargo run -p greta-bus --bin greta-capture -- --out <dir> tests/fml/*.xml      (Greta running)
    uv run python rust/crates/greta-bus/scripts/compare_golden.py <dir>

Each `<dir>/<name>/` is turned into a reference.Capture with the same construction as reference.capture()
(frames relative to the first audio start, or to the first frame without audio), then compared with
tests/golden/<name>/ and its variants under tests/tolerances.toml, as tests/test_reference.py does.
Exit code 0 when every capture matches a reference.
"""
from __future__ import annotations

import sys
from pathlib import Path

import numpy as np

REPO = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(REPO / "tests"))

from greta_client.messages import FRAME_S, parse_frames  # noqa: E402

from reference import KINDS, Capture, Stream, compare, load, load_tolerances, references  # noqa: E402


def load_rust_capture(folder: Path) -> Capture:
    end = (folder / "end.txt").read_text().strip()
    lines = (folder / "audio.txt").read_text().splitlines()
    audio = sorted(tuple(float(x) for x in line.split()) for line in lines if line.strip())
    frames = {kind: parse_frames(kind, (folder / f"{kind}s.txt").read_text(), folder.name) for kind in KINDS}
    every = frames["fap"] + frames["bap"]
    if audio:
        origin = round(audio[0][0] / FRAME_S)
    elif every:
        origin = min(f.frame for f in every)
    else:
        origin = 0
    cap = Capture(end=end)
    for kind in KINDS:
        fs = sorted(frames[kind], key=lambda f: f.frame)
        if not fs:
            cap.streams[kind] = Stream.empty()
            continue
        cap.streams[kind] = Stream(
            np.array([f.frame - origin for f in fs], np.int32),
            np.stack([f.mask for f in fs]),
            np.stack([f.values for f in fs]).astype(np.int32),
        )
    cap.audio_duration = sum(duration for _, duration in audio)
    return cap


def main(out: Path) -> int:
    failed = 0
    folders = sorted(d for d in out.iterdir() if (d / "end.txt").is_file())
    for folder in folders:
        golden = REPO / "tests" / "golden" / folder.name
        if not golden.is_dir():
            print(f"{folder.name:24} no reference")
            failed += 1
            continue
        cap = load_rust_capture(folder)
        tol = load_tolerances(REPO / "tests" / "tolerances.toml", folder.name)
        results = [(ref, compare(load(ref), cap, tol)) for ref in references(golden)]
        match = next((ref for ref, problems in results if not problems), None)
        if match is not None:
            print(f"{folder.name:24} PASS ({match.relative_to(REPO).as_posix()})")
            continue
        failed += 1
        print(f"{folder.name:24} FAIL")
        for ref, problems in results:
            print(f"    against {ref.relative_to(REPO).as_posix()}:")
            for problem in problems:
                print(f"        {problem}")
    print(f"{len(folders) - failed}/{len(folders)} captures match a reference")
    return 1 if failed or not folders else 0


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    sys.exit(main(Path(sys.argv[1])))
