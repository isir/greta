"""Play cancels and compositions to both cores at once, for check_stage4.py and tests/live_compositions.rs.

    GRETA_TTS_REPLAY=tests/tts rust/target/debug/greta-launcher --wait minimal-headless-activemq &
    GRETA_TTS_REPLAY=tests/tts rust/target/release/greta-core --shadow &
    uv run python rust/crates/greta-core/scripts/capture_stage4.py --passes 3 --out <folder>

Greta answers on its own topics, greta-core on the greta.shadow. ones.
<folder>/<pass>/<scenario>/ gets
- events.tsv: what was sent, then each core's audio and feedback, in the order they came: seconds since the first
  message, core (none for what was sent), event, request, the core's clock (`start at` of an audio message), and more:
  the FML and its mode, or the SHA-256 of the audio;
- frames.npz: every body and face frame of each core: number, arrival (seconds since the first message), request, mask
  and values;
- java-<request>.txt, rust-<request>.txt: the body messages of a request, one after the other.
"""
from __future__ import annotations

import argparse
import asyncio
import hashlib
import re
import sys
import time
from collections.abc import Awaitable, Callable
from pathlib import Path

import numpy as np

from capture_stage2 import REPO, SHADOW, Kept, Recorder
from greta_client import read_fml
from greta_client.messages import parse_frames, request_id_of, set_fml_id

COLUMNS = ["seconds", "core", "event", "request", "clock", "more"]
OVER = ("end", "stopped", "dead")
QUIET_S = 0.7  # longer than any pause of a body that still plays


class Player:
    """Sends the messages of a scenario, and knows what both cores answered."""

    def __init__(self, java: Recorder, rust: Recorder) -> None:
        self.sides = {"java": java, "rust": rust}
        self.sent: list[tuple[float, str, str, str]] = []  # when, event, request, more
        self.fml = {path.stem[:2]: read_fml(path) for path in sorted((REPO / "tests" / "fml").glob("*.xml"))}

    def play(self, fml: str, request: str, composition: str = "", reaction: str = "") -> None:
        modes = {"composition": composition, "reaction_type": reaction}
        attributes = "".join(f' {name}="{value}"' for name, value in modes.items() if value)
        text = re.sub("<fml-apml", "<fml-apml" + attributes, set_fml_id(self.fml[fml], request), count=1)
        self._send("fml", request, text, " ".join([fml, *(value for value in modes.values() if value)]))

    def cancel(self, request: str) -> None:
        self._send("cancel", request, request, "")

    def _send(self, kind: str, request: str, text: str, more: str) -> None:
        self.sent.append((time.monotonic(), kind, request, more))
        self.sides["java"]._send(kind, text.encode("utf-8"), request)

    async def until(self, request: str, kinds: tuple[str, ...] = ("start",), timeout: float = 15.0) -> None:
        """Until both cores gave the request a feedback of these kinds."""
        end = time.monotonic() + timeout
        for side, recorder in self.sides.items():
            while not any(kind == "feedback" and headers["feedback-id"] == request and headers["feedback-type"] in kinds
                          for _, kind, headers, _ in list(recorder.came)):
                if time.monotonic() > end:
                    raise TimeoutError(f"{side}: no {' or '.join(kinds)} of {request}")
                await asyncio.sleep(0.002)

    async def quiet(self, timeout: float = 30.0) -> None:
        """Until neither core has anything left to say or to move; the Rust core's face never ends."""
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            last = max([at for at, *_ in self.sent] + [
                at for recorder in self.sides.values() for at, kind, *_ in list(recorder.came) if kind != "fap"])
            if time.monotonic() > last + QUIET_S:
                return
            await asyncio.sleep(0.05)
        raise TimeoutError("a core does not come to rest")


Scenario = Callable[[Player, str], Awaitable[None]]
SCENARIOS: dict[str, Scenario] = {}


def scenario(name: str) -> Callable[[Scenario], Scenario]:
    def named(play: Scenario) -> Scenario:
        SCENARIOS[name] = play
        return play
    return named


def cancelled(fml: str, after: float) -> Scenario:
    async def play(p: Player, t: str) -> None:
        p.play(fml, t + "a")
        await p.until(t + "a")
        await asyncio.sleep(after)
        p.cancel(t + "a")
    return play


for number, seconds in (("04", 0.9), ("06", 1.0), ("07", 1.2), ("11", 2.0)):
    SCENARIOS[f"cancel {number}"] = cancelled(number, seconds)


