"""Record reference captures of tests/fml/*.xml into tests/golden/<name>/.

Greta must run `minimal-headless-activemq` (Windows). References are never regenerated
automatically: only by hand, with the reason written in the commit message.

uv run python tests/record.py                 every FML
uv run python tests/record.py 03 emotion      only names containing "03" or "emotion"
uv run python tests/record.py --out DIR       somewhere else (e.g. to study variability)
"""
from __future__ import annotations

import argparse
import asyncio
import datetime
import platform
import subprocess
from pathlib import Path

from greta_client import GretaClient, read_fml

from reference import capture, save

HERE = Path(__file__).resolve().parent
CONFIG = "minimal-headless-activemq"
PAUSE_S = 1.5  # let Greta return to rest between files


def git_commit() -> str:
    try:
        out = subprocess.run(["git", "rev-parse", "HEAD"], cwd=HERE, capture_output=True, text=True, check=True)
        dirty = subprocess.run(["git", "status", "--porcelain", "--untracked-files=no"], cwd=HERE,
                               capture_output=True, text=True).stdout.strip()
        return out.stdout.strip() + ("+dirty" if dirty else "")
    except (OSError, subprocess.CalledProcessError):
        return "unknown"


def select(words: list[str]) -> list[Path]:
    files = sorted((HERE / "fml").glob("*.xml"))
    return [p for p in files if not words or any(w in p.name for w in words)]


async def main(args: argparse.Namespace) -> None:
    files = select(args.files)
    meta = {"greta_commit": git_commit(), "config": CONFIG, "tts": "AzureTTS",
            "date": datetime.datetime.now().isoformat(timespec="seconds"), "machine": platform.node(),
            "os": platform.platform()}
    async with GretaClient() as greta:
        for path in files:
            cap = await capture(greta, read_fml(path))
            save(cap, args.out / path.stem, {**meta, "fml": path.name})
            counts = {k: len(s.frame) for k, s in cap.streams.items()}
            print(f"{path.stem:24} {cap.end:8} audio={cap.audio_duration:5.2f}s {counts}")
            await asyncio.sleep(PAUSE_S)


def cli() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("files", nargs="*", help="words matched against names in tests/fml/")
    parser.add_argument("--out", type=Path, default=HERE / "golden")
    asyncio.run(main(parser.parse_args()))


if __name__ == "__main__":
    cli()
