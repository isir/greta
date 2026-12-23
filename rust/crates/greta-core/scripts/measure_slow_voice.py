"""What a slow voice holds up in greta-core.

    uv run python rust/crates/greta-core/scripts/measure_slow_voice.py [--core rust/target/release/greta-core]
                                                                       [--seconds 3] [--rounds 5]

Starts the core on a free port, with a speech worker that takes --seconds for each recorded sentence of tests/tts: the
Python worker of Greta, made to wait. Each round plays one request, sends a second one as soon as the first starts, and
cancels the first in the middle of the second one's sentence. Prints, over all rounds,
- the face and body frames of the first request that are missing, and how late the others came: the frame's delay
  against its number, less the median delay;
- how long after the cancel `stopped` came for the first request and `dead` for the second.
Exit code 1 if a frame is missing or more than a frame late, or an answer takes more than 100 ms. Needs a Unix shell.
"""
from __future__ import annotations

import argparse
import asyncio
import os
import re
import runpy
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import numpy as np

from capture_stage2 import REPO, Kept, Recorder
from greta_client import read_fml

FRAME_S = 0.040
ANSWER_S = 0.100
WORKER = REPO / "bin" / "Common" / "Data" / "AzureTTS" / "azuretts_server.py"
SPOKEN = "SLOW_VOICE_SECONDS"


def worker() -> None:
    """Greta's Python worker, each recording late."""
    server = runpy.run_path(str(WORKER))
    replay = server["replay_entry"]

    def late(*args):
        time.sleep(float(os.environ[SPOKEN]))
        return replay(*args)

    server["main"].__globals__["replay_entry"] = late
    server["main"]()


def start(core: Path, seconds: float, folder: Path) -> tuple[subprocess.Popen, int]:
    """The core, and its port."""
    script = folder / "slow-voice"
    script.write_text(f'#!/bin/sh\nexec "{sys.executable}" "{Path(__file__).resolve()}" --worker\n')
    script.chmod(0o755)
    env = os.environ | {"GRETA_TTS_WORKER": str(script), "GRETA_TTS_REPLAY": "tests/tts", SPOKEN: str(seconds)}
    process = subprocess.Popen([core, "--greta", REPO, "--port", "0"], env=env, stdout=subprocess.PIPE, text=True)
    for line in process.stdout:
        if ready := re.match(r"greta-core ready on \S+:(\d+): ", line):
            return process, int(ready[1])
    sys.exit("the core did not start")


async def told(client: Recorder, request: str, kind: str) -> float:
    """When this feedback of a request came."""
    async with asyncio.timeout(20):
        while True:
            for at, _, headers, _ in Kept(list(client.came)).of(request, "feedback"):
                if headers["feedback-type"] == kind:
                    return at
            await asyncio.sleep(0.005)


async def measure(port: int, seconds: float, rounds: int) -> bool:
    first, second = (read_fml(REPO / "tests" / "fml" / f"{name}.xml") for name in ("11-phrase-longue", "01-salutation"))
    missing, late, answers = {"fap": 0, "bap": 0}, {"fap": [], "bap": []}, []
    async with Recorder(port=port) as client:
        for _ in range(rounds):
            playing = await client.speak(first)
            await told(client, playing, "start")
            waiting = await client.speak(second)
            await asyncio.sleep(seconds * 0.6)
            asked = time.monotonic()
            await client.stop(playing)
            stopped, dead = await told(client, playing, "stopped"), await told(client, waiting, "dead")
            answers.append((stopped - asked, dead - asked))
            await asyncio.sleep(1.0)
            kept = client.take()
            for kind in late:
                arrays = kept.arrays(playing, kind)
                before = arrays["arrival"] < asked
                frames, delays = arrays["frame"][before], arrays["arrival"][before] - arrays["frame"][before] * FRAME_S
                missing[kind] += int(frames.max() - frames.min() + 1 - len(set(frames)))
                late[kind].extend(delays - np.median(delays))
    good = True
    for kind, name in (("fap", "face"), ("bap", "body")):
        ms = np.array(late[kind]) * 1000
        print(f"{name}: {len(ms)} frames, {missing[kind]} missing; late by {np.percentile(ms, 99):.1f} ms (99 %), "
              f"{ms.max():.1f} ms at most")
        good &= not missing[kind] and ms.max() <= FRAME_S * 1000
    for name, values in zip(("stopped", "dead"), zip(*answers)):
        print(f"{name} after {np.median(values) * 1000:.1f} ms, {max(values) * 1000:.1f} ms at most ({rounds} cancels)")
        good &= max(values) <= ANSWER_S
    return good


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--core", type=Path, default=REPO / "rust" / "target" / "release" / "greta-core")
    parser.add_argument("--seconds", type=float, default=3.0)
    parser.add_argument("--rounds", type=int, default=5)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        process, port = start(args.core, args.seconds, Path(folder))
        try:
            return 0 if asyncio.run(measure(port, args.seconds, args.rounds)) else 1
        finally:
            process.send_signal(signal.SIGTERM)
            process.wait(10)


if __name__ == "__main__":
    if sys.argv[1:] == ["--worker"]:
        worker()
    else:
        sys.exit(main())
