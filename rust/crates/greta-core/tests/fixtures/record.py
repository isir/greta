"""Record Java traces for the Rust core's fixtures: per request, the Planner's choices and what the Realizer timed.

Greta must run the loopback config, where the Planner's signals travel as BML on a topic we can read:

    GRETA_TTS_REPLAY=tests/tts rust/target/debug/greta-launcher --wait \
        bin/Configurations/RustPort/loopback-bml-headless-activemq.xml &
    uv run python rust/crates/greta-core/tests/fixtures/record.py --passes 3

Plays every tests/fml/*.xml, in name order, --passes times, with the reference timings (as measure_timing.py), and
writes java/<NN>-<pass>.json next to this script, plus meta.json. Each JSON holds the BML of the request verbatim,
the feedback types and times (ms, Greta's clock), the audio "start at" (s), size and SHA-256, and
end_after_audio_ms = end_ms - round(audio_start_s * 1000) when there is audio. Never edit the output by hand.

The BML on the topic lacks what it cannot carry: the laugh of 10 (its <bml> is empty), and the target and the name of
the gazes of 07 (`e1_2`) and 15 (`p1_0`). A test that reads it must skip these. The timing is the same as without the
loopback.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import subprocess
import sys
import time
import uuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[4]
sys.path.insert(0, str(REPO / "rust" / "crates" / "greta-bus" / "scripts"))
from measure_timing import AUDIO, FEEDBACK, Stomp, read_fml, set_fml_id  # noqa: E402

BML = "/topic/greta.loopback.BML"
CONFIG = "bin/Configurations/RustPort/loopback-bml-headless-activemq.xml"


def play(bus: Stomp, fml: str, rid: str) -> dict:
    """Sends one FML and collects its trace with the reference timings (60 s for the end, settle 0.5 s, pause 1.5 s)."""
    bus.send("SEND", [("destination", "/topic/greta.input.FML"), ("content-id", rid)], set_fml_id(fml, rid).encode())
    trace = {"bml": [], "feedback": [], "start_ms": None, "end_ms": None, "audio_start_s": None, "audio": b""}

    def take(seconds: float, until_end: bool) -> None:
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            frame = bus.read(deadline - time.monotonic())
            if frame is None:
                return
            h, body = frame
            dest, owner = h.get("destination"), h.get("content-id", "").split("_")[0]
            if dest == FEEDBACK and h.get("feedback-id") == rid:
                kind = h.get("feedback-type", "")
                trace["feedback"].append(kind)
                if kind == "start":
                    trace["start_ms"] = int(h["feedback-time"])
                if kind in ("end", "stopped", "dead"):
                    trace["end_ms"] = int(h["feedback-time"])
                    if until_end:
                        return
            elif dest == AUDIO and owner == rid:
                if trace["audio_start_s"] is None:
                    trace["audio_start_s"] = float(h["start at"])
                trace["audio"] += body
            elif dest == BML and owner == rid:
                trace["bml"].append(body.decode("utf-8"))

    take(60.0, True)
    take(0.5, False)
    take(1.5, False)
    return trace


def java_version() -> str:
    java = Path(os.environ["JAVA_HOME"], "bin", "java") if os.environ.get("JAVA_HOME") else Path("java")
    try:
        out = subprocess.run([str(java), "-version"], capture_output=True, text=True, check=False).stderr
    except OSError:
        return "unknown"
    return out.splitlines()[0] if out else "unknown"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--passes", type=int, default=3)
    parser.add_argument("--host", default="localhost")
    parser.add_argument("--port", type=int, default=61613)
    args = parser.parse_args()
    out = HERE / "java"
    out.mkdir(exist_ok=True)
    for old in out.glob("*.json"):
        old.unlink()
    bus = Stomp(args.host, args.port)
    bus.send("SUBSCRIBE", [("id", "m2"), ("destination", BML), ("ack", "auto")])
    files = sorted((REPO / "tests" / "fml").glob("*.xml"))
    for p in range(1, args.passes + 1):
        for path in files:
            fml = read_fml(path)
            rid = "jt" + uuid.uuid4().hex[:12]
            t = play(bus, fml, rid)
            record = {
                "fml": path.stem,
                "fml_sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
                "pass": p,
                "request_id": rid,
                "bml": t["bml"],
                "feedback": t["feedback"],
                "start_ms": t["start_ms"],
                "end_ms": t["end_ms"],
                "audio_start_s": t["audio_start_s"],
                "audio_bytes": len(t["audio"]),
                "audio_sha256": hashlib.sha256(t["audio"]).hexdigest() if t["audio"] else None,
            }
            if t["audio_start_s"] is not None and t["end_ms"] is not None:
                record["end_after_audio_ms"] = t["end_ms"] - round(t["audio_start_s"] * 1000)
            name = f"{path.stem[:2]}-{p}.json"
            (out / name).write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
            print(f"pass {p} {path.stem:24} {','.join(t['feedback']) or '-':12} bml {len(t['bml'])} "
                  f"end-after-audio {record.get('end_after_audio_ms', '-')}")
    commit = subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=REPO, capture_output=True, text=True).stdout
    meta = {
        "date": time.strftime("%Y-%m-%d"),
        "commit": commit.strip(),
        "config": CONFIG,
        "passes": args.passes,
        "tts": "replay (GRETA_TTS_REPLAY=tests/tts)",
        "platform": f"{platform.system()} {platform.release()} {platform.machine()}",
        "java": java_version(),
        "script": "rust/crates/greta-core/tests/fixtures/record.py",
    }
    (HERE / "meta.json").write_text(json.dumps(meta, indent=1) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
