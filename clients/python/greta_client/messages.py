"""Parsing of the messages Greta publishes on the broker. No I/O here."""
from __future__ import annotations

import io
import re
import wave
from dataclasses import dataclass
from pathlib import Path

import numpy as np

FRAME_S = 0.04  # Greta plays at 25 fps; frame number n is at n * FRAME_S on Greta's clock


@dataclass(frozen=True)
class Frame:
    kind: str  # "fap" or "bap"
    request_id: str
    frame: int
    t: float  # Greta clock, seconds
    mask: np.ndarray  # bool; index = parameter number, index 0 unused
    values: np.ndarray  # int32, same indexing; 0 where mask is False


@dataclass(frozen=True)
class Audio:
    request_id: str
    pcm: bytes
    sample_rate: int
    channels: int
    sample_width: int  # bytes
    big_endian: bool
    start: float  # Greta clock, seconds

    @property
    def duration(self) -> float:
        return len(self.pcm) / (self.sample_rate * self.channels * self.sample_width)

    def wav_bytes(self) -> bytes:
        pcm = self.pcm
        if self.big_endian and self.sample_width > 1:
            pcm = np.frombuffer(pcm, f">i{self.sample_width}").astype(f"<i{self.sample_width}").tobytes()
        buf = io.BytesIO()
        with wave.open(buf, "wb") as w:
            w.setnchannels(self.channels)
            w.setsampwidth(self.sample_width)
            w.setframerate(self.sample_rate)
            w.writeframes(pcm)
        return buf.getvalue()


@dataclass(frozen=True)
class SpeechEvent:
    request_id: str
    type: str  # "start", "end", "stopped" or "dead" (stopped before it started)
    t: float  # Greta clock, seconds


def request_id_of(content_id: str) -> str:
    """Greta appends "_<suffix>" to the request id in content-id."""
    return content_id.split("_", 1)[0]


def parse_frames(kind: str, text: str, request_id: str) -> list[Frame]:
    """Text frames: per frame a mask line (parameters 1..N) then "frame value..." for the active ones."""
    lines = [ln for ln in text.split("\n") if ln.strip()]
    frames = []
    for mask_line, val_line in zip(lines[0::2], lines[1::2]):
        mask = np.concatenate([[False], np.array(mask_line.split(), np.int8).astype(bool)])
        vals = val_line.split()
        values = np.zeros(mask.size, np.int32)
        values[mask] = np.array(vals[1:], np.int32)
        n = int(vals[0])
        frames.append(Frame(kind, request_id, n, n * FRAME_S, mask, values))
    return frames


def parse_audio(headers: dict[str, str], body: bytes) -> Audio:
    return Audio(
        request_id=request_id_of(headers.get("content-id", "")),
        pcm=body,
        sample_rate=int(float(headers["sample rate"])),
        channels=int(headers["channels"]),
        sample_width=int(headers["sample size in bits"]) // 8,
        big_endian=headers.get("is big endian", "false").lower() == "true",
        start=float(headers["start at"]),
    )


def parse_feedback(headers: dict[str, str]) -> SpeechEvent:
    return SpeechEvent(
        request_id=headers.get("feedback-id", ""),
        type=headers.get("feedback-type", ""),
        t=float(headers.get("feedback-time", "nan")) / 1000,
    )


_ROOT_TAG = re.compile(r"<(?![?!])[^>]*>")
_ID_ATTR = re.compile(r"""(\s)id\s*=\s*(["']).*?\2""")


def set_fml_id(fml: str, request_id: str) -> str:
    """Greta takes the request id from the root element's id attribute when it has one."""
    m = _ROOT_TAG.search(fml)
    if m is None:
        raise ValueError("no root element in FML")
    tag = m.group(0)
    if _ID_ATTR.search(tag):
        new = _ID_ATTR.sub(lambda a: f'{a.group(1)}id="{request_id}"', tag, count=1)
    else:
        end = -2 if tag.endswith("/>") else -1
        new = f'{tag[:end]} id="{request_id}"{tag[end:]}'
    return fml[: m.start()] + new + fml[m.end():]


def read_fml(path: str | Path) -> str:
    raw = Path(path).read_bytes()
    head = raw[:200].lower()
    enc = "iso-8859-1" if b"iso-8859-1" in head or b"latin-1" in head else "utf-8"
    return raw.decode(enc)
