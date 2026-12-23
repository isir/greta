"""Capture the frames, the audio and the feedback of both cores for the same requests, for the checks of all stages.

    GRETA_TTS_REPLAY=tests/tts rust/target/debug/greta-launcher --wait minimal-headless-activemq &
    GRETA_TTS_REPLAY=tests/tts rust/target/release/greta-core --shadow &
    uv run python rust/crates/greta-core/scripts/capture_stage3.py --passes 5 --out <folder>

Plays the requests as capture_stage2.py does. <folder>/ gets
- face/<pass>/<fml>/ and body/<pass>/<fml>/: the files of capture_stage2.py, for the face and for the body, for
  check_stage3.py and tests/live_faces.rs, check_stage2.py and tests/live_draws.rs;
- face/<pass>/stream.npz: number and arrival of every face frame of both cores, those between the requests included;
- java-timing.tsv, rust-timing.tsv: the table of greta-bus/scripts/measure_timing.py, for check_stage1.py.
"""
from __future__ import annotations

import asyncio
import hashlib
import sys
from pathlib import Path

import numpy as np

from capture_stage2 import PAUSE_S, REPO, SHADOW, Kept, Recorder, arguments, write

sys.path.insert(0, str(REPO / "rust" / "crates" / "greta-bus" / "scripts"))
from greta_client import read_fml  # noqa: E402
from greta_client.messages import parse_frames  # noqa: E402
from measure_timing import COLUMNS  # noqa: E402

from reference import capture  # noqa: E402


def timing(kept: Kept, request_id: str) -> list:
    """The columns of measure_timing.py from the request's id on."""
    feedback = [headers for _, _, headers, _ in kept.of(request_id, "feedback")]
    audio = [(headers, body) for _, _, headers, body in kept.of(request_id, "audio")]
    kinds = [headers["feedback-type"] for headers in feedback]
    times = dict(zip(kinds, (headers["feedback-time"] for headers in feedback)))
    pcm = b"".join(body for _, body in audio)
    return [request_id, ",".join(kinds), times.get("start", ""), times.get("end", ""),
            audio[0][0]["start at"] if audio else "", len(pcm), hashlib.sha256(pcm).hexdigest() if audio else ""]


def numbers(kept: Kept) -> list[tuple[int, float]]:
    """Number and arrival of all face frames of a request and the pause after it."""
    return [(frame.frame, at) for at, kind, _, body in kept.came if kind == "fap"
            for frame in parse_frames("fap", body.decode("utf-8"), "")]


async def run(files: list[Path], passes: int, out: Path) -> None:
    timings: dict[str, list] = {"java": [], "rust": []}
    async with Recorder() as java, Recorder(topics=SHADOW) as rust:
        sides = {"java": java, "rust": rust}
        for p in range(1, passes + 1):
            streams: dict[str, list] = {"java": [], "rust": []}
            for path in files:
                answer = await capture(rust, read_fml(path))
                await java.ended(rust.last)
                await asyncio.sleep(PAUSE_S)
                kept = {side: recorder.take() for side, recorder in sides.items()}
                counts = {kind: write(out / folder / str(p) / path.stem, path, answer, kept, rust.last, kind)
                          for folder, kind in (("face", "fap"), ("body", "bap"))}
                for side, recorder in kept.items():
                    streams[side] += numbers(recorder)
                    timings[side].append([p, path.stem, *timing(recorder, rust.last)])
                print(f"pass {p} {path.stem:24} {answer.end:8} frames (Java, Rust): face {counts['fap']}, "
                      f"body {counts['bap']}", flush=True)
            np.savez_compressed(out / "face" / str(p) / "stream.npz", **{
                f"{side}_{name}": np.array(column, dtype) for side, frames in streams.items()
                for name, dtype, column in (("frame", np.int32, [n for n, _ in frames]),
                                            ("arrival", np.float64, [at for _, at in frames]))})
    for side, rows in timings.items():
        text = COLUMNS + "".join("\t".join(map(str, row)) + "\n" for row in rows)
        (out / f"{side}-timing.tsv").write_text(text, encoding="utf-8")


if __name__ == "__main__":
    asyncio.run(run(*arguments(__doc__)))
