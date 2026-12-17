"""Capture what Greta produces for one FML, save it as a reference, compare two captures.

Frames are stored relative to the start of the request's audio (frame 0 = audio start;
when there is no audio, the first frame of the request), since Greta's absolute frame
numbers depend on its clock.
"""
from __future__ import annotations

import asyncio
import hashlib
import json
from dataclasses import dataclass, field
from pathlib import Path

import numpy as np

from greta_client import GretaClient
from greta_client.messages import FRAME_S

KINDS = ("fap", "bap")


@dataclass
class Stream:
    frame: np.ndarray  # int32, relative frame numbers, sorted
    mask: np.ndarray  # bool (n, channels)
    values: np.ndarray  # int32 (n, channels)

    @classmethod
    def empty(cls) -> Stream:
        return cls(np.zeros(0, np.int32), np.zeros((0, 0), bool), np.zeros((0, 0), np.int32))


@dataclass
class Capture:
    end: str  # "end", "stopped" or "timeout"
    streams: dict[str, Stream] = field(default_factory=dict)
    audio_duration: float = 0.0
    audio_sha256: str = ""


async def capture(greta: GretaClient, fml: str, timeout: float = 60.0, settle: float = 0.5) -> Capture:
    frames, audios = [], []

    async def collect(source, sink):
        async for item in source:
            sink.append(item)

    tasks = [asyncio.create_task(collect(greta.frames(), frames)),
             asyncio.create_task(collect(greta.audio(), audios))]
    await asyncio.sleep(0)
    rid = await greta.speak(fml)
    try:
        end = (await greta.wait(rid, timeout)).type
    except asyncio.TimeoutError:
        end = "timeout"
    await asyncio.sleep(settle)
    for t in tasks:
        t.cancel()

    mine = [f for f in frames if f.request_id == rid]
    audio = sorted((a for a in audios if a.request_id == rid), key=lambda a: a.start)
    if audio:
        origin = round(audio[0].start / FRAME_S)
    elif mine:
        origin = min(f.frame for f in mine)
    else:
        origin = 0

    cap = Capture(end=end)
    for kind in KINDS:
        fs = sorted((f for f in mine if f.kind == kind), key=lambda f: f.frame)
        if not fs:
            cap.streams[kind] = Stream.empty()
            continue
        cap.streams[kind] = Stream(
            np.array([f.frame - origin for f in fs], np.int32),
            np.stack([f.mask for f in fs]),
            np.stack([f.values for f in fs]).astype(np.int32),
        )
    cap.audio_duration = sum(a.duration for a in audio)
    cap.audio_sha256 = hashlib.sha256(b"".join(a.pcm for a in audio)).hexdigest() if audio else ""
    return cap


def save(cap: Capture, folder: Path, meta: dict) -> None:
    folder.mkdir(parents=True, exist_ok=True)
    for kind, s in cap.streams.items():
        np.savez_compressed(folder / f"{kind}s.npz", frame=s.frame, mask=s.mask, values=s.values)
    (folder / "audio.json").write_text(json.dumps(
        {"duration": round(cap.audio_duration, 4), "sha256": cap.audio_sha256}, indent=2) + "\n")
    (folder / "meta.json").write_text(json.dumps({"end": cap.end, **meta}, indent=2) + "\n")


def references(folder: Path) -> list[Path]:
    """The reference in folder, then its variants: subfolders holding a reference too."""
    variants = sorted(d for d in folder.iterdir() if (d / "meta.json").is_file())
    return [folder, *variants]


def load(folder: Path) -> Capture:
    meta = json.loads((folder / "meta.json").read_text())
    audio = json.loads((folder / "audio.json").read_text())
    cap = Capture(end=meta["end"], audio_duration=audio["duration"], audio_sha256=audio["sha256"])
    for kind in KINDS:
        with np.load(folder / f"{kind}s.npz") as z:
            cap.streams[kind] = Stream(z["frame"], z["mask"], z["values"])
    return cap


