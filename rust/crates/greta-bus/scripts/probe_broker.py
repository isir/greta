"""Asks a STOMP broker what it does, frame by frame, and writes the answers as a table. ActiveMQ's are in
rust/crates/greta-bus/tests/fixtures/broker-activemq.tsv.

    uv run python rust/crates/greta-bus/scripts/probe_broker.py [--port 61613] [--greta] [--out answers.tsv]
                                                                [--against other.tsv]

It speaks raw STOMP on its own `probe.` topics, so it can run next to a Greta that is idle. Two brokers do the same when
their tables are the same: session ids, message ids and times are masked, and what depends on the machine (delays, how
much a stalled reader is owed) goes into the lines whose scenario starts with `~`, not meant to be equal.

`--greta` adds the one question for Greta's own receiver: an FML with a `content-length`, then without.

`--against` prints where the answers differ from an earlier table, but for what the Rust broker does otherwise in
every answer: no `timestamp`, `priority` and `expires`, no stack trace in an `ERROR`, no STOMP 1.0.
The exit code is 1 if there is any difference.
"""
from __future__ import annotations

import argparse
import asyncio
import re
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
QUIET = 0.6  # s without a frame: nothing more is coming
MASKED = {"session", "message-id", "timestamp", "ack"}  # `ack` and the ids hold the name of the machine

Row = tuple[str, str, str]


class Refused(Exception):
    """The broker did not accept the CONNECT; `args[0]` is its answer."""


def frame(command: str, headers: dict[str, str] | list[tuple[str, str]] = (), body: bytes = b"") -> bytes:
    pairs = headers.items() if isinstance(headers, dict) else headers
    lines = "".join(f"{k}:{v}\n" for k, v in pairs)
    return f"{command}\n{lines}\n".encode() + body + b"\0"


class Peer:
    """One connection; frames are read by hand, so that what the broker wrote is seen as it is."""

    def __init__(self, reader: asyncio.StreamReader, writer: asyncio.StreamWriter):
        self.reader, self.writer = reader, writer
        self.beats: list[float] = []

    @classmethod
    async def open(cls, port: int, limit: int = 2**27) -> Peer:
        return cls(*await asyncio.open_connection("localhost", port, limit=limit))

    @classmethod
    async def connected(cls, port: int, version: str = "1.2", **headers: str) -> Peer:
        peer = await cls.open(port)
        peer.write(frame("CONNECT", {"accept-version": version, "host": "localhost"} | headers))
        got = await peer.next(5)
        if not got or got[0] != "CONNECTED":
            peer.close()
            raise Refused(got)
        return peer

    def write(self, data: bytes) -> None:
        self.writer.write(data)

    async def next(self, wait: float = QUIET) -> tuple[str, list[tuple[str, str]], bytes] | None:
        """The next frame; None after `wait` seconds of silence, ("CLOSED", …) at the end of the stream."""
        try:
            return await asyncio.wait_for(self._read(), wait)
        except asyncio.TimeoutError:
            return None
        except (asyncio.IncompleteReadError, ConnectionError):
            return "CLOSED", [], b""

    async def _read(self):
        while (first := await self.reader.readexactly(1)) in (b"\n", b"\r"):
            self.beats.append(time.monotonic())
        head = first + await self.reader.readuntil(b"\n\n")
        command, *lines = head.decode("utf-8", "replace").rstrip("\n").split("\n")
        # A line without a colon is a broken header: kept, with no value.
        headers = [line.partition(":")[::2] for line in lines]
        length = dict(headers).get("content-length")
        if length is None:
            return command, headers, (await self.reader.readuntil(b"\0"))[:-1]
        body = await self.reader.readexactly(int(length))
        await self.reader.readexactly(1)
        return command, headers, body

    async def all(self, wait: float = QUIET) -> list:
        got = []
        while (one := await self.next(wait)) is not None:
            got.append(one)
            if one[0] == "CLOSED":
                break
        return got

    async def subscribe(self, topic: str, sub: str = "s", **headers: str) -> None:
        """Subscribed for certain once this returns: the broker has answered the receipt."""
        fields = {"destination": f"/topic/{topic}", "id": sub, "ack": "auto", "receipt": f"r-{sub}"} | headers
        self.write(frame("SUBSCRIBE", fields))
        got = await self.next(5)
        assert got and got[0] == "RECEIPT", got

    def close(self) -> None:
        self.writer.close()


