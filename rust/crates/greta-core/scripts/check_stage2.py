"""Stage 2 of the Rust core, the body: do its frames satisfy the rules below?

    uv run python rust/crates/greta-core/scripts/check_stage2.py <folder> [--tsv <out.tsv>]

<folder> comes from capture_stage2.py. For every request:
1. the Rust core's answer passes tests/reference.py's comparison of the body, the audio and the end with tests/golden/
   (or one of its variants), with the tolerances of tests/tolerances.toml; its face is check_stage3.py;
2. both cores' body frames, counted from the first one, are as many, with the same masks, and values at most 1 apart, on
   every channel that no draw of the planner moves: all but the neck (51-71), and 07-emotion-tristesse, whose gesture
   and gaze are drawn. A request that starts 20 ms into a frame, for either core, is counted and left out: Java loses
   frames there, and which ones depends on its clock (a known Java bug). One core may
   have one frame more, which is counted: the boundary drawn at the end moves it by up to 24 ms, and a request that
   lasts a whole number of frames (01, 03, 04 and others) gets one more or not by the rounding of its start (same bug).
   tests/live_draws.rs shows, for every request of the capture, that Java's draw and start give Java's frames;
3. the Rust frames arrive in order, and their delays (arrival - number * 40 ms) spread (95th percentile - minimum) at
   most 10 ms more than Java's.
Every FML of tests/fml/ needs at least 5 passes. The timing is check_stage1.py.
Prints one line per request and one per problem; exit code 0 when accepted.
"""
from __future__ import annotations

import argparse
import sys
from dataclasses import dataclass
from pathlib import Path

import numpy as np

REPO = Path(__file__).resolve().parents[4]
sys.path[:0] = [str(REPO / "tests"), str(REPO / "clients" / "python")]
from reference import Capture, compare, load, load_tolerances, references  # noqa: E402

PASSES = 5
FRAME_S = 0.04
NECK = slice(51, 72)
DRAWN = "07-emotion-tristesse"
SPREAD_S = 0.010
COLUMNS = ["pass", "fml", "java_start_s", "rust_start_s", "java_frames", "rust_frames", "values", "max_gap",
           "java_spread_ms", "rust_spread_ms", "problems"]


@dataclass
class Body:
    """The body frames of one core for one request, as they came."""
    arrival: np.ndarray
    frame: np.ndarray
    mask: np.ndarray
    values: np.ndarray
    start: float  # of the audio, on the core's clock; nan without audio

    @classmethod
    def load(cls, data, side: str) -> Body:
        arrays = {name: data[f"{side}_{name}"] for name in ("arrival", "frame", "mask", "values")}
        return cls(**arrays, start=float(data[f"{side}_start"]))

    def half_frame_start(self) -> bool:
        return not np.isnan(self.start) and round(self.start * 1000) % 40 == 20

    def spread(self) -> float:
        """How unevenly the frames came, in seconds."""
        if not len(self.frame):
            return 0.0
        delay = self.arrival - self.frame * FRAME_S
        return float(np.percentile(delay, 95) - delay.min())


def against_goldens(name: str, answer: Capture, kind: str) -> list[str]:
    """Problems of the frames of a kind ("bap", "fap"), of the audio and of the end."""
    tolerances = load_tolerances(REPO / "tests" / "tolerances.toml", name)
    tolerances.streams = {kind: tolerances.streams[kind]}
    results = [compare(load(ref), answer, tolerances) for ref in references(REPO / "tests" / "golden" / name)]
    best = min(results, key=len)
    return [f"golden: {problem}" for problem in best]


def against_java(java: Body, rust: Body) -> tuple[list[str], int, int]:
    """Problems, how many values were compared, the largest gap."""
    common = min(len(java.frame), len(rust.frame))
    if abs(len(java.frame) - len(rust.frame)) > 1 or not common:
        return [f"{len(rust.frame)} frames, Java {len(java.frame)}"], 0, 0
    problems = []
    both = java.mask[:common] & rust.mask[:common]
    masks = java.mask[:common] != rust.mask[:common]
    gaps = np.where(both, np.abs(java.values[:common].astype(np.int64) - rust.values[:common]), 0)
    masks[:, NECK] = False
    gaps[:, NECK] = 0
    for channel in np.nonzero(masks.any(0))[0]:
        rows = np.nonzero(masks[:, channel])[0]
        problems.append(f"channel {channel}: set by one core only in {len(rows)} frames, first in number {rows[0]}")
    for channel in np.nonzero((gaps > 1).any(0))[0]:
        rows = np.nonzero(gaps[:, channel] > 1)[0]
        problems.append(f"channel {channel}: {len(rows)} frames more than 1 off, by up to {gaps[:, channel].max()}, "
                        f"first in number {rows[0]}")
    both[:, NECK] = False
    return problems, int(both.sum()), int(gaps.max())


def sending(java: Body, rust: Body) -> list[str]:
    problems = []
    if (np.diff(rust.frame) <= 0).any() or (np.diff(rust.arrival) < 0).any():
        problems.append("frames out of order")
    if rust.spread() > java.spread() + SPREAD_S:
        problems.append(f"delays spread over {rust.spread() * 1000:.1f} ms, Java {java.spread() * 1000:.1f} ms")
    return problems


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--tsv", type=Path, help="write a row per request")
    args = parser.parse_args()
    captures = sorted(args.folder.glob("*/*/both.npz"), key=lambda p: (int(p.parts[-3]), p.parts[-2]))
    problems, rows, left_out, longer = [], [], 0, 0
    passes = {path.stem: 0 for path in (REPO / "tests" / "fml").glob("*.xml")}
    for path in captures:
        number, name = path.parts[-3], path.parts[-2]
        passes[name] = passes.get(name, 0) + 1
        with np.load(path) as data:
            java, rust = Body.load(data, "java"), Body.load(data, "rust")
        wrong = against_goldens(name, load(path.parent), "bap") + sending(java, rust)
        values = gap = 0
        note = ""
        if name == DRAWN:
            note = "not compared with Java: drawn"
        elif java.half_frame_start() or rust.half_frame_start():
            left_out += 1
            note = "not compared with Java: starts 20 ms into a frame"
        else:
            different, values, gap = against_java(java, rust)
            wrong += different
            if not different and len(java.frame) != len(rust.frame):
                longer += 1
                note = "one frame longer for one core"
        problems += [f"{name} pass {number}: {why}" for why in wrong]
        rows.append([number, name, java.start, rust.start, len(java.frame), len(rust.frame), values, gap,
                     round(java.spread() * 1000, 1), round(rust.spread() * 1000, 1), len(wrong)])
        print(f"pass {number} {name:24} frames {len(java.frame):3} {len(rust.frame):3}  {values:6} values, gap {gap}  "
              f"spread {java.spread() * 1000:5.1f} {rust.spread() * 1000:5.1f} ms  {note}")
    problems += [f"{name}: {count} passes, at least {PASSES} needed" for name, count in sorted(passes.items())
                 if count < PASSES]
    if args.tsv:
        lines = ["\t".join(COLUMNS), *("\t".join(map(str, row)) for row in rows)]
        args.tsv.write_text("\n".join(lines) + "\n", encoding="utf-8")

    print()
    for problem in problems:
        print(problem)
    print(f"{'REFUSED' if problems else 'accepted'}: {len(captures)} requests, {sum(row[6] for row in rows)} values "
          f"compared with Java's, {left_out} requests left out, {longer} requests one frame longer for one core, "
          f"{len(problems)} problems")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
