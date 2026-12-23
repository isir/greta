"""Record the STOMP fixtures of greta-bus from a running Greta. Never edit the recorded files by hand.

Greta must run `minimal-headless-activemq` with replayed TTS (BUILD.md):
    GRETA_TTS_REPLAY=tests/tts ./run.sh minimal-headless-activemq
    uv run python tests/wait_greta.py
    uv run python -I rust/crates/greta-bus/tests/fixtures/record.py

Speaks raw STOMP 1.2 (stdlib only, so the bytes are exactly the broker's), subscribes to the topics of TOPICS
(never a wildcard), plays
tests/fml/03-geste-pointage.xml, 10-rire.xml and 11-phrase-longue.xml (cancelled 1 s after its start), and writes:
- one file per kind of frame (`<name>.stomp`, a single frame as received, NUL included);
- `request-03.stomp`: every frame of request fx03, FML to `end`, in arrival order, without the command topic;
- `meta.json`: how and where they were recorded.
The machine's host name, which ActiveMQ puts in `message-id` and `session` headers, is replaced by `greta-host`
in header lines; bodies are untouched.
"""
from __future__ import annotations

import datetime
import json
import os
import platform
import socket
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[4]
sys.path.insert(0, str(REPO / "clients" / "python"))
from greta_client.messages import read_fml, set_fml_id  # noqa: E402

TOPICS = {
    "fml": "greta.input.FML",
    "cancel": "greta.input.cancel",
    "fap": "semaine.data.synthesis.lowlevel.video.FAP",
    "bap": "BAP",
    "audio": "audio",
    "feedback": "greta.output.feedback.BML",
    "command": "semaine.data.synthesis.lowlevel.command",
}
KIND = {"/topic/" + v: k for k, v in TOPICS.items()}
HOSTS = sorted({platform.node(), platform.node().split(".")[0], socket.gethostname()}, key=len, reverse=True)


class Stomp:
    def __init__(self) -> None:
        self.sock = socket.create_connection(("localhost", 61613), timeout=1.0)
        self.buf = b""

    def send(self, command: str, headers: list[tuple[str, str]], body: bytes = b"") -> None:
        head = command + "\n" + "".join(f"{k}:{v}\n" for k, v in headers) + "\n"
        self.sock.sendall(head.encode("utf-8") + body + b"\0")

    def read(self) -> tuple[str, dict[str, str], bytes, bytes] | None:
        """One frame (command, headers, body, raw bytes), or None after a 1 s timeout."""
        while True:
            while self.buf[:1] == b"\n" or self.buf[:2] == b"\r\n":  # heart-beats
                self.buf = self.buf[1:] if self.buf[:1] == b"\n" else self.buf[2:]
            end = self.buf.find(b"\n\n")
            if end >= 0:
                lines = self.buf[:end].decode("utf-8").split("\n")
                headers = dict(line.split(":", 1) for line in lines[1:])
                start = end + 2
                if "content-length" in headers:
                    stop = start + int(headers["content-length"])
                    if len(self.buf) > stop:
                        return self._take(lines[0], headers, start, stop)
                else:
                    nul = self.buf.find(b"\0", start)
                    if nul >= 0:
                        return self._take(lines[0], headers, start, nul)
            try:
                chunk = self.sock.recv(65536)
            except socket.timeout:
                return None
            if not chunk:
                raise ConnectionError("broker closed the connection")
            self.buf += chunk

    def _take(self, command, headers, start, stop):
        raw, body = self.buf[:stop + 1], self.buf[start:stop]
        self.buf = self.buf[stop + 1:]
        return command, headers, body, raw


def anonymize(raw: bytes) -> bytes:
    end = raw.find(b"\n\n")
    head, rest = raw[:end], raw[end:]
    for host in HOSTS:
        if host:
            head = head.replace(host.encode("utf-8"), b"greta-host")
    return head + rest


def git_commit() -> str:
    out = subprocess.run(["git", "rev-parse", "HEAD"], cwd=REPO, capture_output=True, text=True)
    dirty = subprocess.run(["git", "status", "--porcelain", "--untracked-files=no"], cwd=REPO,
                           capture_output=True, text=True).stdout.strip()
    return out.stdout.strip() + ("+dirty" if dirty else "")


