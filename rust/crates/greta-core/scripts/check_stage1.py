"""Stage 1 of the Rust core, timing and audio: does a measurement of it satisfy the four rules below?

    uv run python rust/crates/greta-core/scripts/check_stage1.py <reference.tsv> <java.tsv> <rust.tsv>

The files come from rust/crates/greta-bus/scripts/measure_timing.py. <reference.tsv> gives Java's range of end - start
per FML, from an earlier run on this computer; <java.tsv> and <rust.tsv> are both cores'
answers to the same requests (--out and --shadow-out of one run), which gives Java's audio for each. Every Rust pass must
have:
1. Java's audio bytes for that request, and the golden's duration (tests/golden/<fml>/audio.json, +/- 0.05 s; none for
   a laugh);
2. end - start within [Java's min - 40 ms, Java's max + 40 ms] of the reference; 07-emotion-tristesse may also take its
   short variant (SHORT);
3. its start feedback at most 40 ms after its audio's start;
4. feedback "start" then "end".
At least 5 passes of each FML on both sides. A reference whose own spread exceeds 40 ms is refused, to be looked at.
Prints one line per FML and one per problem; exit code 0 when accepted.
"""
from __future__ import annotations

import argparse
import csv
import json
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[4]
PASSES = 5
FRAME_MS = 40
AUDIO_S = 0.05  # tests/tolerances.toml: audio_s
BYTES_PER_S = 32_000  # 16 kHz, 16-bit, mono
# Java's min and max (ms) when the planner leaves out the optional gesture and gaze of sadness, in 9 % of the requests
# (measured over 60 passes), so that a reference of 5 passes may have none.
SHORT = {"07-emotion-tristesse": (3676, 3710)}


def read(path: Path) -> list[dict]:
    with path.open(encoding="utf-8", newline="") as f:
        return list(csv.DictReader(f, delimiter="\t"))


def by_fml(rows: list[dict]) -> dict[str, list[dict]]:
    groups: dict[str, list[dict]] = {}
    for row in rows:
        groups.setdefault(row["fml"], []).append(row)
    return groups


def length(row: dict) -> int | None:
    return int(row["end_ms"]) - int(row["start_ms"]) if row["start_ms"] and row["end_ms"] else None


def check_pass(row: dict, java: dict | None, ranges: list[tuple[int, int]], golden_s: float) -> list[str]:
    """What is wrong with one Rust pass."""
    if row["feedback"] != "start,end":
        return [f"feedback {row['feedback'] or 'none'}"]
    problems = []
    ms = length(row)
    allowed = [(low - FRAME_MS, high + FRAME_MS) for low, high in ranges]
    if not any(low <= ms <= high for low, high in allowed):
        problems.append(f"end - start {ms} ms, outside {' and '.join(f'[{low}, {high}]' for low, high in allowed)}")
    if java is None:
        problems.append(f"request {row['request_id']} is not in Java's measurement")
    elif row["audio_sha256"] != java["audio_sha256"]:
        problems.append("not Java's audio")
    audio_s = int(row["audio_bytes"]) / BYTES_PER_S
    if abs(audio_s - golden_s) > AUDIO_S or (golden_s == 0 and audio_s > 0):
        problems.append(f"audio {audio_s:.3f} s, golden {golden_s:.3f} s")
    if row["audio_start_s"]:
        late = round(int(row["start_ms"]) - float(row["audio_start_s"]) * 1000)
        if not 0 <= late <= FRAME_MS:
            problems.append(f"start {late} ms after the audio")
    return problems


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("reference", type=Path)
    parser.add_argument("java", type=Path)
    parser.add_argument("rust", type=Path)
    args = parser.parse_args()
    java = {row["request_id"]: row for row in read(args.java)}
    rust = by_fml(read(args.rust))
    reference = by_fml(read(args.reference))
    problems = [f"{fml}: not in the reference" for fml in rust if fml not in reference]

    for fml, rows in reference.items():
        known = [ms for ms in map(length, rows) if ms is not None]
        passes = rust.get(fml, [])
        if not known:
            problems.append(f"{fml}: no Java reference pass has a start and an end")
            continue
        print(f"{fml:24} Java [{min(known)}, {max(known)}]  Rust {[length(row) for row in passes]}")
        if len(known) < PASSES:
            problems.append(f"{fml}: {len(known)} Java reference passes, at least {PASSES} needed")
        if max(known) - min(known) > FRAME_MS:
            problems.append(f"{fml}: Java alone varies by {max(known) - min(known)} ms")
        if len(passes) < PASSES:
            problems.append(f"{fml}: {len(passes)} Rust passes, at least {PASSES} needed")
        golden_s = json.loads((REPO / "tests" / "golden" / fml / "audio.json").read_text())["duration"]
        ranges = [(min(known), max(known))] + ([SHORT[fml]] if fml in SHORT else [])
        for row in passes:
            wrong = check_pass(row, java.get(row["request_id"]), ranges, golden_s)
            problems += [f"{fml} pass {row['pass']}: {why}" for why in wrong]

    print()
    for problem in problems:
        print(problem)
    requests = sum(map(len, rust.values()))
    print(f"{'REFUSED' if problems else 'accepted'}: {requests} requests, {len(rust)} FML, {len(problems)} problems")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
