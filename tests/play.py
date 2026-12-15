"""Play FML files on a running Greta, one at a time, to watch them (e.g. in Unity).

Greta must run a config with the ActiveMQ receiver:
    run minimal-visual-activemq      (Unity in Play mode)
    run minimal-headless-activemq    (no rendering)

uv run python tests/play.py                  every file in tests/fml/
uv run python tests/play.py emotion 15       only names containing "emotion" or "15"
uv run python tests/play.py --auto           no pause between files

Between files: Enter = next, r = replay, p = previous, <number> = that file, q = quit.
Ctrl+C while Camille speaks stops her.
"""
from __future__ import annotations

import argparse
import asyncio
import re
from pathlib import Path

from greta_client import GretaClient, read_fml

FML_DIR = Path(__file__).resolve().parent / "fml"


def spoken_text(fml: str) -> str:
    speech = " ".join(re.findall(r"<speech\b.*?</speech>", fml, re.S))
    speech = re.sub(r"<description\b.*?</description>", " ", speech, flags=re.S)
    text = re.sub(r"<[^>]+>", " ", speech)
    text = " ".join(text.split())
    if text:
        return text
    tags = sorted(set(re.findall(r"<(laugh|gaze|emotion|deictic|beat|iconic|performative)\b", fml)))
    return "(no speech: " + ", ".join(tags) + ")" if tags else "(no speech)"


def intentions(fml: str) -> str:
    found = []
    for tag, attrs in re.findall(r"<(emotion|deictic|beat|iconic|performative|gaze|laugh)\b([^>]*)>", fml):
        typ = re.search(r'\b(?:type|offsetDirection)="([^"]*)"', attrs)
        found.append(f"{tag}={typ.group(1)}" if typ else tag)
    return ", ".join(found)


def select(filters: list[str]) -> list[Path]:
    files = sorted(FML_DIR.glob("*.xml"))
    paths = [Path(f) for f in filters if Path(f).is_file()]
    words = [f for f in filters if not Path(f).is_file()]
    if words:
        paths += [p for p in files if any(w in p.name for w in words)]
    return paths if filters else files


async def play_one(greta: GretaClient, path: Path, timeout: float) -> None:
    fml = read_fml(path)
    print(f"\n>>> {path.name}")
    print(f"    {spoken_text(fml)}")
    if intentions(fml):
        print(f"    [{intentions(fml)}]")
    rid = await greta.speak(fml)
    try:
        event = await greta.wait(rid, timeout=timeout)
        print(f"    {event.type}")
    except asyncio.TimeoutError:
        print(f"    no end after {timeout:.0f} s")
    except asyncio.CancelledError:
        await greta.stop(rid)
        print("    stopped")
        raise


async def main(args: argparse.Namespace) -> None:
    files = select(args.files)
    if not files:
        raise SystemExit(f"no FML matches {args.files}")
    for i, p in enumerate(files, 1):
        print(f"{i:3}  {p.name}")

    async with GretaClient(args.host, args.port) as greta:
        i = 0
        while 0 <= i < len(files):
            await play_one(greta, files[i], args.timeout)
            if args.auto:
                await asyncio.sleep(args.pause)
                i += 1
                continue
            answer = (await asyncio.to_thread(input, "    [Enter] next, r replay, p previous, <n>, q quit: ")).strip().lower()
            if answer == "q":
                break
            if answer == "r":
                continue
            if answer == "p":
                i = max(0, i - 1)
            elif answer.isdigit():
                i = min(max(int(answer) - 1, 0), len(files) - 1)
            else:
                i += 1


def cli() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("files", nargs="*", help="FML files, or words matched against names in tests/fml/")
    parser.add_argument("--auto", action="store_true", help="play everything without waiting for Enter")
    parser.add_argument("--pause", type=float, default=1.5, help="seconds between files with --auto")
    parser.add_argument("--timeout", type=float, default=60.0)
    parser.add_argument("--host", default="localhost")
    parser.add_argument("--port", type=int, default=61613)
    try:
        asyncio.run(main(parser.parse_args()))
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    cli()
