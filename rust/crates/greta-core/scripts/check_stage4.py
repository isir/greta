"""Stage 4 of the Rust core, cancel and composition: do they satisfy the rules below?

    uv run python rust/crates/greta-core/scripts/check_stage4.py <folder> [--tsv <out.tsv>]

<folder> comes from capture_stage4.py. This checks
- rule 1: the feedback of the Rust core is Java's, the same kinds for the same requests in the same order; in the
  scenarios of SWEPT and `HALT over nothing`, where Java loses a message, it is what is written there;
- rule 2: `stopped`, `dead` and the `start` of `cancel-<id>` come within 40 ms of the message, the `end` of that 0.80 s
  later, and an appended request starts when the one before it ends;
- rule 3: the audio is Java's, byte for byte, and `start at` is the request's `start`; a request that the Rust core
  tells `dead` may have none;
- rule 5: from 10 frames after a cancel until another request moves it, the face is still, lips included;
- of rule 4, that the elbow of 04 and 11, cancelled while it is held, goes back in ten equal steps.
Every scenario of capture_stage4.py needs at least 3 passes. The rest of rule 4, the comparison with what Java's rule
gives for the body, is tests/live_compositions.rs.
Prints one line per scenario played and per problem; exit code 0 when accepted.
"""
from __future__ import annotations

import argparse
import csv
import re
import sys
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from capture_stage4 import SCENARIOS

PASSES = 3
NEAR_S = 0.040
REST_S = 0.7986  # how long the rest pose of a cancel lasts
FPS, STILL = 25, 10  # frames per second; after how many of them a cancelled face is still
ELBOW, HELD, STEPS = 38, 100_000, 10
ELBOWS = ("cancel 04", "cancel 11", "11, then 11 cancelled")


# Where Java does otherwise: which requests each cancel stops, and that cancel, in the order the Rust core must tell.
SWEPT = {
    # Java loses a cancel that comes before it has read the request (a known bug).
    "request and cancel sent together": [((f"{k}",), f"{k}") for k in range(6)],
    "cancel 2 to 16 ms after the request": [((f"{k}",), f"{k}") for k in range(8)],
    "cancel B, queued behind A": [((f"{k}a", f"{k}b"), f"{k}b") for k in range(3)],
    # A request that Java is planning when another one is cancelled survives.
    "cancel A while B is planned": [((f"{k}a", f"{k}b"), f"{k}a") for k in range(4)],
}
# Java loses the request (a known bug). Neither core tells about the other two ids, but the Rust core sends their audio.
HALTED = "start b, end b, start c, end c"
LOST = {"HALT over nothing": "b", "HALT over nothing, id with idle": "idle", "HALT over nothing, id with rest": "rest"}


@dataclass
class Event:
    at: float  # seconds since the first message
    core: str  # none for a message sent
    event: str
    request: str
    clock: float | None  # the core's
    more: str


def short(request: str) -> str:
    """Without what makes the id unique."""
    return re.sub(r"c\d+x\d+x\d+x", "", request)


def read(path: Path) -> list[Event]:
    with path.open(encoding="utf-8", newline="") as file:
        return [Event(float(row["seconds"]), row["core"], row["event"], short(row["request"]),
                      float(row["clock"]) if row["clock"] else None, row["more"])
                for row in csv.DictReader(file, delimiter="\t")]


def feedback(events: list[Event], core: str) -> list[Event]:
    return [e for e in events if e.core == core and e.event != "audio"]


def told(events: list[Event], core: str) -> str:
    return ", ".join(f"{e.event} {e.request}" for e in feedback(events, core))


def is_swept(told: list[str], acts: list[tuple[tuple[str, ...], str]]) -> bool:
    """Whether each cancel stops its requests, and only then plays. A request that is cancelled within milliseconds may
    not have started yet."""
    for requests, cancel in acts:
        played = [f"start cancel-{cancel}", f"end cancel-{cancel}"]
        if played[0] not in told:
            return False
        at = told.index(played[0])
        before, told = told[:at], told[at:]
        of = {request: [each for each in before if each.split()[1] == request] for request in requests}
        ends = all(each in ([f"dead {r}"], [f"start {r}", f"stopped {r}"]) for r, each in of.items())
        if not ends or sum(map(len, of.values())) != len(before) or told[:2] != played:
            return False
        told = told[2:]
    return not told