def main() -> None:
    bus = Stomp()
    received: list[tuple[str, dict[str, str], bytes, bytes]] = []

    def pump(seconds: float, until=None) -> bool:
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            frame = bus.read()
            if frame is None:
                continue
            received.append(frame)
            if until and until(*frame[:3]):
                return True
        return False

    def feedback(rid: str, *types: str):
        return lambda c, h, b: (KIND.get(h.get("destination", "")) == "feedback"
                                and h.get("feedback-id") == rid and h.get("feedback-type") in types)

    bus.send("CONNECT", [("accept-version", "1.2"), ("host", "localhost"), ("heart-beat", "0,0")])
    if not pump(5, until=lambda c, h, b: c == "CONNECTED"):
        sys.exit("no CONNECTED frame: is Greta running minimal-headless-activemq?")
    connected = received[-1]
    for i, topic in enumerate(TOPICS.values()):
        bus.send("SUBSCRIBE", [("id", f"s{i}"), ("destination", "/topic/" + topic), ("ack", "auto")])
    pump(2)

    def play(name: str, rid: str) -> None:
        fml = set_fml_id(read_fml(REPO / "tests" / "fml" / f"{name}.xml"), rid)
        bus.send("SEND", [("destination", "/topic/" + TOPICS["fml"]), ("content-id", rid)], fml.encode("utf-8"))

    first = len(received)
    play("03-geste-pointage", "fx03")
    if not pump(60, until=feedback("fx03", "end", "stopped")):
        sys.exit("fx03 did not end in 60 s")
    request = [f for f in received[first:] if KIND.get(f[1].get("destination", "")) != "command"]
    pump(1.5)

    play("10-rire", "fx10")
    pump(60, until=feedback("fx10", "end", "stopped"))
    pump(1.5)

    play("11-phrase-longue", "fx11")
    pump(60, until=feedback("fx11", "start"))
    pump(1.0)
    bus.send("SEND", [("destination", "/topic/" + TOPICS["cancel"]), ("content-id", "fx11")], b"fx11")
    pump(30, until=feedback("cancel-fx11", "end"))
    pump(1.0)
    bus.send("DISCONNECT", [])

    def pick(kind: str, test) -> bytes:
        for c, h, b, raw in received:
            if KIND.get(h.get("destination", "")) == kind and test(h, b):
                return raw
        sys.exit(f"no {kind} frame matched")

    def fb(rid: str, typ: str):
        return lambda h, b: h.get("feedback-id") == rid and h.get("feedback-type") == typ

    def speaking(h: dict[str, str], b: bytes) -> bool:  # a frame of fx03 with parameters set
        return h.get("content-id", "").startswith("fx03_") and b.split(b"\n")[1].count(b"1") > 3

    files = {
        "connected": connected[3],
        "fml": pick("fml", lambda h, b: h.get("content-id") == "fx03"),
        "cancel": pick("cancel", lambda h, b: h.get("content-id") == "fx11"),
        "fap": pick("fap", speaking),
        "bap": pick("bap", speaking),
        "audio": pick("audio", lambda h, b: h.get("content-id", "").startswith("fx03_")),
        "feedback-start": pick("feedback", fb("fx03", "start")),
        "feedback-end": pick("feedback", fb("fx03", "end")),
        "feedback-stopped": pick("feedback", fb("fx11", "stopped")),
        "feedback-cancel-start": pick("feedback", fb("cancel-fx11", "start")),
        "feedback-cancel-end": pick("feedback", fb("cancel-fx11", "end")),
        "command-datainfo-fap": pick("command", lambda h, b: b.startswith(b"HASAUDIO 0\nHASFAP 1")),
        "command-datainfo-bap": pick("command", lambda h, b: b.startswith(b"HASAUDIO 0\nHASFAP 0")),
        "command-play": pick("command", lambda h, b: b.startswith(b"STARTAT")),
    }
    for name, raw in files.items():
        (HERE / f"{name}.stomp").write_bytes(anonymize(raw))
    (HERE / "request-03.stomp").write_bytes(b"".join(anonymize(f[3]) for f in request))

    java_home = os.environ.get("JAVA_HOME")  # the Java run.sh starts Greta with
    java_bin = str(Path(java_home) / "bin" / "java") if java_home else "java"
    java = subprocess.run([java_bin, "-version"], capture_output=True, text=True).stderr.splitlines()
    meta = {
        "recorded": datetime.datetime.now().isoformat(timespec="seconds"),
        "greta_commit": git_commit(),
        "config": "minimal-headless-activemq",
        "tts": "replayed from tests/tts (GRETA_TTS_REPLAY)",
        "os": f"{platform.system()} {platform.release()} {platform.machine()}",
        "java": java[0] if java else "unknown",
        "stomp": "1.2, raw (this script)",
        "requests": {"fx03": "03-geste-pointage", "fx10": "10-rire",
                     "fx11": "11-phrase-longue, cancelled 1 s after its start"},
        "request-03.stomp": f"{len(request)} frames, FML to end, command topic excluded",
    }
    (HERE / "meta.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(meta, indent=2))


if __name__ == "__main__":
    main()
