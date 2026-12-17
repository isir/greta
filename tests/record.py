"""Record reference captures of tests/fml/*.xml into tests/golden/<name>/.

Greta must run `minimal-headless-activemq` (Windows). References are never regenerated
automatically: only by hand, with the reason written in the commit message.

uv run python tests/record.py                 every FML
uv run python tests/record.py 03 emotion      only names containing "03" or "emotion"
uv run python tests/record.py --out DIR       somewhere else (e.g. to study variability)
uv run python tests/record.py 07 --variant short
    a variant in tests/golden/<name>/short/, for an FML where the Behavior Planner randomly
    picks between several behaviours: replays the FML until a capture matches none of the
    existing references (at most --tries times), and saves only that one
"""
from __future__ import annotations

import argparse
import asyncio
import datetime
import platform
import subprocess
from pathlib import Path

from greta_client import GretaClient, read_fml

from reference import capture, compare, load, load_tolerances, references, save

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


def matched_reference(cap, path: Path, golden: Path) -> Path | None:
    tol = load_tolerances(HERE / "tolerances.toml", path.stem)
    return next((ref for ref in references(golden) if not compare(load(ref), cap, tol)), None)


def summary(cap) -> str:
    counts = {k: len(s.frame) for k, s in cap.streams.items()}
    return f"{cap.end:8} audio={cap.audio_duration:5.2f}s {counts}"


async def record_variant(greta: GretaClient, path: Path, golden: Path, args: argparse.Namespace, meta: dict) -> None:
    if not golden.is_dir():
        print(f"{path.stem:24} no main reference yet: record it first, without --variant")
        return
    fml = read_fml(path)
    for attempt in range(1, args.tries + 1):
        cap = await capture(greta, fml)
        await asyncio.sleep(PAUSE_S)
        if "<speech" in fml and cap.audio_duration == 0:
            print(f"{path.stem:24} {summary(cap)} no audio (TTS failed? see Greta's log), stopping")
            return
        ref = matched_reference(cap, path, golden)
        if ref is None:
            save(cap, golden / args.variant, {**meta, "fml": path.name, "variant": args.variant})
            print(f"{path.stem:24} {summary(cap)} saved as variant {args.variant!r} (attempt {attempt})")
            return
        print(f"{path.stem:24} {summary(cap)} matches {ref.relative_to(HERE).as_posix()}, not saved")
    print(f"{path.stem:24} no new variant in {args.tries} attempts")


async def main(args: argparse.Namespace) -> None:
    files = select(args.files)
    meta = {"greta_commit": git_commit(), "config": CONFIG, "tts": "AzureTTS",
            "date": datetime.datetime.now().isoformat(timespec="seconds"), "machine": platform.node(),
            "os": platform.platform()}
    async with GretaClient() as greta:
        for path in files:
            if args.variant:
                await record_variant(greta, path, args.out / path.stem, args, meta)
                continue
            fml = read_fml(path)
            cap = await capture(greta, fml)
            await asyncio.sleep(PAUSE_S)
            if "<speech" in fml and cap.audio_duration == 0:
                print(f"{path.stem:24} {summary(cap)} NOT SAVED: no audio (TTS failed? see Greta's log)")
                continue
            save(cap, args.out / path.stem, {**meta, "fml": path.name})
            print(f"{path.stem:24} {summary(cap)}")


def cli() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("files", nargs="*", help="words matched against names in tests/fml/")
    parser.add_argument("--out", type=Path, default=HERE / "golden")
    parser.add_argument("--variant", help="record a variant under this name (see above)")
    parser.add_argument("--tries", type=int, default=10, help="attempts per FML with --variant")
    args = parser.parse_args()
    if args.variant and not args.files:
        parser.error("--variant needs the FML to record (e.g. 07)")
    asyncio.run(main(args))


if __name__ == "__main__":
    cli()
