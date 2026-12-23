"""The agent's window end to end: does Godot show and play what Greta says?

    cargo build --release --manifest-path rust/Cargo.toml -p greta-core -p greta-avatar
    GRETA_GODOT=<the program> uv run python rust/crates/greta-avatar/scripts/check_window.py [--port 61613]
    GRETA_GODOT=<the program> uv run python rust/crates/greta-avatar/scripts/check_window.py --minutes 10

It starts a core with the voice of tests/tts, the bridge and a silent window, plays the FML of tests/fml/ and compares
- the frames and sounds that Greta publishes with what a window gets: a second one, read here;
- with that, the bones that Godot holds in every picture (its --log): within 1e-5. A picture for which a frame came too
  late is counted apart: the window is 100 ms behind, and what comes later than that cannot be in it.
With --minutes it repeats the sentences for so long instead, and looks at two other things:
- the window's clock never moves by more than one frame (40 ms) against Greta's, but for the first second. A fault in
  that second shows after some minutes, for the window makes up for it by 6 ms a minute;
- in the last minute each program holds at most 10 % and 2 MB more than in the second one, by the lowest that is seen
  in each (macOS and Linux only). What a program takes goes up and down by more than a small one holds.
Its log takes about 1 MB a second, in a temporary folder.

With --port it takes a Greta that runs already, Java's too, which must have the voice of tests/tts.
The character is Camille; `greta-avatar convert camille` makes her. Exit code 0 when all is well.
"""

from __future__ import annotations

import argparse
import asyncio
import json
import os
import re
import struct
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

import numpy as np
from greta_client import GretaClient, read_fml

REPO = Path(__file__).resolve().parents[4]
FRAME_S = 0.040
SETTLED_S = 1.0
LOOK_EVERY_S = 5.0
MORE_MEMORY, MORE_MB = 1.10, 2.0
APART = 1e-5
BEHIND_S = 0.100  # the window, behind Greta
# From here on a frame may miss its picture: a picture, and the way to the window, take time too.
LATE_S = 0.080
HELLO, POSE, SOUND = 1, 2, 3
BONE = np.dtype([("bone", "<u2"), ("n", "<f4", 10)])  # rotation x y z w, place, size

running: dict[str, subprocess.Popen] = {}
faults: list[str] = []


def expect(good: bool, what: str) -> None:
    print(("ok      " if good else "FAULT   ") + what, flush=True)
    if not good:
        faults.append(what)


def start(name: str, *args: object, **env: str) -> subprocess.Popen:
    program = (
        REPO / "rust/target/release" / (name + (".exe" if os.name == "nt" else ""))
    )
    running[name] = subprocess.Popen(
        [str(program), *map(str, args)],
        cwd=REPO,
        env=os.environ | env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    )
    return running[name]


def until(program: subprocess.Popen, what: str) -> str:
    """The first line with `what`; everything before it is shown if the program ends without."""
    before = []
    for line in program.stdout or ():
        if what in line:
            return line
        before.append(line)
    sys.exit(f"it ended without '{what}':\n{''.join(before)}")


def port_of(line: str) -> int:
    found = re.search(r"ready on \S*?:(\d+)", line)
    return int(found[1]) if found else sys.exit(f"no port in: {line}")


def read_on(program: subprocess.Popen) -> None:
    """So that a program that says much is not held up by a full pipe."""
    threading.Thread(
        target=lambda: [None for _ in program.stdout or ()], daemon=True
    ).start()


def godot(listen: int, log: Path) -> None:
    program = os.environ.get("GRETA_GODOT") or sys.exit(
        "GRETA_GODOT must name Godot 4.8"
    )
    engine = ["--audio-driver", "Dummy", "--max-fps", "60", "--resolution", "320x240"]
    ours = ["--port", str(listen), "--log", str(log)]
    with open(log.with_suffix(".txt"), "w") as out:
        args = [program, *engine, "--path", str(REPO / "renderer/godot"), "--", *ours]
        running["godot"] = subprocess.Popen(args, stdout=out, stderr=out)


class Window:
    """What a window gets."""

    def __init__(self) -> None:
        self.bones = 0
        self.poses: tuple[list, list] = ([], [])  # body, face: (number, bones)
        self.arrived: list[tuple[int, float]] = []  # of both: number, when
        self.sounds: dict[str, tuple[float, bytes]] = {}

    async def read(self, port: int) -> None:
        stream, _ = await asyncio.open_connection("127.0.0.1", port)
        while True:
            try:
                (size,) = struct.unpack("<I", await stream.readexactly(4))
                message = await stream.readexactly(size)
            except (asyncio.IncompleteReadError, ConnectionError):
                return
            if message[0] == HELLO:
                self.bones = len(json.loads(message[1:])["bones"])
            elif message[0] == POSE:
                part, number, count = struct.unpack_from("<BiH", message, 1)
                self.poses[part].append(
                    (number, np.frombuffer(message, BONE, count, 8))
                )
                if number >= 0:
                    self.arrived.append((number, time.monotonic()))
            elif message[0] == SOUND:
                (n,) = struct.unpack_from("<I", message, 1)
                head = json.loads(message[5 : 5 + n])
                self.sounds[head["request"]] = (head["start"], message[5 + n :])

    def missed(self) -> list[tuple[float, float]]:
        """From where to where, in frames, the pictures had to do without a frame that came late."""
        ways = [(number, at - number * FRAME_S) for number, at in self.arrived]
        fastest = min(way for _, way in ways)
        late = [(n, way - fastest) for n, way in ways if way - fastest > LATE_S]
        return [(n - 1, n + 1 + (by - BEHIND_S) / FRAME_S) for n, by in late]


