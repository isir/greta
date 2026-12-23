"""Stage 3 of the Rust core, face and lips: do its frames satisfy the rules below?

    uv run python rust/crates/greta-core/scripts/check_stage3.py <folder>/face [--tsv <out.tsv>]

<folder> comes from capture_stage3.py. This checks
- rule 2: for every request, the Rust core's face passes tests/reference.py's comparison with tests/golden/ (or one of
  its variants), with the tolerances of tests/tolerances.toml;
- rule 4: from the first request to the last, those between the requests included, the numbers of the Rust frames follow
  each other, and in every pass their delays (arrival - number * 40 ms) spread (95th percentile - minimum) at most 10 ms
  more than Java's.
Every FML of tests/fml/ needs at least 5 passes. Rule 3, the comparison with Java's frames, is tests/live_faces.rs.
Prints one line per request, per pass and per problem; exit code 0 when accepted.
"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path

import numpy as np

from check_stage2 import FRAME_S, PASSES, REPO, SPREAD_S, against_goldens, load

COLUMNS = ["pass", "fml", "java_start_s", "rust_start_s", "java_frames", "rust_frames", "problems"]


def spread(frame: np.ndarray, arrival: np.ndarray) -> float:
    """How unevenly the frames came, in seconds."""
    if not len(frame):
        return 0.0
    delay = arrival - frame * FRAME_S
    return float(np.percentile(delay, 95) - delay.min())


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--tsv", type=Path, help="write a row per request")
    args = parser.parse_args()
    problems, rows, frames = [], [], 0
    passes = {path.stem: 0 for path in (REPO / "tests" / "fml").glob("*.xml")}
    last = None  # number of the Rust core's last frame
    for stream_file in sorted(args.folder.glob("*/stream.npz"), key=lambda p: int(p.parent.name)):
        number = stream_file.parent.name
        for path in sorted(stream_file.parent.glob("*/both.npz")):
            name = path.parent.name
            passes[name] = passes.get(name, 0) + 1
            wrong = against_goldens(name, load(path.parent), "fap")
            problems += [f"{name} pass {number}: {why}" for why in wrong]
            with np.load(path) as both:
                java, rust = len(both["java_frame"]), len(both["rust_frame"])
                rows.append([number, name, both["java_start"], both["rust_start"], java, rust, len(wrong)])
            print(f"pass {number} {name:24} frames {java:3} {rust:3}")

        with np.load(stream_file) as stream:
            java, rust = stream["java_frame"], stream["rust_frame"]
            uneven = [spread(stream[f"{side}_frame"], stream[f"{side}_arrival"]) * 1000 for side in ("java", "rust")]
        numbers = rust if last is None else np.concatenate([[last], rust])
        jumps = np.nonzero(np.diff(numbers) != 1)[0]
        problems += [f"pass {number}: Rust frame {numbers[at + 1]} follows {numbers[at]}" for at in jumps]
        if uneven[1] > uneven[0] + SPREAD_S * 1000:
            problems.append(f"pass {number}: delays spread over {uneven[1]:.1f} ms, Java {uneven[0]:.1f} ms")
        last = numbers[-1] if len(numbers) else last
        frames += len(rust)
        steady = f"{len(jumps)} jumps" if len(jumps) else "none left out"
        print(f"pass {number}: {len(rust)} Rust frames, {steady}; {len(java)} of Java's; "
              f"spread {uneven[0]:.1f} {uneven[1]:.1f} ms")
    problems += [f"{name}: {count} passes, at least {PASSES} needed" for name, count in sorted(passes.items())
                 if count < PASSES]
    if args.tsv:
        lines = ["\t".join(COLUMNS), *("\t".join(map(str, row)) for row in rows)]
        args.tsv.write_text("\n".join(lines) + "\n", encoding="utf-8")

    print()
    for problem in problems:
        print(problem)
    print(f"{'REFUSED' if problems else 'accepted'}: {len(rows)} requests, {frames} Rust frames, "
          f"{len(problems)} problems")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
