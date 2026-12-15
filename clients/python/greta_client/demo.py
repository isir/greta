"""Make Greta speak an FML and print what comes back.

uv run python -m greta_client.demo [file.xml] [--stop-after S] [--wav out.wav]
"""
from __future__ import annotations

import argparse
import asyncio
import time
from collections import Counter
from pathlib import Path

from . import GretaClient, read_fml

DEFAULT_FML = Path(__file__).resolve().parents[3] / "bin" / "Examples" / "DemoEN" / "1-Welcome.xml"


async def main(args: argparse.Namespace) -> None:
    fml = read_fml(args.fml)
    t0 = time.monotonic()

    def log(msg: str) -> None:
        print(f"{time.monotonic() - t0:7.3f} s  {msg}", flush=True)

    async with GretaClient(args.host, args.port) as greta:
        greta.on_speech_start(lambda e: log(f"speech start  {e.request_id}  (Greta t={e.t:.2f} s)"))
        greta.on_speech_end(lambda e: log(f"speech {e.type:<6} {e.request_id}  (Greta t={e.t:.2f} s)"))
        counts: Counter[str] = Counter()

        async def collect_frames() -> None:
            async for f in greta.frames():
                if not counts[f.kind]:
                    log(f"first {f.kind.upper()} frame #{f.frame}, {int(f.mask.sum())} active parameters")
                counts[f.kind] += 1

        async def collect_audio() -> None:
            async for a in greta.audio():
                log(f"audio {a.duration:.2f} s, {a.sample_rate} Hz, starts at Greta t={a.start:.2f} s")
                if args.wav:
                    Path(args.wav).write_bytes(a.wav_bytes())
                    log(f"audio written to {args.wav}")

        tasks = [asyncio.create_task(collect_frames()), asyncio.create_task(collect_audio())]
        rid = await greta.speak(fml)
        log(f"FML sent  {rid}")
        if args.stop_after is not None:
            await asyncio.sleep(args.stop_after)
            log(f"stop {await greta.stop()}")
        try:
            event = await greta.wait(rid, timeout=args.timeout)
            log(f"done: {event.type}")
        except asyncio.TimeoutError:
            log(f"no end after {args.timeout} s (TTS hanging?)")
        await asyncio.sleep(0.5)
        for t in tasks:
            t.cancel()
        log(f"frames received: {dict(counts)}")
        if any(greta.dropped.values()):
            log(f"dropped (reader too slow): {greta.dropped}")


def cli() -> None:
    p = argparse.ArgumentParser(prog="greta_client.demo")
    p.add_argument("fml", nargs="?", default=DEFAULT_FML, type=Path)
    p.add_argument("--host", default="localhost")
    p.add_argument("--port", type=int, default=61613)
    p.add_argument("--stop-after", type=float, help="cancel after this many seconds")
    p.add_argument("--timeout", type=float, default=30.0)
    p.add_argument("--wav", type=Path, help="write the received audio there")
    asyncio.run(main(p.parse_args()))


if __name__ == "__main__":
    cli()