def between(one: np.ndarray, two: np.ndarray, way: float) -> np.ndarray:
    """`way` from the bones `one` to `two`: rotations the short way round, places and sizes in a line."""
    one, two = one.astype(float), two.astype(float)
    cos = (one[:, :4] * two[:, :4]).sum(1)
    angle = np.arccos(np.clip(np.abs(cos), 0, 1))
    sin = np.sin(angle)
    small = sin < 1e-6
    sin[small] = 1
    a = np.where(small, 1 - way, np.sin((1 - way) * angle) / sin)[:, None]
    b = (
        np.where(small, way, np.sin(way * angle) / sin)[:, None]
        * np.where(cos < 0, -1, 1)[:, None]
    )
    return np.hstack(
        [a * one[:, :4] + b * two[:, :4], one[:, 4:] + (two[:, 4:] - one[:, 4:]) * way]
    )


def told(
    poses: list, numbers: np.ndarray, frame: float
) -> tuple[np.ndarray, np.ndarray]:
    """What a window must hold at `frame`, which may lie between two: the newest pose, and on the way to the next one
    during the last frame before it."""
    i = max(int(np.searchsorted(numbers, frame, "right")) - 1, 0)
    bones, pose = poses[i][1]["bone"], poses[i][1]["n"]
    if i + 1 < len(poses) and frame >= numbers[i] and frame > numbers[i + 1] - 1:
        return bones, between(pose, poses[i + 1][1]["n"], frame - (numbers[i + 1] - 1))
    return bones, pose


def lines(log: Path):
    with open(log) as file:
        for line in file:
            if line.endswith("}\n"):  # the last one may be cut
                yield json.loads(line)


def check_pictures(window: Window, log: Path) -> None:
    tracks = [
        (poses, np.array([number for number, _ in poses])) for poses in window.poses
    ]
    missed = window.missed()
    pictures = wrong = without = 0
    most = 0.0
    for line in lines(log):
        held = np.array(line["bones"])
        apart = 0.0
        for poses, numbers in tracks:
            bones, want = told(poses, numbers, line["time"] / FRAME_S)
            have = held[bones]
            # A rotation and its negative are the same.
            sign = np.where((have[:, :4] * want[:, :4]).sum(1) < 0, -1, 1)[:, None]
            have = np.hstack([have[:, :4] * sign, have[:, 4:]])
            apart = max(apart, float(np.abs(have - want).max()))
        pictures += 1
        frame = line["time"] / FRAME_S
        if apart > APART and any(begin <= frame <= end for begin, end in missed):
            without += 1
            continue
        wrong += apart > APART
        most = max(most, apart)
    expect(
        pictures > 0 and not wrong,
        f"Godot: {pictures} pictures, {wrong} not as told; at most {most:.1e} apart",
    )

    if missed:
        late = f"{len(missed)} frames came more than {LATE_S * 1000:.0f} ms late"
        print(f"        {late}, {without} pictures had to do without them")


async def play_each(
    core: int, listen: int, bridge: subprocess.Popen, log: Path
) -> None:
    window = Window()
    # asyncio itself does not hold on to a task.
    reader = asyncio.create_task(window.read(listen))
    await asyncio.to_thread(until, bridge, "a window has connected")
    godot(listen, log)
    await asyncio.to_thread(until, bridge, "a window has connected")
    read_on(bridge)
    sent: dict[str, list[int]] = {"bap": [], "fap": []}
    spoken = {}
    async with GretaClient(port=core, queue_size=100_000) as greta:

        async def frames() -> None:
            async for frame in greta.frames():
                sent[frame.kind].append(frame.frame)

        async def audio() -> None:
            async for sound in greta.audio():
                spoken[sound.request_id] = sound

        listeners = [asyncio.create_task(frames()), asyncio.create_task(audio())]
        await asyncio.sleep(0.5)
        for path in sorted((REPO / "tests/fml").glob("*.xml")):
            await greta.wait(await greta.speak(read_fml(path)), 60)
        await asyncio.sleep(1)
        for listener in [*listeners, reader]:
            listener.cancel()
    for part, kind in enumerate(sent):
        got = [number for number, _ in window.poses[part] if number >= 0]
        # A Greta that ran before has shown a face already: the window begins with that one.
        first = sent[kind][0] if sent[kind] else 0
        got = [number for number in got if number >= first]
        expect(
            sent[kind] == got,
            f"{kind}: {len(sent[kind])} frames sent, {len(got)} at a window, in the same order",
        )
    whole = 0
    for request, sound in spoken.items():
        pcm = (
            np.frombuffer(sound.pcm, ">i2" if sound.big_endian else "<i2")
            .astype("<i2")
            .tobytes()
        )
        whole += window.sounds.get(request) == (sound.start, pcm)
    expect(
        len(spoken) == whole > 0,
        f"sound: {len(spoken)} sent, {whole} at a window, whole and with the same start",
    )
    running["godot"].kill()
    running["godot"].wait()
    check_pictures(window, log)