@scenario("11, then 11 cancelled")
async def _(p: Player, t: str) -> None:
    p.play("11", t + "a")
    await p.until(t + "a", OVER)
    await asyncio.sleep(1.0)
    await cancelled("11", 2.0)(p, t + "b")


@scenario("cancel A while B blends over it")
async def _(p: Player, t: str) -> None:
    p.play("11", t + "a")
    await p.until(t + "a")
    await asyncio.sleep(1.0)
    p.play("06", t + "b")
    await p.until(t + "b")
    await asyncio.sleep(0.8)
    p.cancel(t + "a")


@scenario("cancel A, over, while B plays")
async def _(p: Player, t: str) -> None:
    p.play("02", t + "a")
    await p.until(t + "a", OVER)
    await asyncio.sleep(0.5)
    p.play("11", t + "b")
    await p.until(t + "b")
    await asyncio.sleep(1.0)
    p.cancel(t + "a")


@scenario("cancel A, over, nothing plays")
async def _(p: Player, t: str) -> None:
    p.play("02", t + "a")
    await p.until(t + "a", OVER)
    await asyncio.sleep(0.7)
    p.cancel(t + "a")


@scenario("cancel twice")
async def _(p: Player, t: str) -> None:
    await cancelled("11", 1.0)(p, t)
    await asyncio.sleep(0.3)
    p.cancel(t + "a")


@scenario("cancel 2 to 16 ms after the request")
async def _(p: Player, t: str) -> None:
    for k in range(8):
        p.play("11", f"{t}{k}")
        await asyncio.sleep(0.002 * (k + 1))
        p.cancel(f"{t}{k}")
        await asyncio.sleep(1.0)


@scenario("cancel B, queued behind A")
async def _(p: Player, t: str) -> None:
    for k in range(3):
        p.play("11", f"{t}{k}a")
        p.play("06", f"{t}{k}b")
        await asyncio.sleep(0.004 * k)
        p.cancel(f"{t}{k}b")
        await asyncio.sleep(1.2)


@scenario("request and cancel sent together")
async def _(p: Player, t: str) -> None:
    for k in range(6):
        p.play("02", f"{t}{k}")
        p.cancel(f"{t}{k}")
        await asyncio.sleep(1.3)


@scenario("cancel A while B is planned")
async def _(p: Player, t: str) -> None:
    for k in range(4):
        p.play("02", f"{t}{k}a")
        await p.until(f"{t}{k}a")
        await asyncio.sleep(0.5)
        p.play("06", f"{t}{k}b")
        await asyncio.sleep(0.004 * k)
        p.cancel(f"{t}{k}a")
        await asyncio.sleep(2.0)


def joined(first: str, after: float, second: str, composition: str, reaction: str = "") -> Scenario:
    async def play(p: Player, t: str) -> None:
        p.play(first, t + "a")
        await p.until(t + "a")
        await asyncio.sleep(after)
        p.play(second, t + "b", composition, reaction)
    return play


SCENARIOS |= {
    "B replaces A": joined("11", 1.5, "06", "replace"),
    "B without a face replaces A with one": joined("07", 1.2, "02", "replace"),
    "a laugh replaces A": joined("11", 1.5, "10", "replace"),
    "a gesture appended": joined("02", 0.5, "04", "append"),
    "HALT": joined("11", 1.0, "04", "replace", "HALT"),
    "OVERLAP": joined("11", 1.0, "04", "replace", "OVERLAP"),
    "HALT after an OVERLAP": joined("11", 1.0, "04", "replace", "halt"),
    "HALT over speech without a gesture": joined("02", 1.0, "04", "replace", "HALT"),
}


@scenario("B and C appended to A")
async def _(p: Player, t: str) -> None:
    await joined("04", 0.5, "06", "append")(p, t)
    await asyncio.sleep(0.2)
    p.play("02", t + "c", "append")


@scenario("cancel B, appended, before its start")
async def _(p: Player, t: str) -> None:
    await joined("04", 0.5, "06", "append")(p, t)
    await asyncio.sleep(0.5)
    p.cancel(t + "b")


@scenario("B appended right after a cancel")
async def _(p: Player, t: str) -> None:
    await cancelled("11", 1.0)(p, t)
    await asyncio.sleep(0.1)
    p.play("02", t + "b", "append")


@scenario("append, nothing plays")
async def _(p: Player, t: str) -> None:
    p.play("02", t + "a", "append")


