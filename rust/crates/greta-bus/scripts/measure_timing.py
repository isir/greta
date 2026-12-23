"""Measure the timing of a running Greta: per request, feedback start/end times and the audio. For
rust/crates/greta-core/scripts/check_stage1.py.

    GRETA_TTS_REPLAY=tests/tts rust/target/debug/greta-launcher --wait minimal-headless-activemq &
    GRETA_TTS_REPLAY=tests/tts rust/target/debug/greta-core &      (only for --shadow-out)
    uv run python rust/crates/greta-bus/scripts/measure_timing.py --passes 5 --out <java.tsv> --shadow-out <rust.tsv>

Plays every tests/fml/*.xml (or those of --fml), in name order, --passes times, with the reference timings (wait for
end, stopped or dead up to 60 s, settle 0.5 s, pause 1.5 s), over raw STOMP 1.2 (stdlib) so that every feedback type is
seen. Writes one TSV row per request: pass, fml, request id, feedback types in order, start and end feedback times (ms,
the core's clock), audio "start at" (s), audio bytes and their SHA-256. --shadow-out writes the same rows for a core on
the greta.shadow. topics, answering the same requests at the same time. Prints the spread of end - start per FML.
"""
from __future__ import annotations

import argparse
import hashlib
import socket
import sys
import time
import uuid
from pathlib import Path

REPO = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(REPO / "clients" / "python"))
from greta_client.messages import read_fml, set_fml_id  # noqa: E402

FEEDBACK = "/topic/greta.output.feedback.BML"
AUDIO = "/topic/audio"
SHADOW = "greta.shadow."  # greta_bus::messages::Topics::shadow
COLUMNS = "pass\tfml\trequest_id\tfeedback\tstart_ms\tend_ms\taudio_start_s\taudio_bytes\taudio_sha256\n"


def with_prefix(destination: str, prefix: str) -> str:
    return destination.replace("/topic/", f"/topic/{prefix}")


class Stomp:
    def __init__(self, host: str, port: int) -> None:
        self.sock = socket.create_connection((host, port), timeout=0.5)
        self.buf = b""
        self.send("CONNECT", [("accept-version", "1.2"), ("host", host), ("heart-beat", "0,0")])
        if self.read(5.0) is None:
            sys.exit("no CONNECTED frame")
        self.subscriptions = 0
        self.subscribe(FEEDBACK, AUDIO)

    def subscribe(self, *destinations: str) -> None:
        for dest in destinations:
            self.send("SUBSCRIBE", [("id", f"m{self.subscriptions}"), ("destination", dest), ("ack", "auto")])
            self.subscriptions += 1

    def send(self, command: str, headers: list[tuple[str, str]], body: bytes = b"") -> None:
        head = command + "\n" + "".join(f"{k}:{v}\n" for k, v in headers) + "\n"
        self.sock.sendall(head.encode() + body + b"\0")

    def read(self, seconds: float):
        """(headers, body) of the next frame, or None after `seconds`. Honours content-length."""
        deadline = time.monotonic() + seconds
        while True:
            while self.buf[:1] == b"\n":
                self.buf = self.buf[1:]
            end = self.buf.find(b"\n\n")
            if end >= 0:
                lines = self.buf[:end].decode("utf-8", "replace").split("\n")
                headers = dict(line.split(":", 1) for line in lines[1:])
                start = end + 2
                stop = start + int(headers["content-length"]) if "content-length" in headers else self.buf.find(b"\0", start)
                if stop >= 0 and len(self.buf) > stop:
                    body, self.buf = self.buf[start:stop], self.buf[stop + 1:]
                    return headers, body
            if time.monotonic() > deadline:
                return None
            try:
                chunk = self.sock.recv(65536)
            except socket.timeout:
                continue
            if not chunk:
                sys.exit("broker closed the connection")
            self.buf += chunk


