"""Capture the body frames of both cores for the same requests, for check_stage2.py.

    GRETA_TTS_REPLAY=tests/tts rust/target/debug/greta-launcher --wait minimal-headless-activemq &
    GRETA_TTS_REPLAY=tests/tts rust/target/release/greta-core --shadow &
    uv run python rust/crates/greta-core/scripts/capture_stage2.py --passes 5 --out <folder>

Plays every tests/fml/*.xml (or those of --fml, or the files of another --folder), in name order, --passes times, with
the pauses of tests/test_reference.py. Each request goes to both cores: Greta answers on its own topics, greta-core on
the greta.shadow. ones. <folder>/<pass>/<fml>/ gets
- the Rust core's answer as tests/reference.py captures it (the format of tests/golden/);
- both.npz: for each core the body frames as they came (absolute number, mask, values, arrival in seconds on this
  program's clock), and on the core's own clock the start of its audio (nan without audio) and its end feedback;
- java.txt and rust.txt: each core's frames again, as text for tests/live_draws.rs: the start of the audio, then the
  messages.
"""
from __future__ import annotations

import argparse
import asyncio
import sys
import time
from pathlib import Path

import numpy as np

REPO = Path(__file__).resolve().parents[4]
sys.path[:0] = [str(REPO / "tests"), str(REPO / "clients" / "python")]
from greta_client import GretaClient, read_fml  # noqa: E402
from greta_client.client import DEFAULT_TOPICS  # noqa: E402
from greta_client.messages import parse_audio, parse_feedback, parse_frames, request_id_of  # noqa: E402

from reference import Capture, capture, save  # noqa: E402

PAUSE_S = 1.5  # tests/test_reference.py
JAVA_LATE_S = 15.0  # longer than any request of the repository lasts
OUTPUTS = ("fap", "bap", "audio", "feedback")
SHADOW = {kind: f"greta.shadow.{DEFAULT_TOPICS[kind]}" for kind in OUTPUTS}  # greta_bus::messages::Topics::shadow
Message = tuple[float, str, dict, bytes]  # when it came, kind, headers, body


class Kept:
    """What a core sent, each message with its time."""

    def __init__(self, came: list[Message]) -> None:
        self.came = came

    def of(self, request_id: str, kind: str) -> list[Message]:
        """The messages of a kind for a request."""
        return [message for message in self.came if message[1] == kind and request_id_of(
            message[2].get("content-id", message[2].get("feedback-id", ""))) == request_id]

    def arrays(self, request_id: str, kind: str) -> dict[str, np.ndarray]:
        """Its frames of a kind, with the start of its audio and its end."""
        frames = [(at, frame) for at, _, _, body in self.of(request_id, kind)
                  for frame in parse_frames(kind, body.decode("utf-8"), request_id)]
        starts = [parse_audio(headers, body).start for _, _, headers, body in self.of(request_id, "audio")]
        ends = [event.t for event in (parse_feedback(headers) for _, _, headers, _ in self.of(request_id, "feedback"))
                if event.type != "start"]
        width = frames[0][1].mask.size if frames else 0
        return {
            "arrival": np.array([at for at, _ in frames], np.float64),
            "frame": np.array([f.frame for _, f in frames], np.int32),
            "mask": np.array([f.mask for _, f in frames], bool).reshape(len(frames), width),
            "values": np.array([f.values for _, f in frames], np.int32).reshape(len(frames), width),
            "start": np.array(min(starts, default=np.nan)),
            "end": np.array(min(ends, default=np.nan)),
        }

    def text(self, request_id: str, kind: str) -> str:
        """Its messages of a kind, one after the other."""
        return "".join(body.decode("utf-8") for _, _, _, body in self.of(request_id, kind))


class Recorder(GretaClient):
    """A client that also keeps every message of the frames, the audio and the feedback, with its time."""

    def __init__(self, **kwargs) -> None:
        super().__init__(**kwargs)
        self.came: list[Message] = []
        self.last = ""

    def _from_thread(self, fn, *args) -> None:
        now = time.monotonic()  # on the thread that reads the socket
        if fn == self._handle:
            kind = self._kind_by_dest.get(args[0].get("destination", ""), "")
            if kind in OUTPUTS:
                self.came.append((now, kind, *args))
        super()._from_thread(fn, *args)

    async def speak(self, fml: str, request_id: str | None = None) -> str:
        self.last = await super().speak(fml, request_id)
        return self.last

    async def ended(self, request_id: str, limit: float = JAVA_LATE_S) -> bool:
        """Whether a request that another client sent ends, within `limit` seconds."""
        for _ in range(round(limit / 0.02)):
            told = [parse_feedback(headers).type for _, _, headers, _ in Kept(list(self.came)).of(request_id, "feedback")]
            if set(told) - {"start"}:
                return True
            await asyncio.sleep(0.02)
        return False

    def take(self) -> Kept:
        """What came since the last call."""
        # The list changes hands in one step: the other thread goes on adding.
        kept, self.came = Kept(self.came), []
        return kept


def write(folder: Path, fml: Path, answer: Capture, sides: dict[str, Kept], request_id: str, kind: str) -> list[int]:
    """Writes the files of a request; how many frames each side has."""
    save(answer, folder, {"fml": fml.name})
    arrays = {side: kept.arrays(request_id, kind) for side, kept in sides.items()}
    np.savez_compressed(folder / "both.npz", **{f"{side}_{name}": array for side, each in arrays.items()
                                                for name, array in each.items()})
    for side, kept in sides.items():
        text = f"{arrays[side]['start']}\n{kept.text(request_id, kind)}"
        (folder / f"{side}.txt").write_text(text, encoding="utf-8")
    return [len(each["frame"]) for each in arrays.values()]


async def run(files: list[Path], passes: int, out: Path) -> None:
    async with Recorder() as java, Recorder(topics=SHADOW) as rust:
        for p in range(1, passes + 1):
            for path in files:
                answer = await capture(rust, read_fml(path))
                await java.ended(rust.last)
                await asyncio.sleep(PAUSE_S)
                sides = {"java": java.take(), "rust": rust.take()}
                counts = write(out / str(p) / path.stem, path, answer, sides, rust.last, "bap")
                print(f"pass {p} {path.stem:24} {answer.end:8} body frames (Java, Rust): {counts}", flush=True)


def arguments(doc: str) -> tuple[list[Path], int, Path]:
    """The FML files, the number of passes and the folder to write."""
    parser = argparse.ArgumentParser(description=doc, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--passes", type=int, default=5)
    parser.add_argument("--out", type=Path, required=True, help="a folder that does not exist yet")
    parser.add_argument("--folder", type=Path, default=REPO / "tests" / "fml", help="the FML files (tests/fml)")
    parser.add_argument("--fml", nargs="+", metavar="NAME", help="only these files of the folder (without .xml)")
    args = parser.parse_args()
    files = sorted(args.folder.glob("*.xml"))
    if not files:
        parser.error(f"no FML in {args.folder}")
    if args.fml:
        unknown = set(args.fml) - {path.stem for path in files}
        if unknown:
            parser.error(f"not in {args.folder}: {', '.join(sorted(unknown))}")
        files = [path for path in files if path.stem in args.fml]
    if args.out.exists():
        parser.error(f"{args.out} exists")
    return files, args.passes, args.out


if __name__ == "__main__":
    asyncio.run(run(*arguments(__doc__)))
