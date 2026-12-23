"""Watch what greta-core sends while a conversation goes on, in numbers.

    uv run python rust/crates/greta-core/scripts/watch_core.py [--ask start] [--seconds 60] [--wav <folder>]

Sends each --ask to greta.input.conversation (`start`, `stop`, `send <what the user says>`, `listen`, `stop listening`),
then prints a line every second: how many frames of face and body came, how many of the face's parameters changed, and
whether a frame number is missing or came twice; and a line for each sound and each feedback. --wav keeps the sounds as
files, in the order they came. Ends after --seconds, or with Ctrl+C.
"""
from __future__ import annotations

import argparse
import threading
import time
from pathlib import Path

import numpy as np
import stomp

from greta_client.client import DEFAULT_TOPICS
from greta_client.messages import parse_audio, parse_feedback, parse_frames, request_id_of

CONVERSATION = "greta.input.conversation"


class Stream:
    """The frames of the face or of the body. The body rests between two requests, the face never does."""

    def __init__(self, rests: bool) -> None:
        self.rests = rests
        self.last: int | None = None
        self.request = ""
        self.values = np.zeros(0, np.int32)
        self.begin()

    def begin(self) -> None:
        self.count = self.gaps = self.again = 0
        self.moved: set[int] = set()

    def add(self, request: str, number: int, values: np.ndarray) -> None:
        self.count += 1
        if self.last is not None:
            if request == self.request or not self.rests:
                self.gaps += max(0, number - self.last - 1)
            self.again += number <= self.last
        self.request = request
        if len(self.values) == len(values):
            self.moved.update(np.flatnonzero(self.values != values).tolist())
        self.last, self.values = number, values.copy()

    def __str__(self) -> str:
        wrong = f", {self.gaps} left out" * bool(self.gaps) + f", {self.again} AGAIN" * bool(self.again)
        return f"{self.count:2} frames, {len(self.moved):2} parameters moved{wrong}"


class Watcher(stomp.ConnectionListener):
    """Takes every message, whoever asked for it; `GretaClient` gives only the answers to its own requests."""

    def __init__(self, wav: Path | None) -> None:
        self.wav, self.sounds = wav, 0
        self.begun = time.monotonic()
        self.lock = threading.Lock()
        self.streams = {"fap": Stream(rests=False), "bap": Stream(rests=True)}
        self.kinds = {f"/topic/{topic}": kind for kind, topic in DEFAULT_TOPICS.items()}

    def say(self, what: str) -> None:
        print(f"{time.monotonic() - self.begun:6.1f} s  {what}", flush=True)

    def on_message(self, frame) -> None:
        headers = dict(frame.headers)
        kind = self.kinds[headers["destination"]]
        if kind == "feedback":
            event = parse_feedback(headers)
            self.say(f"{event.type} of {event.request_id}")
        elif kind == "audio":
            sound = parse_audio(headers, frame.body)
            name = request_id_of(headers["content-id"])
            self.say(f"sound of {name}: {sound.duration:.2f} s, from {sound.start:.2f} s of the core's clock on")
            if self.wav:
                self.wav.mkdir(parents=True, exist_ok=True)
                (self.wav / f"{self.sounds:03}-{name}.wav").write_bytes(sound.wav_bytes())
                self.sounds += 1
        else:
            for got in parse_frames(kind, frame.body.decode(), headers["content-id"]):
                with self.lock:
                    self.streams[kind].add(got.request_id, got.frame, got.values)

    def on_disconnected(self) -> None:
        self.say("the core has ended")

    def tell(self) -> None:
        """The last second."""
        with self.lock:
            self.say(f"face {self.streams['fap']}; body {self.streams['bap']}")
            for stream in self.streams.values():
                stream.begin()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--ask", action="append", default=[], metavar="COMMAND")
    parser.add_argument("--seconds", type=int, default=60)
    parser.add_argument("--wav", type=Path)
    parser.add_argument("--host", default="localhost")
    parser.add_argument("--port", type=int, default=61613)
    args = parser.parse_args()
    connection = stomp.Connection([(args.host, args.port)], auto_decode=False, auto_content_length=False)
    watcher = Watcher(args.wav)
    connection.set_listener("watch", watcher)
    connection.connect(wait=True)
    for number, kind in enumerate(("fap", "bap", "audio", "feedback")):
        connection.subscribe(f"/topic/{DEFAULT_TOPICS[kind]}", id=str(number))
    for command in args.ask:
        connection.send(f"/topic/{CONVERSATION}", command.encode())
    try:
        for second in range(1, args.seconds + 1):
            time.sleep(max(0.0, watcher.begun + second - time.monotonic()))
            watcher.tell()
    except KeyboardInterrupt:
        pass
    connection.disconnect()


if __name__ == "__main__":
    main()