def show(got) -> str:
    """A frame as one line, what changes from run to run masked."""
    if got is None:
        return "nothing"
    command, headers, body = got
    if command == "CLOSED":
        return "CLOSED"
    fields = [f"{k}:{'*' if k in MASKED else v}" for k, v in sorted(headers)]
    text = body if len(body) <= 200 else body[:40] + b"... %d bytes" % len(body)
    if command == "ERROR":
        text = b"<text>" if body else b""  # ActiveMQ's stack trace
    return " | ".join([command, *fields, repr(text)[1:]])


def showed(got: list) -> str:
    return " ## ".join(map(show, got)) or "nothing"


async def versions(port: int) -> list[Row]:
    asked = {
        "CONNECT without accept-version": frame("CONNECT", {"login": "", "passcode": ""}),
        "CONNECT 1.0": frame("CONNECT", {"accept-version": "1.0", "host": "localhost"}),
        "STOMP 1.1 as stomp.py": frame("STOMP", {"accept-version": "1.1"}),
        "CONNECT 1.1 with host": frame("CONNECT", {"accept-version": "1.1", "host": "localhost"}),
        "CONNECT 1.2": frame("CONNECT", {"accept-version": "1.2", "host": "localhost"}),
        "CONNECT 1.2 without host": frame("CONNECT", {"accept-version": "1.2"}),
        "CONNECT 1.0,1.1,1.2": frame("CONNECT", {"accept-version": "1.0,1.1,1.2", "host": "localhost"}),
        "CONNECT 1.3": frame("CONNECT", {"accept-version": "1.3", "host": "localhost"}),
        "CONNECT any login": frame("CONNECT", {"accept-version": "1.2", "login": "x", "passcode": "y"}),
        "CONNECT with CR LF": b"CONNECT\r\naccept-version:1.2\r\nhost:localhost\r\n\r\n\0",
        "CONNECT twice": frame("CONNECT", {"accept-version": "1.2"}) * 2,
    }

    async def one(name: str, data: bytes) -> Row:
        peer = await Peer.open(port)
        peer.write(data)
        row = "version", name, showed(await peer.all())
        peer.close()
        return row

    return list(await asyncio.gather(*(one(name, data) for name, data in asked.items())))


async def heartbeats(port: int) -> list[Row]:
    async def one(asked: str, beating: bool, seconds: float) -> list[Row]:
        peer = await Peer.open(port)
        peer.write(frame("CONNECT", {"accept-version": "1.2", "host": "localhost", "heart-beat": asked}))
        begun = time.monotonic()
        answer = show(await peer.next(5))
        closed = None
        reading = asyncio.ensure_future(peer.next(seconds))
        while not reading.done() and time.monotonic() - begun < seconds:
            if beating:
                peer.write(b"\n")
            await asyncio.wait({reading}, timeout=0.3)
        got = await reading
        if got is not None:
            closed = time.monotonic() - begun
        name = f"asked {asked}, client {'beats' if beating else 'silent'}"
        gaps = [b - a for a, b in zip(peer.beats, peer.beats[1:])]
        peer.close()
        measured = f"{len(peer.beats)} beats in {seconds:.0f} s"
        if gaps:
            measured += f", gaps {min(gaps) * 1000:.0f} to {max(gaps) * 1000:.0f} ms"
        if closed is not None:
            measured += f"; {show(got)[:60]} after {closed:.1f} s"
        return [
            ("heart-beat", name, answer),
            ("heart-beat", name + ", beats", "yes" if gaps else "no"),
            ("heart-beat", name + ", closed", "no" if closed is None else "yes"),
            ("~heart-beat", name, measured),
        ]

    cases = [("0,0", False), ("0,1000", False), ("1000,1000", True), ("1000,0", False), ("500,0", True)]
    groups = await asyncio.gather(*(one(asked, beating, 12) for asked, beating in cases))
    return [row for group in groups for row in group]


