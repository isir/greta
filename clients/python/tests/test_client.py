import asyncio

import pytest

from greta_client.client import GretaClient, check_request_id

FAP = "/topic/semaine.data.synthesis.lowlevel.video.FAP"
FEEDBACK = "/topic/greta.output.feedback.BML"


class FakeConn:
    def __init__(self):
        self.sent = []

    def send(self, destination, body, headers):
        self.sent.append((destination, body, headers))

    def is_connected(self):
        return False


def make_client():
    c = GretaClient()
    c._conn = FakeConn()
    c._loop = asyncio.get_running_loop()
    return c


def feedback(c, rid, kind, t="1000"):
    c._handle({"destination": FEEDBACK, "feedback-id": rid, "feedback-type": kind, "feedback-time": t}, b"")


def fap(c, rid):
    c._handle({"destination": FAP, "content-id": rid + "_123"}, b"\n1 1 \n25 3 4 \n")


@pytest.mark.parametrize("rid", ["", "a_b", "a b", "py-stop", "RENEW-1"])
def test_bad_request_ids(rid):
    with pytest.raises(ValueError):
        check_request_id(rid)


async def test_speak_sets_id_and_header():
    c = make_client()
    rid = await c.speak("<fml-apml><bml/></fml-apml>")
    dest, body, headers = c._conn.sent[0]
    assert dest == "/topic/greta.input.FML"
    assert headers == {"content-id": rid}
    assert f'id="{rid}"'.encode() in body
    with pytest.raises(ValueError):
        await c.speak("<fml-apml/>", rid)


async def test_events_and_frames():
    c = make_client()
    starts, ends = [], []
    c.on_speech_start(starts.append)
    c.on_speech_end(ends.append)
    rid = await c.speak("<fml-apml/>")
    frames = []

    async def read():
        async for f in c.frames():
            frames.append(f)

    task = asyncio.create_task(read())
    await asyncio.sleep(0)
    feedback(c, "someone-else", "start")
    feedback(c, rid, "start")
    fap(c, rid)
    fap(c, "someone-else")
    feedback(c, rid, "end", "2000")
    await asyncio.sleep(0)
    task.cancel()
    assert [e.type for e in starts] == ["start"] and ends[0].type == "end"
    assert len(frames) == 1 and frames[0].values.tolist() == [0, 3, 4]
    assert (await c.wait(rid, 1)).t == 2.0


async def test_stop_during_planning_hides_start_and_frames():
    c = make_client()
    starts, ends = [], []
    c.on_speech_start(starts.append)
    c.on_speech_end(ends.append)
    rid = await c.speak("<fml-apml/>")
    assert await c.stop() == [rid]
    assert c._conn.sent[-1][0] == "/topic/greta.input.cancel" and c._conn.sent[-1][1] == rid.encode()
    assert await c.stop() == []
    feedback(c, rid, "start")
    feedback(c, rid, "stopped")
    assert starts == [] and ends == []
    assert (await c.wait(rid, 1)).type == "stopped"


async def test_stop_while_speaking_reports_stopped():
    c = make_client()
    ends = []
    c.on_speech_end(ends.append)
    rid = await c.speak("<fml-apml/>")
    feedback(c, rid, "start")
    await c.stop(rid)
    fap(c, rid)
    feedback(c, rid, "stopped")
    assert [e.type for e in ends] == ["stopped"]


async def test_dead_ends_the_wait():
    c = make_client()
    rid = await c.speak("<fml-apml/>")
    await c.stop(rid)
    feedback(c, rid, "dead", "1500")
    event = await c.wait(rid, 1)
    assert (event.type, event.t) == ("dead", 1.5)


async def test_dead_before_the_start_fires_no_callback():
    c = make_client()
    ends = []
    c.on_speech_end(ends.append)
    # Queued behind another one, then swept away by a request that replaces both.
    rid = await c.speak("<fml-apml/>")
    feedback(c, rid, "dead")
    assert ends == []
    assert (await c.wait(rid, 1)).type == "dead"
    assert await c.stop() == []


async def test_async_callback():
    c = make_client()
    got = asyncio.Event()

    async def on_start(e):
        got.set()

    c.on_speech_start(on_start)
    rid = await c.speak("<fml-apml/>")
    feedback(c, rid, "start")
    await asyncio.wait_for(got.wait(), 1)


async def test_slow_reader_drops_oldest_and_counts():
    c = GretaClient(queue_size=2)
    c._conn = FakeConn()
    c._loop = asyncio.get_running_loop()
    rid = await c.speak("<fml-apml/>")
    reader = asyncio.ensure_future(c.frames().__anext__())
    await asyncio.sleep(0)
    fap(c, rid)
    await asyncio.sleep(0)
    assert reader.done()
    for _ in range(5):
        fap(c, rid)
    assert c.dropped == {"frames": 3, "audio": 0}