def over_nothing(request: str) -> Scenario:
    async def play(p: Player, t: str) -> None:
        p.play("04", t + request, "replace", "HALT")
        await asyncio.sleep(4.5)  # 04 is over
        p.play("02", t + "c")
    return play


# Neither core tells about an id with `idle` or `rest`.
SCENARIOS |= {
    "HALT over nothing": over_nothing("b"),
    "HALT over nothing, id with idle": over_nothing("idle"),
    "HALT over nothing, id with rest": over_nothing("rest"),
}


def rows(kept: Kept, side: str, begun: float) -> list[list[str]]:
    """The audio and the feedback of a core."""
    came = []
    for at, kind, headers, body in kept.came:
        if kind == "feedback":
            clock = f"{int(headers['feedback-time']) / 1000:.3f}"
            came.append([f"{at - begun:.4f}", side, headers["feedback-type"], headers["feedback-id"], clock, ""])
        elif kind == "audio":
            request = request_id_of(headers["content-id"])
            sha = hashlib.sha256(body).hexdigest()
            came.append([f"{at - begun:.4f}", side, "audio", request, headers["start at"], sha])
    return came


def arrays(kept: Kept, side: str, begun: float) -> dict[str, np.ndarray]:
    """The body and face frames of a core."""
    made = {}
    for stream in ("bap", "fap"):
        frames = [(at, frame) for at, kind, headers, body in kept.came if kind == stream
                  for frame in parse_frames(stream, body.decode("utf-8"), request_id_of(headers["content-id"]))]
        width = frames[0][1].mask.size if frames else 0
        made |= {f"{side}_{stream}_{name}": array for name, array in {
            "frame": np.array([f.frame for _, f in frames], np.int32),
            "arrival": np.array([at - begun for at, _ in frames], np.float64),
            "request": np.array([f.request_id for _, f in frames], np.str_),
            "mask": np.array([f.mask for _, f in frames], bool).reshape(len(frames), width),
            "values": np.array([f.values for _, f in frames], np.int32).reshape(len(frames), width),
        }.items()}
    return made


def write(folder: Path, player: Player, kept: dict[str, Kept]) -> None:
    folder.mkdir(parents=True)
    begun = player.sent[0][0]
    table = [[f"{at - begun:.4f}", "", event, request, "", more] for at, event, request, more in player.sent]
    frames = {}
    for side, messages in kept.items():
        table += rows(messages, side, begun)
        frames |= arrays(messages, side, begun)
        requests = {request_id_of(headers["content-id"]) for _, kind, headers, _ in messages.came if kind == "bap"}
        for request in requests:
            (folder / f"{side}-{request}.txt").write_text(messages.text(request, "bap"), encoding="utf-8")
    text = "".join("\t".join(row) + "\n" for row in [COLUMNS, *table])
    (folder / "events.tsv").write_text(text, encoding="utf-8")
    np.savez_compressed(folder / "frames.npz", **frames)


async def run(names: list[str], passes: int, out: Path) -> None:
    run_id = f"{int(time.time()) % 1_000_000}"
    async with Recorder() as java, Recorder(topics=SHADOW) as rust:
        player = Player(java, rust)
        for p in range(1, passes + 1):
            for i, name in enumerate(names):
                await player.quiet() if player.sent else await asyncio.sleep(QUIET_S)
                player.sent = []
                for recorder in player.sides.values():
                    recorder.take()
                await SCENARIOS[name](player, f"c{run_id}x{p}x{i}x")
                await player.quiet()
                kept = {side: recorder.take() for side, recorder in player.sides.items()}
                write(out / str(p) / name, player, kept)
                told = {side: sum(kind == "feedback" for _, kind, *_ in each.came) for side, each in kept.items()}
                print(f"pass {p} {name:38} feedback: Java {told['java']}, Rust {told['rust']}", flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--passes", type=int, default=3)
    parser.add_argument("--out", type=Path, required=True, help="a folder that does not exist yet")
    parser.add_argument("--only", nargs="+", metavar="SCENARIO", help="only these scenarios")
    args = parser.parse_args()
    unknown = set(args.only or []) - set(SCENARIOS)
    if unknown:
        parser.error(f"no such scenario: {', '.join(sorted(unknown))}")
    if args.out.exists():
        parser.error(f"{args.out} exists")
    names = [name for name in SCENARIOS if not args.only or name in args.only]
    asyncio.run(run(names, args.passes, args.out))


if __name__ == "__main__":
    sys.exit(main())
