"""Asyncio client for Greta over the embedded ActiveMQ broker (STOMP)."""
from __future__ import annotations

import asyncio
import inspect
import logging
import time
import uuid
from collections import OrderedDict
from collections.abc import AsyncIterator, Callable
from typing import Any

import stomp

from .messages import (
    Audio,
    Frame,
    SpeechEvent,
    parse_audio,
    parse_feedback,
    parse_frames,
    request_id_of,
    set_fml_id,
)

log = logging.getLogger("greta_client")

DEFAULT_TOPICS = {
    "fml": "greta.input.FML",
    "cancel": "greta.input.cancel",
    "fap": "semaine.data.synthesis.lowlevel.video.FAP",
    "bap": "BAP",
    "audio": "audio",
    "feedback": "greta.output.feedback.BML",
}
_MAX_REMEMBERED = 200

SpeechCallback = Callable[[SpeechEvent], Any]


def new_request_id() -> str:
    return "gc-" + uuid.uuid4().hex[:12]


def check_request_id(request_id: str) -> None:
    low = request_id.lower()
    if not request_id or "_" in request_id or any(c.isspace() for c in request_id):
        raise ValueError(f"invalid request id {request_id!r}: empty, '_' or whitespace")
    if "stop" in low or "renew" in low:
        raise ValueError(f"invalid request id {request_id!r}: Greta treats 'stop'/'renew' specially")


class _Request:
    def __init__(self, loop: asyncio.AbstractEventLoop):
        self.done: asyncio.Future[SpeechEvent] = loop.create_future()
        self.started = False
        self.cancelled = False


class _Listener(stomp.ConnectionListener):
    def __init__(self, client: GretaClient):
        self.client = client

    def on_message(self, frame):
        self.client._from_thread(self.client._handle, dict(frame.headers), frame.body)

    def on_disconnected(self):
        self.client._from_thread(self.client._on_disconnected)