def same_feedback(scenario: str, events: list[Event]) -> list[str]:
    """Rule 1."""
    java, rust = told(events, "java"), told(events, "rust")
    if scenario in SWEPT:
        expected = "; ".join(f"{' and '.join(requests)} stopped or dead, then start and end of cancel-{cancel}"
                             for requests, cancel in SWEPT[scenario])
        return [] if is_swept(rust.split(", "), SWEPT[scenario]) else [f"feedback {rust}; expected {expected}"]
    if scenario == "HALT over nothing":
        return [] if rust == HALTED else [f"feedback {rust}; expected {HALTED}"]
    return [] if rust == java else [f"feedback {rust}; Java {java}"]


def in_time(events: list[Event]) -> list[str]:
    """Rule 2."""
    wrong = []
    sent = [e for e in events if not e.core]
    rust = feedback(events, "rust")
    stoppers = [e for e in sent if e.event == "cancel" or "replace" in e.more]
    for e in rust:
        if e.event in ("stopped", "dead") or (e.event == "start" and e.request.startswith("cancel-")):
            late = e.at - max((s.at for s in stoppers if s.at <= e.at), default=-np.inf)
            if late > NEAR_S:
                wrong.append(f"{e.event} {e.request} came {late * 1000:.0f} ms after the message")
    for start, end in zip(rust, rust[1:]):
        if start.event == "start" and end.event == "end" and start.request == end.request and (
                start.request.startswith("cancel-") and abs(end.clock - start.clock - REST_S) > NEAR_S):
            wrong.append(f"{start.request} lasts {end.clock - start.clock:.3f} s")
    names = [f"cancel-{s.request}" if s.event == "cancel" else s.request for s in sent]
    for before, name, s in zip(names, names[1:], sent[1:]):
        starts = [e.clock for e in rust if (e.event, e.request) == ("start", name)]
        ends = [e.clock for e in rust if (e.event, e.request) == ("end", before)]
        if "append" in s.more and starts and not (ends and abs(starts[0] - ends[-1]) <= NEAR_S):
            gap = f"{(starts[0] - ends[-1]) * 1000:.0f} ms after the end of {before}" if ends else f"without {before}"
            wrong.append(f"{name} starts {gap}")
    return wrong


def same_audio(scenario: str, events: list[Event]) -> list[str]:
    """Rule 3."""
    java, rust = ({e.request: e for e in events if (e.core, e.event) == (core, "audio")} for core in ("java", "rust"))
    wrong = []
    expected = set(java) | {LOST[scenario]} if scenario in LOST else set(java)
    # Cancelled before its sentence was made.
    expected -= {e.request for e in feedback(events, "rust") if e.event == "dead" and e.request not in rust}
    if set(rust) != expected:
        wrong.append(f"audio of {', '.join(sorted(rust)) or 'nothing'}; Java of {', '.join(sorted(java))}")
    for request, audio in rust.items():
        if request in java and audio.more != java[request].more:
            wrong.append(f"audio of {request} is not Java's")
        for start in feedback(events, "rust"):
            if (start.event, start.request) == ("start", request) and abs(start.clock - audio.clock) > NEAR_S:
                wrong.append(f"audio of {request} starts {(start.clock - audio.clock) * 1000:.0f} ms before its start")
    return wrong


