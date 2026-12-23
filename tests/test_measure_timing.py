"""rust/crates/greta-bus/scripts/measure_timing.py: what it keeps of the messages of one request (no Greta needed)."""
from __future__ import annotations

import hashlib
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "rust" / "crates" / "greta-bus" / "scripts"))
import measure_timing  # noqa: E402

FML = "<fml-apml/>"


class Bus:
    """Gives scripted frames, then nothing; time passes only when a read finds nothing."""

    def __init__(self, frames: list, monkeypatch) -> None:
        self.frames, self.sent, self.now = list(frames), [], 0.0
        monkeypatch.setattr(measure_timing.time, "monotonic", lambda: self.now)

    def send(self, *frame) -> None:
        self.sent.append(frame)

    def read(self, seconds: float):
        if self.frames:
            return self.frames.pop(0)
        self.now += seconds
        return None


def feedback(rid: str, kind: str, ms: int, prefix: str = ""):
    return ({"destination": f"/topic/{prefix}greta.output.feedback.BML", "feedback-id": rid, "feedback-type": kind,
             "feedback-time": str(ms)}, b"")


def audio(rid: str, start: str, pcm: bytes, prefix: str = ""):
    return ({"destination": f"/topic/{prefix}audio", "content-id": f"{rid}_7", "start at": start}, pcm)


def test_each_side_gets_its_own_row_and_the_wait_is_for_both(monkeypatch):
    shadow = "greta.shadow."
    bus = Bus([
        audio("r1", "1.5", b"ab"), feedback("r1", "start", 1510), feedback("other", "end", 1),
        audio("r1", "0.2", b"cd", shadow), feedback("r1", "start", 201, shadow), audio("r1", "0.9", b"ef", shadow),
        feedback("r1", "end", 2000),
        feedback("r1", "end", 700, shadow),
    ], monkeypatch)
    java, rust = measure_timing.play(bus, FML, "r1", ["", shadow])
    assert java == {"types": ["start", "end"], "start": "1510", "end": "2000", "audio_start": "1.5", "audio_bytes": 2,
                    "audio_sha256": hashlib.sha256(b"ab").hexdigest()}
    assert rust == {"types": ["start", "end"], "start": "201", "end": "700", "audio_start": "0.2", "audio_bytes": 4,
                    "audio_sha256": hashlib.sha256(b"cdef").hexdigest()}
    assert len(bus.sent) == 1, "one request for both sides"
    assert bus.now == pytest.approx(2.0), "settle and pause only"


def test_a_side_that_never_ends_waits_for_the_timeout_and_has_no_hash(monkeypatch):
    bus = Bus([feedback("r1", "start", 5), feedback("r1", "end", 5)], monkeypatch)
    java, rust = measure_timing.play(bus, FML, "r1", ["", "greta.shadow."])
    assert (java["types"], java["audio_sha256"]) == (["start", "end"], "")
    assert (rust["types"], rust["end"]) == ([], "")
    assert bus.now == pytest.approx(62.0)