class GretaClient:
    def __init__(self, host: str = "localhost", port: int = 61613, connect_timeout: float = 30.0,
                 topics: dict[str, str] | None = None, queue_size: int = 2000):
        self.host, self.port = host, port
        self.connect_timeout = connect_timeout
        self.topics = DEFAULT_TOPICS | (topics or {})
        self.queue_size = queue_size
        self._kind_by_dest = {f"/topic/{v}": k for k, v in self.topics.items()}
        self._conn: stomp.Connection | None = None
        self._loop: asyncio.AbstractEventLoop | None = None
        self._requests: OrderedDict[str, _Request] = OrderedDict()
        self._on_start: list[SpeechCallback] = []
        self._on_end: list[SpeechCallback] = []
        self._frame_queues: set[asyncio.Queue] = set()
        self._audio_queues: set[asyncio.Queue] = set()
        self._closing = False
        self.dropped = {"frames": 0, "audio": 0}

    async def __aenter__(self) -> GretaClient:
        await self.connect()
        return self

    async def __aexit__(self, *exc) -> None:
        await self.close()

    async def connect(self) -> None:
        self._loop = asyncio.get_running_loop()
        await self._loop.run_in_executor(None, self._connect_blocking)

    def _connect_blocking(self) -> None:
        deadline = time.monotonic() + self.connect_timeout
        while True:
            conn = stomp.Connection([(self.host, self.port)], auto_decode=False, auto_content_length=False)
            conn.set_listener("greta", _Listener(self))
            try:
                conn.connect(wait=True)
                break
            except stomp.exception.ConnectFailedException:
                if time.monotonic() > deadline:
                    raise ConnectionError(f"no STOMP broker at {self.host}:{self.port}") from None
                time.sleep(1)
        for i, kind in enumerate(("fap", "bap", "audio", "feedback")):
            conn.subscribe(f"/topic/{self.topics[kind]}", id=str(i), ack="auto")
        self._conn = conn

    async def close(self) -> None:
        conn, self._conn = self._conn, None
        self._closing = True
        if conn is not None and conn.is_connected():
            await asyncio.get_running_loop().run_in_executor(None, conn.disconnect)

    def on_speech_start(self, callback: SpeechCallback) -> None:
        self._on_start.append(callback)

    def on_speech_end(self, callback: SpeechCallback) -> None:
        """Called with type "end" or "stopped"; only for requests whose start was reported."""
        self._on_end.append(callback)

    async def speak(self, fml: str, request_id: str | None = None) -> str:
        request_id = request_id or new_request_id()
        check_request_id(request_id)
        if request_id in self._requests:
            raise ValueError(f"request id {request_id!r} already used")
        self._remember(request_id, _Request(asyncio.get_running_loop()))
        self._send("fml", set_fml_id(fml, request_id).encode("utf-8"), request_id)
        return request_id

    async def stop(self, request_id: str | None = None) -> list[str]:
        """Cancel one request, or every request not finished yet. Returns the cancelled ids."""
        ids = [request_id] if request_id else list(self._requests)
        cancelled = []
        for rid in ids:
            req = self._requests.get(rid)
            if req is None or req.done.done() or req.cancelled:
                continue
            req.cancelled = True
            self._send("cancel", rid.encode("utf-8"), rid)
            cancelled.append(rid)
        return cancelled

    async def wait(self, request_id: str, timeout: float | None = 30.0) -> SpeechEvent:
        """Wait for the "end", "stopped" or "dead" (stopped before it started) event. TTS can hang: keep a timeout."""
        return await asyncio.wait_for(asyncio.shield(self._requests[request_id].done), timeout)

    async def frames(self) -> AsyncIterator[Frame]:
        async for item in self._subscribe(self._frame_queues):
            yield item

    async def audio(self) -> AsyncIterator[Audio]:
        async for item in self._subscribe(self._audio_queues):
            yield item

    async def _subscribe(self, queues: set[asyncio.Queue]) -> AsyncIterator[Any]:
        q: asyncio.Queue = asyncio.Queue(self.queue_size)
        queues.add(q)
        try:
            while True:
                yield await q.get()
        finally:
            queues.discard(q)

    def _send(self, kind: str, body: bytes, request_id: str) -> None:
        if self._conn is None:
            raise ConnectionError("not connected")
        self._conn.send(f"/topic/{self.topics[kind]}", body, headers={"content-id": request_id})

    def _remember(self, request_id: str, req: _Request) -> None:
        self._requests[request_id] = req
        while len(self._requests) > _MAX_REMEMBERED:
            self._requests.popitem(last=False)

    def _from_thread(self, fn, *args) -> None:
        if self._loop is not None and not self._loop.is_closed():
            self._loop.call_soon_threadsafe(fn, *args)

    def _handle(self, headers: dict[str, str], body: bytes) -> None:
        kind = self._kind_by_dest.get(headers.get("destination", ""))
        try:
            if kind == "feedback":
                self._handle_feedback(parse_feedback(headers))
                return
            if kind not in ("fap", "bap", "audio"):
                return
            rid = request_id_of(headers.get("content-id", ""))
            req = self._requests.get(rid)
            if req is None or req.cancelled:
                return
            if kind == "audio":
                self._publish("audio", self._audio_queues, parse_audio(headers, body))
            else:
                for f in parse_frames(kind, body.decode("utf-8"), rid):
                    self._publish("frames", self._frame_queues, f)
        except Exception:
            log.exception("bad %s message", kind)

    def _handle_feedback(self, event: SpeechEvent) -> None:
        req = self._requests.get(event.request_id)
        if req is None or req.done.done():
            return
        if event.type == "start":
            if not req.cancelled and not req.started:
                req.started = True
                self._fire(self._on_start, event)
        elif event.type in ("end", "stopped", "dead"):
            req.done.set_result(event)
            if req.started:
                self._fire(self._on_end, event)

    def _on_disconnected(self) -> None:
        if self._closing:
            return
        log.error("disconnected from the broker")
        for req in self._requests.values():
            if not req.done.done():
                req.done.set_exception(ConnectionError("disconnected from the broker"))

    def _fire(self, callbacks: list[SpeechCallback], event: SpeechEvent) -> None:
        for cb in callbacks:
            try:
                result = cb(event)
                if inspect.isawaitable(result):
                    asyncio.ensure_future(result)
            except Exception:
                log.exception("speech callback failed")

    def _publish(self, stream: str, queues: set[asyncio.Queue], item: Any) -> None:
        for q in queues:
            if q.full():
                q.get_nowait()
                if not self.dropped[stream]:
                    log.warning("a %s reader is too slow: oldest items are dropped (see GretaClient.dropped)", stream)
                self.dropped[stream] += 1
            q.put_nowait(item)