def still_face(events: list[Event], frame: np.ndarray, mask: np.ndarray, values: np.ndarray) -> list[str]:
    """Rule 5, for the Rust core's frames."""
    wrong = []
    for cancel in feedback(events, "rust"):
        if cancel.event != "start" or not cancel.request.startswith("cancel-"):
            continue
        at = int(cancel.clock * FPS)
        others = [int(e.clock * FPS) for e in events
                  if (e.core, e.event) == ("rust", "audio") and e.clock > cancel.clock]
        after = (frame >= at + STILL) & (frame < min(others, default=np.iinfo(np.int32).max))
        if not after.any():
            wrong.append(f"no face frame after {cancel.request}")
            continue
        moving = np.argwhere(mask[after] & (values[after] != 0))
        if len(moving):
            row, channel = moving[0]
            wrong.append(f"after {cancel.request}, face frame {frame[after][row]} has {values[after][row, channel]} "
                         f"on channel {channel}")
            continue
        before = np.nonzero(frame <= at)[0]
        for channel in np.nonzero(mask[before[-1]])[0] if len(before) else ():
            left = values[mask[:, channel] & (frame <= at + STILL), channel][-1]
            if left:
                wrong.append(f"{cancel.request} leaves channel {channel} of the face at {left}")
    return wrong


def even_elbow(request: np.ndarray, mask: np.ndarray, values: np.ndarray) -> list[str]:
    """The elbow of rule 4, for the Rust core's frames."""
    first = np.nonzero(np.char.startswith(request, "cancel-"))[0]
    if not len(first) or not first[0] or len(request) < first[0] + STEPS or not mask[first[0] - 1, ELBOW] or (
            abs(values[first[0] - 1, ELBOW]) < HELD):
        return ["the elbow is not held when the cancel comes"]
    held = values[first[0] - 1, ELBOW]
    for step, value in enumerate(values[first[0]:first[0] + STEPS, ELBOW], 1):
        if abs(value - held * (1 - step / STEPS)) > 1:
            return [f"the elbow goes from {held} to {value} in step {step} of {STEPS}"]
    return []


def problems(folder: Path) -> list[str]:
    """What is wrong with one scenario played, `folder.name`."""
    events = read(folder / "events.tsv")
    with np.load(folder / "frames.npz") as frames:
        face = [frames[f"rust_fap_{name}"] for name in ("frame", "mask", "values")]
        body = [frames[f"rust_bap_{name}"] for name in ("request", "mask", "values")]
    wrong = same_feedback(folder.name, events) + in_time(events) + same_audio(folder.name, events)
    wrong += still_face(events, *face)
    return wrong + even_elbow(*body) if folder.name in ELBOWS else wrong


def slowest(events: list[Event], core: str) -> float:
    """The longest time from a cancel to the start of its rest pose, in milliseconds."""
    times = [min((e.at - s.at for e in feedback(events, core) if e.at >= s.at
                  and (e.event, e.request) == ("start", f"cancel-{s.request}")), default=np.nan)
             for s in events if s.event == "cancel"]
    times = [each for each in times if each == each]
    return max(times) * 1000 if times else np.nan


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--tsv", type=Path, help="write a row per scenario played")
    args = parser.parse_args()
    found, rows = [], [["pass", "scenario", "java_feedback", "rust_feedback", "java_cancel_ms", "rust_cancel_ms",
                        "problems"]]
    passes = dict.fromkeys(SCENARIOS, 0)
    for number in sorted((path for path in args.folder.iterdir() if path.is_dir()), key=lambda path: int(path.name)):
        for name in SCENARIOS:
            folder = number / name
            if not folder.is_dir():
                continue
            passes[name] += 1
            wrong, events = problems(folder), read(folder / "events.tsv")
            found += [f"{name}, pass {number.name}: {why}" for why in wrong]
            slow = [slowest(events, core) for core in ("java", "rust")]
            rows.append([number.name, name, told(events, "java"), told(events, "rust"),
                         *("" if each != each else f"{each:.1f}" for each in slow), str(len(wrong))])
            java, rust = ("lost" if each != each else f"{each:.0f} ms" for each in slow)
            cancels = f"cancel to rest pose at most: Java {java}, Rust {rust}" if rust != "lost" else ""
            print(f"pass {number.name} {name:38} {len(wrong)} problems  {cancels}".rstrip())
    found += [f"{name}: {count} passes, at least {PASSES} needed" for name, count in passes.items() if count < PASSES]
    if args.tsv:
        args.tsv.write_text("".join("\t".join(row) + "\n" for row in rows), encoding="utf-8")

    print()
    for problem in found:
        print(problem)
    print(f"{'REFUSED' if found else 'accepted'}: {len(rows) - 1} scenarios played, {len(found)} problems")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