def play(bus: Stomp, fml: str, rid: str, prefixes: list[str]) -> list[dict]:
    """Sends one request; what each core (one topic prefix each) answered, once all have ended."""
    bus.send("SEND", [("destination", "/topic/greta.input.FML"), ("content-id", rid)], set_fml_id(fml, rid).encode())
    rows = [{"types": [], "start": "", "end": "", "audio_start": "", "audio_bytes": 0, "audio_sha256": ""} for _ in prefixes]
    feedback = {with_prefix(FEEDBACK, prefix): row for prefix, row in zip(prefixes, rows)}
    audio = {with_prefix(AUDIO, prefix): (row, hashlib.sha256()) for prefix, row in zip(prefixes, rows)}

    def take(seconds: float, until_end: bool) -> None:
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            frame = bus.read(deadline - time.monotonic())
            if frame is None:
                return
            h, body = frame
            dest = h.get("destination")
            if dest in feedback and h.get("feedback-id") == rid:
                row, kind = feedback[dest], h.get("feedback-type", "")
                row["types"].append(kind)
                if kind == "start":
                    row["start"] = h.get("feedback-time", "")
                if kind in ("end", "stopped", "dead"):
                    row["end"] = h.get("feedback-time", "")
                    if until_end and all(r["end"] for r in rows):
                        return
            elif dest in audio and h.get("content-id", "").split("_")[0] == rid:
                row, digest = audio[dest]
                row["audio_start"] = row["audio_start"] or h.get("start at", "")
                row["audio_bytes"] += len(body)
                digest.update(body)
                row["audio_sha256"] = digest.hexdigest()

    take(60.0, True)
    take(0.5, False)  # settle, as tests/reference.py
    take(1.5, False)  # pause, as tests/test_reference.py
    return rows


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--passes", type=int, default=3)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--shadow-out", type=Path)
    parser.add_argument("--fml", nargs="+", metavar="NAME", help="only these files of tests/fml (without .xml)")
    parser.add_argument("--host", default="localhost")
    parser.add_argument("--port", type=int, default=61613)
    args = parser.parse_args()
    files = sorted((REPO / "tests" / "fml").glob("*.xml"))
    if args.fml:
        unknown = set(args.fml) - {path.stem for path in files}
        if unknown:
            parser.error(f"not in tests/fml: {', '.join(sorted(unknown))}")
        files = [path for path in files if path.stem in args.fml]
    sides = [("", args.out)] + ([(SHADOW, args.shadow_out)] if args.shadow_out else [])
    prefixes = [prefix for prefix, _ in sides]
    bus = Stomp(args.host, args.port)
    if args.shadow_out:
        bus.subscribe(with_prefix(FEEDBACK, SHADOW), with_prefix(AUDIO, SHADOW))
    measured = []
    for p in range(1, args.passes + 1):
        for path in files:
            rid = "mt" + uuid.uuid4().hex[:12]
            rows = play(bus, read_fml(path), rid, prefixes)
            measured.append((p, path.stem, rid, rows))
            for prefix, r in zip(prefixes, rows):
                name = "shadow" if prefix else "Greta"
                print(f"pass {p} {path.stem:24} {name:6} {','.join(r['types']) or '-':16} start {r['start']:>8} end {r['end']:>8}",
                      flush=True)
    for side, (prefix, out) in enumerate(sides):
        with out.open("w", encoding="utf-8") as f:
            f.write(COLUMNS)
            for p, name, rid, rows in measured:
                r = rows[side]
                f.write(f"{p}\t{name}\t{rid}\t{','.join(r['types'])}\t{r['start']}\t{r['end']}\t{r['audio_start']}\t"
                        f"{r['audio_bytes']}\t{r['audio_sha256']}\n")
        print(f"\n{'shadow topics' if prefix else 'Greta'}: end - start (ms) per FML, and its spread:")
        for path in files:
            d = [int(rows[side]["end"]) - int(rows[side]["start"]) for _, n, _, rows in measured
                 if n == path.stem and rows[side]["start"] and rows[side]["end"]]
            print(f"  {path.stem:24} {d} spread {max(d) - min(d) if d else '-'}")


if __name__ == "__main__":
    main()