@dataclass
class Tolerance:
    value: float  # max |gap| for a frame to count as matching, in FAP/BAP units
    bad_frames: float = 0.10  # a channel fails if more than this fraction of its frames are off
    frame_shift: int = 0  # frames may be matched to a neighbour within +/- this many frames
    ignore: tuple[int, ...] = ()  # channels not compared
    speech_only: bool = False  # compare only frames 0 .. end of audio


@dataclass
class Tolerances:
    frame_count: int = 2  # BAP frame count may differ by this much
    coverage: float = 0.8  # FAP: share of reference frames that must have a match
    audio_s: float = 0.05
    streams: dict[str, Tolerance] = field(default_factory=dict)


def _matched_gaps(ref: Stream, new: Stream, frames: np.ndarray, shift: int) -> tuple[np.ndarray, np.ndarray]:
    """For each reference frame, the smallest gap to a new frame within +/- shift (per channel)."""
    pos = {int(f): k for k, f in enumerate(new.frame)}
    gaps, found = [], []
    for k in frames:
        best = None
        for s in range(-shift, shift + 1):
            j = pos.get(int(ref.frame[k]) + s)
            if j is None:
                continue
            g = np.abs(ref.values[k].astype(np.int64) - new.values[j])
            best = g if best is None else np.minimum(best, g)
        if best is not None:
            gaps.append(best)
            found.append(k)
    width = ref.values.shape[1]
    return (np.stack(gaps) if gaps else np.zeros((0, width), np.int64)), np.array(found, int)


def compare(ref: Capture, new: Capture, tol: Tolerances) -> list[str]:
    """Differences beyond tolerance, as readable lines (empty list = same behaviour)."""
    problems = []
    if new.end != ref.end:
        problems.append(f"request ended with {new.end!r}, reference {ref.end!r}")
    if abs(new.audio_duration - ref.audio_duration) > tol.audio_s:
        problems.append(f"audio {new.audio_duration:.3f} s, reference {ref.audio_duration:.3f} s")
    speech_end = int(round(ref.audio_duration / FRAME_S))
    for kind, t in tol.streams.items():
        r, n = ref.streams[kind], new.streams[kind]
        frames = np.arange(len(r.frame))
        if t.speech_only:
            frames = frames[(r.frame >= 0) & (r.frame <= speech_end)]
        else:
            if abs(len(n.frame) - len(r.frame)) > tol.frame_count:
                problems.append(f"{kind}: {len(n.frame)} frames, reference {len(r.frame)}")
        if not len(frames):
            if len(n.frame) and not t.speech_only:
                problems.append(f"{kind}: frames where the reference has none")
            continue
        if not len(n.frame):
            problems.append(f"{kind}: no frames, reference has {len(r.frame)}")
            continue
        gaps, found = _matched_gaps(r, n, frames, t.frame_shift)
        if len(found) < tol.coverage * len(frames):
            problems.append(f"{kind}: only {len(found)}/{len(frames)} reference frames matched")
        if not len(found):
            continue
        off = gaps > t.value
        if t.ignore:
            off[:, [c for c in t.ignore if c < off.shape[1]]] = False
        share = off.mean(0)
        for c in np.nonzero(share > t.bad_frames)[0]:
            bad = r.frame[found[off[:, c]]]
            problems.append(f"{kind} channel {c}: {int(off[:, c].sum())}/{len(found)} frames off "
                            f"(max gap {int(gaps[:, c].max())}, frames {bad.min()}..{bad.max()})")
    return problems


def load_tolerances(path: Path, fml_name: str) -> Tolerances:
    """tolerances.toml: [request], one table per stream, and optional [fml."<name>".<stream>] overrides."""
    import tomllib

    data = tomllib.loads(path.read_text(encoding="utf-8"))
    override = data.get("fml", {}).get(fml_name, {})
    streams = {}
    for kind in KINDS:
        values = {**data.get(kind, {}), **override.get(kind, {})}
        if "ignore" in values:
            values["ignore"] = tuple(values["ignore"])
        streams[kind] = Tolerance(**values)
    return Tolerances(**{**data.get("request", {}), **override.get("request", {})}, streams=streams)