def memory(program: subprocess.Popen) -> float:
    """In MB; what the system has compressed counts, as RSS does not on macOS."""
    if sys.platform == "darwin":
        out = subprocess.run(
            ["footprint", "-p", str(program.pid)],
            check=False,
            capture_output=True,
            text=True,
        ).stdout
        found = re.search(r"Footprint: ([0-9.]+) (KB|MB|GB)", out)
        return (
            float(found[1]) * {"KB": 1 / 1024, "MB": 1, "GB": 1024}[found[2]]
            if found
            else 0.0
        )
    if sys.platform == "linux":
        found = re.search(
            r"VmRSS:\s+(\d+)", Path(f"/proc/{program.pid}/status").read_text()
        )
        return int(found[1]) / 1024 if found else 0.0
    return 0.0


async def play_long(
    core: int, listen: int, bridge: subprocess.Popen, log: Path, minutes: float
) -> None:
    godot(listen, log)
    await asyncio.to_thread(until, bridge, "a window has connected")
    read_on(bridge)
    fml = [read_fml(path) for path in sorted((REPO / "tests/fml").glob("*.xml"))]
    begun, looks, said = time.monotonic(), [], 0
    async with GretaClient(port=core) as greta:
        while (now := time.monotonic() - begun) < minutes * 60:
            if not looks or now - looks[-1][0] >= LOOK_EVERY_S:
                looks.append(
                    (now, {name: memory(program) for name, program in running.items()})
                )
            await greta.wait(await greta.speak(fml[said % len(fml)]), 60)
            said += 1
    for name, program in running.items():
        expect(program.poll() is None, f"{name} still runs after {said} sentences")
    running["godot"].kill()
    running["godot"].wait()

    clock = [(line["now"], line["now"] - line["time"]) for line in lines(log)]
    settled = [
        difference for now, difference in clock if now - clock[0][0] >= SETTLED_S
    ]
    most = max(settled) - min(settled)
    expect(
        most <= FRAME_S,
        f"clocks: at most {most * 1000:.0f} ms apart in {len(clock)} pictures",
    )
    for name in running:
        early = [held[name] for now, held in looks if 60 <= now < 120]
        late = [held[name] for now, held in looks if now >= minutes * 60 - 60]
        if minutes < 3 or not any(early):
            continue
        before, after = min(early), min(late)
        expect(
            after <= before * MORE_MEMORY + MORE_MB,
            f"memory of {name}: {before:.1f} MB in the second minute, "
            f"{after:.1f} MB in the last",
        )


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Does Godot show and play what Greta says?"
    )
    parser.add_argument(
        "--port", type=int, help="of a Greta that runs already; else a core is started"
    )
    parser.add_argument(
        "--minutes", type=float, help="sentences for so long: clock and memory"
    )
    options = parser.parse_args()
    port = options.port
    with tempfile.TemporaryDirectory() as folder:
        log = Path(folder) / "godot.jsonl"
        try:
            if port is None:
                character = "Common/Data/characters/Camille_deterministic.ini"
                core = start(
                    "greta-core",
                    "--port",
                    0,
                    "--character",
                    character,
                    GRETA_TTS_REPLAY="tests/tts",
                )
                port = port_of(until(core, "ready on"))
                read_on(core)
            bridge = start(
                "greta-avatar", "--port", port, "--listen", 0, "--character", "camille"
            )
            listen = port_of(until(bridge, "ready on"))
            until(bridge, "the core is there")
            if options.minutes:
                asyncio.run(play_long(port, listen, bridge, log, options.minutes))
            else:
                asyncio.run(play_each(port, listen, bridge, log))
        finally:
            for program in running.values():
                program.kill()
                program.wait()
        said = log.with_suffix(".txt").read_text()
        expect(
            "ERROR" not in said,
            "Godot reports no error" if "ERROR" not in said else f"Godot says:\n{said}",
        )
    return 1 if faults else 0


if __name__ == "__main__":
    sys.exit(main())