async def messages(port: int) -> list[Row]:
    """What a SEND becomes, for a subscriber of each version; one line when the versions change nothing."""
    answers: dict[str, dict[str, str]] = {}
    long = b"x" * 3000
    bodies = {
        "text": ({}, b"hello"),
        "text with content-length": ({"content-length": "5"}, b"hello"),
        "empty": ({}, b""),
        "UTF-8": ({}, "\u00e9t\u00e9 \u4f60\u597d".encode()),  # characters of two and of three bytes
        "NUL inside, content-length": ({"content-length": "5"}, b"he\0lo"),
        "3000 bytes": ({}, long),
        "headers of its own": ({"content-id": "a_1", "start at": "1.5", "content-type": "utterance"}, b"x"),
        "header escaped": ({"note": "a\\cb\\\\c\\nd"}, b"x"),
        "header with a bare colon": ({"note": "a:b"}, b"x"),
        "header with spaces around": ({"note": " a "}, b"x"),
        "header empty": ({"note": ""}, b"x"),
        "header not ASCII": ({"note": "é"}, b"x"),
        "priority and expires": ({"priority": "7", "expires": "0"}, b"x"),
        "persistent": ({"persistent": "true"}, b"x"),
        "receipt": ({"receipt": "77"}, b"x"),
        "message-id and timestamp given": ({"message-id": "mine", "timestamp": "5"}, b"x"),
    }
    readers = {}
    for version in ("1.0", "1.1", "1.2"):
        try:
            readers[version] = await Peer.connected(port, version)
        except Refused:
            continue
        await readers[version].subscribe("probe.messages")
    for sender in ("1.1", "1.2"):
        peer = await Peer.connected(port, sender)
        for name, (headers, body) in bodies.items():
            peer.write(frame("SEND", {"destination": "/topic/probe.messages"} | headers, body))
            for version, reader in readers.items():
                answers.setdefault(name, {})[f"{sender} to {version}"] = show(await reader.next())
            if "receipt" in headers:
                answers.setdefault(name + ", for the sender", {})[sender] = show(await peer.next())
        both = [("destination", "/topic/probe.messages"), ("note", "first"), ("note", "second")]
        peer.write(frame("SEND", both, b"x"))
        for version, reader in readers.items():
            answers.setdefault("header twice", {})[f"{sender} to {version}"] = show(await reader.next())
        answers.setdefault("left for the sender", {})[sender] = showed(await peer.all())
        peer.close()
    for reader in readers.values():
        reader.close()
    rows = []
    for name, by_versions in answers.items():
        if len(set(by_versions.values())) == 1:
            by_versions = {"every version": next(iter(by_versions.values()))}
        rows += [("message", f"{name}, {versions}", answer) for versions, answer in by_versions.items()]
    return rows


async def subscriptions(port: int) -> list[Row]:
    """What a subscription is answered, then what it gets of a message sent by another client."""

    async def case(title: str, topic: str, *frames: bytes, version: str = "1.2", sends: int = 1) -> list[Row]:
        try:
            peer = await Peer.connected(port, version)
        except Refused as answer:
            return [("subscription", title, show(answer.args[0]))]
        for data in frames:
            peer.write(data)
        first = await peer.all()
        rows = [("subscription", title, showed(first))]
        if not first or first[-1][0] != "CLOSED":
            other = await Peer.connected(port)
            for n in range(sends):
                other.write(frame("SEND", {"destination": topic}, b"m%d" % n))
            rows.append(("subscription", title + ", then a message", showed(await peer.all())))
            other.close()
        peer.close()
        return rows

    async def early() -> list[Row]:
        sender = await Peer.connected(port)
        sender.write(frame("SEND", {"destination": "/topic/probe.early", "receipt": "1"}, b"before"))
        await sender.next()
        late = await Peer.connected(port)
        await late.subscribe("probe.early")
        rows = [("subscription", "message sent before", showed(await late.all()))]
        sender.close()
        late.close()
        return rows

    async def own() -> list[Row]:
        peer = await Peer.connected(port)
        await peer.subscribe("probe.own")
        peer.write(frame("SEND", {"destination": "/topic/probe.own"}, b"mine"))
        rows = [("subscription", "own message", showed(await peer.all()))]
        peer.close()
        return rows

    def sub(topic: str, **headers: str) -> bytes:
        return frame("SUBSCRIBE", {"destination": topic} | headers)

    def unsub(**headers: str) -> bytes:
        return frame("UNSUBSCRIBE", headers)

    t = [f"/topic/probe.s{n}" for n in range(16)]
    groups = await asyncio.gather(
        case("id and ack", t[0], sub(t[0], id="a", ack="auto")),
        case("receipt", t[1], sub(t[1], id="a", receipt="9")),
        case("no id, 1.0", t[2], sub(t[2]), version="1.0"),
        case("no id, 1.1", t[3], sub(t[3]), version="1.1"),
        case("no id, 1.2", t[4], sub(t[4])),
        case("two ids on one topic", t[5], sub(t[5], id="a"), sub(t[5], id="b")),
        case("one id twice", t[6], sub(t[6], id="a"), sub(t[6], id="a")),
        case("one id on two topics, the first", t[7], sub(t[7], id="a"), sub(t[7] + "b", id="a")),
        case("one id on two topics, the second", t[8] + "b", sub(t[8], id="a"), sub(t[8] + "b", id="a")),
        case("no destination", t[9], frame("SUBSCRIBE", {"id": "a"})),
        case("ack:client, never acknowledged", t[10], sub(t[10], id="a", ack="client"), sends=3),
        case("ack unknown", t[11], sub(t[11], id="a", ack="maybe")),
        case("unsubscribed", t[12], sub(t[12], id="a"), unsub(id="a", receipt="u")),
        case("unsubscribed by destination, 1.0", t[13], sub(t[13]), unsub(destination=t[13]), version="1.0"),
        case("unsubscribe unknown", t[14], unsub(id="zz", receipt="u")),
        case("name without /topic/", "probe.bare", sub("probe.bare", id="a")),
        case("queue", "/queue/probe.q", sub("/queue/probe.q", id="a")),
        case("other case", "/topic/probe.case", sub("/topic/PROBE.case", id="a")),
        case("wildcard >", "/topic/probe.many.x.y", sub("/topic/probe.many.>", id="a")),
        case("wildcard *", "/topic/probe.w.z", sub("/topic/probe.*.z", id="a")),
        case("two topics with a comma", t[15] + "," + t[15] + "b", sub(t[15], id="a")),
        early(),
        own(),
    )
    return [row for group in groups for row in group]


