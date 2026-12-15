"""Wait until Greta answers an FML with audio: used by the CI before the reference tests.

The broker port opens before every module is ready, so the port alone is not enough:
this sends tests/fml/01-salutation.xml until the request ends with audio.

uv run python tests/wait_greta.py [--timeout 300]
Exit code 0 when Greta is ready, 1 otherwise.
"""
from __future__ import annotations

import argparse
import asyncio
import socket
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from greta_client import GretaClient, read_fml  # noqa: E402

from reference import capture  # noqa: E402

FML = HERE / "fml" / "01-salutation.xml"


def port_open(host: str, port: int) -> bool:
    try:
        with socket.create_connection((host, port), timeout=1):
            return True
    except OSError:
        return False


async def try_once(fml: str):
    async with GretaClient() as greta:
        return await capture(greta, fml, timeout=60.0)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--timeout", type=float, default=300.0, help="seconds")
    args = parser.parse_args()
    start = time.monotonic()
    deadline = start + args.timeout

    while not port_open("localhost", 61613):
        if time.monotonic() > deadline:
            print(f"Greta's broker (port 61613) did not open in {args.timeout:.0f} s")
            return 1
        time.sleep(2)
    print(f"broker up after {time.monotonic() - start:.0f} s")

    fml = read_fml(FML)
    while time.monotonic() < deadline:
        try:
            cap = asyncio.run(try_once(fml))
        except Exception as exc:  # broker accepting connections but not ready yet
            print(f"not ready: {exc!r}")
            time.sleep(5)
            continue
        if cap.end == "end" and cap.audio_duration > 0:
            print(f"Greta ready after {time.monotonic() - start:.0f} s (audio {cap.audio_duration:.2f} s)")
            time.sleep(2)  # let Greta return to rest before the first test
            return 0
        print(f"not ready: request ended with {cap.end!r}, audio {cap.audio_duration:.2f} s")
        time.sleep(5)
    print(f"Greta did not answer with audio in {args.timeout:.0f} s")
    return 1


if __name__ == "__main__":
    sys.exit(main())