async def errors(port: int) -> list[Row]:
    to = {"destination": "/topic/probe.errors"}

    async def case(title: str, data: bytes, connect: bool = True) -> list[Row]:
        peer = await (Peer.connected(port) if connect else Peer.open(port))
        peer.write(data)
        rows = [("error", title, showed(await peer.all()))]
        # Is the connection still good?
        peer.write(frame("SEND", to | {"receipt": "alive"}, b"x"))
        rows.append(("error", title + ", then a SEND", showed(await peer.all())))
        peer.close()
        return rows

    in_transaction = (frame("BEGIN", {"transaction": "t"}) + frame("SEND", to | {"transaction": "t"}, b"x")
                      + frame("COMMIT", {"transaction": "t", "receipt": "c"}))
    groups = await asyncio.gather(
        case("SEND without destination", frame("SEND", {}, b"x")),
        case("SEND without destination, receipt", frame("SEND", {"receipt": "1"}, b"x")),
        case("SEND before CONNECT", frame("SEND", to, b"x"), connect=False),
        case("unknown command", frame("HELLO", to)),
        case("header without colon", b"SEND\ndestination:/topic/probe.errors\nnocolon\n\nx\0"),
        case("content-length not a number", frame("SEND", to | {"content-length": "abc"}, b"x")),
        case("content-length too short", frame("SEND", to | {"content-length": "1"}, b"xyz")),
        case("ACK of nothing", frame("ACK", {"id": "nope"})),
        case("undefined escape", frame("SEND", to | {"note": "a\\tb"}, b"x")),
        case("line breaks between frames", b"\n\n" + frame("SEND", to, b"x") + b"\n"),
        case("DISCONNECT with receipt", frame("DISCONNECT", {"receipt": "bye"})),
        case("DISCONNECT without receipt", frame("DISCONNECT")),
        case("transaction", in_transaction),
        case("not STOMP", b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n", connect=False),
    )
    return [row for group in groups for row in group]


async def fan_out(port: int) -> list[Row]:
    """Order and completeness: 3 readers, 2 writers of 2000 messages each."""
    readers = [await Peer.connected(port, version) for version in ("1.1", "1.2", "1.2")]
    for reader in readers:
        await reader.subscribe("probe.fan")
    writers = [await Peer.connected(port) for _ in range(2)]

    async def write(who: int, peer: Peer) -> None:
        for n in range(2000):
            peer.write(frame("SEND", {"destination": "/topic/probe.fan"}, b"%d %d" % (who, n)))
            await peer.writer.drain()

    async def read(peer: Peer) -> list[tuple[int, int]]:
        return [tuple(map(int, got[2].split())) for got in await peer.all(2)]

    *got, _, _ = await asyncio.gather(*map(read, readers), *(write(i, w) for i, w in enumerate(writers)))
    rows = []
    for i, seen in enumerate(got):
        ordered = all([n for w, n in seen if w == who] == list(range(2000)) for who in (0, 1))
        rows.append(("fan-out", f"reader {i}", f"{len(seen)} of 4000, each writer's in order: {ordered}"))
    rows.append(("fan-out", "readers agree on the order between writers", str(got[0] == got[1] == got[2])))
    for peer in readers + writers:
        peer.close()
    return rows


async def sizes(port: int) -> list[Row]:
    rows = []
    reader, writer = await Peer.connected(port), await Peer.connected(port)
    await reader.subscribe("probe.sizes")
    for mega in (1, 16, 64):
        body = bytes(range(256)) * (mega * 4096)
        writer.write(frame("SEND", {"destination": "/topic/probe.sizes", "content-length": str(len(body))}, body))
        begun = time.monotonic()
        got = await reader.next(20)
        same = got is not None and got[2] == body
        rows.append(("size", f"{mega} MiB", f"arrived whole: {same}"))
        rows.append(("~size", f"{mega} MiB", f"{(time.monotonic() - begun) * 1000:.0f} ms"))
        if not same:
            rows.append(("size", f"{mega} MiB, writer", showed(await writer.all())))
            break
    reader.close()
    writer.close()
    return rows


async def latency(port: int) -> list[Row]:
    """From SEND to MESSAGE, on one machine: a frame of the face every 5 ms."""
    reader, writer = await Peer.connected(port), await Peer.connected(port)
    await reader.subscribe("probe.latency")
    body = b"\n" + b"0 1 " * 35 + b"\n5786 " + b"-11 " * 35 + b"\n"
    delays = []
    for _ in range(600):
        begun = time.perf_counter()
        writer.write(frame("SEND", {"destination": "/topic/probe.latency"}, body))
        await reader.next(5)
        delays.append((time.perf_counter() - begun) * 1000)
        await asyncio.sleep(0.005)
    delays.sort()
    reader.close()
    writer.close()
    at = {name: delays[int(len(delays) * q)] for name, q in (("p50", 0.5), ("p99", 0.99))} | {"max": delays[-1]}
    return [("~latency", "600 face frames, ms", ", ".join(f"{k} {v:.2f}" for k, v in at.items()))]


async def stalled(port: int, mega: int) -> list[Row]:
    """A reader that stops reading: are the writer and the other reader held up, and what does it get in the end?"""
    lazy = await Peer.open(port, limit=2**16)
    lazy.write(frame("CONNECT", {"accept-version": "1.2", "host": "localhost"}))
    await lazy.next(5)
    good, writer = await Peer.connected(port), await Peer.connected(port)
    topic = f"probe.stalled{mega}"
    await lazy.subscribe(topic)
    await good.subscribe(topic)
    body, count = b"f" * 1000, mega * 1000
    longest = 0.0

    async def write() -> int:
        nonlocal longest
        for n in range(count):
            writer.write(frame("SEND", {"destination": f"/topic/{topic}"}, b"%08d" % n + body))
            begun = time.monotonic()
            try:
                await asyncio.wait_for(writer.writer.drain(), 5)
            except (asyncio.TimeoutError, ConnectionError):
                return n
            longest = max(longest, time.monotonic() - begun)
        return count

    async def read(peer: Peer) -> list[int]:
        return [int(got[2][:8]) for got in await peer.all(3) if got[0] == "MESSAGE"]

    begun = time.monotonic()
    written, seen = await asyncio.gather(write(), read(good))
    took = time.monotonic() - begun - 3
    late = await read(lazy)
    for peer in (lazy, good, writer):
        peer.close()
    title = f"{count} messages of 1 kB"
    return [
        ("stalled reader", f"{title}, written", f"{written}"),
        ("stalled reader", f"{title}, the other reader", f"{len(seen)}, in order: {seen == sorted(seen)}"),
        ("~stalled reader", f"{title}, the stalled one afterwards", f"{len(late)}, in order: {late == sorted(late)}"),
        ("~stalled reader", f"{title}, time", f"{took:.1f} s, longest wait of the writer {longest * 1000:.0f} ms"),
    ]


async def gone(port: int) -> list[Row]:
    """A reader whose connection breaks without a DISCONNECT."""
    broken, good, writer = [await Peer.connected(port) for _ in range(3)]
    await broken.subscribe("probe.gone")
    await good.subscribe("probe.gone")
    broken.writer.transport.abort()
    for n in range(50):
        writer.write(frame("SEND", {"destination": "/topic/probe.gone"}, b"%d" % n))
    got = await good.all()
    answer = showed(await writer.all())
    good.close()
    writer.close()
    return [("gone", "the other reader", f"{len(got)} of 50"), ("gone", "the writer", answer)]


async def fml_with_length(port: int) -> list[Row]:
    fml = (ROOT / "tests/fml/01-salutation.xml").read_text(encoding="utf-8")
    peer = await Peer.connected(port)
    await peer.subscribe("greta.output.feedback.BML")
    rows = []
    for name, with_length in (("with", True), ("without", False)):
        body = re.sub(r"<fml-apml[^>]*>", f'<fml-apml id="probe-{name}">', fml, count=1).encode()
        fields = {"destination": "/topic/greta.input.FML", "content-id": f"probe-{name}"}
        if with_length:
            fields["content-length"] = str(len(body))
        peer.write(frame("SEND", fields, body))
        kinds = []
        while (got := await peer.next(8)) is not None:
            fields = dict(got[1])
            kinds.append(next((v for v in fields.values() if v in ("start", "end", "dead", "stopped")), "?"))
            if kinds[-1] in ("end", "dead"):
                break
        rows.append(("greta", f"FML {name} content-length", " ".join(kinds) or "no feedback"))
    peer.close()
    return rows


async def probe(port: int, greta: bool) -> list[Row]:
    # What only looks at answers runs together; what measures time or load runs alone.
    groups = list(await asyncio.gather(
        *(ask(port) for ask in (versions, heartbeats, messages, subscriptions, errors, gone))))
    for ask in (latency, fan_out, sizes):  # the delays before anything heavy
        groups.append(await ask(port))
    for mega in (2, 40):
        groups.append(await stalled(port, mega))
    if greta:
        groups.append(await fml_with_length(port))
    return [row for group in groups for row in group]


def read_table(path: Path) -> list[Row]:
    lines = path.read_text(encoding="utf-8").splitlines()[1:]
    return [tuple(line.split("\t")) for line in lines]


def comparable(rows: list[Row], greta: bool) -> dict[tuple[str, str], tuple[str, str]]:
    """The answer to each question, first without what may differ, then as it was."""
    answers = {}
    for scenario, case, answer in rows:
        if scenario.startswith("~") or (scenario == "greta" and not greta):
            continue
        cases = [case]
        if scenario == "message" and "for the sender" not in case:
            # One line for every version, or one for each, depending on the broker; 1.0 is not compared.
            name, _, versions = case.rpartition(", ")
            if versions == "every version":
                cases = [f"{name}, {a} to {b}" for a in ("1.1", "1.2") for b in ("1.1", "1.2")]
            elif versions.endswith("to 1.0"):
                continue
        frames = []
        for one in answer.split(" ## "):
            command, *fields = one.split(" | ")
            allowed = ("server:", "expires:0", "priority:4", "timestamp:")  # not in the Rust broker, or its name
            if command == "ERROR":  # another text, and no body
                allowed, fields = ("message:", "content-type:"), fields[:-1]
            frames.append([command, *(field for field in fields if not field.startswith(allowed))])
        answers |= {(scenario, one): (repr(frames), answer) for one in cases}
    return answers


def differences(ours: list[Row], theirs: list[Row], greta: bool = False) -> list[tuple[str, str, str, str]]:
    """Scenario, case and both answers wherever they differ."""
    a, b = comparable(ours, greta), comparable(theirs, greta)
    missing = "", "missing"
    questions = dict.fromkeys([*b, *a])  # in the order of the tables
    pairs = [(question, a.get(question, missing), b.get(question, missing)) for question in questions]
    return [(*question, one[1], other[1]) for question, one, other in pairs if one[0] != other[0]]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--port", type=int, default=61613)
    parser.add_argument("--greta", action="store_true", help="also ask Greta's FML receiver")
    parser.add_argument("--out", type=Path, help="write the table there instead of printing it")
    parser.add_argument("--against", type=Path, help="print where the answers differ from this table")
    args = parser.parse_args()
    rows = asyncio.run(probe(args.port, args.greta))
    text = "scenario\tcase\tanswer\n" + "".join("\t".join(row) + "\n" for row in rows)
    if args.out:
        args.out.write_text(text, encoding="utf-8")
        print(f"{len(rows)} answers in {args.out}")
    elif not args.against:
        print(text, end="")
    if args.against:
        found = differences(rows, read_table(args.against), args.greta)
        for scenario, case, one, other in found:
            print(f"{scenario}: {case}\n    here:  {one}\n    there: {other}")
        print(f"{len(found)} differences from {args.against}")
        return 1 if found else 0
    return 0


if __name__ == "__main__":
    sys.exit(main())
