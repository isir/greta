# greta-client

Python client for Greta over ActiveMQ/STOMP: send an FML, get back the face (FAP), body (BAP) and audio Greta produces, be told when the speech starts and ends, stop it. Choice of the bridge: `docs/choix-pont.md`.

## Install

Python is managed with [uv](https://docs.astral.sh/uv/) only (no `pip install`). From the repository root:

```
uv sync          # creates .venv with the client, numpy and pytest (≈ 3 s)
```

## Greta side

Greta must run a config with the ActiveMQ modules (embedded broker, Cancelable FML Receiver, BML Callbacks Sender, FAP/BAP/audio senders):

```
run minimal-headless-activemq    # no rendering
run minimal-visual-activemq      # with Unity (gretaUnity in Play mode)
./run.sh minimal-headless-activemq   # Linux (WSL2 too): the demo and the tests work the same
```

Without an Azure key or network, start Greta with `GRETA_TTS_REPLAY=tests/tts`: the test FML then speak from recordings (other sentences give no audio). See `BUILD.md`, "Replayed TTS".

The broker listens on `localhost:61613` (STOMP) and `61616` (OpenWire). Wait for the AzureTTS worker to be ready (≈ 20 s after launch) before the first FML.

## Demo

```
uv run python -m greta_client.demo                          # bin/Examples/DemoEN/1-Welcome.xml
uv run python -m greta_client.demo tests/fml/04-geste-battement.xml --wav out.wav
uv run python -m greta_client.demo --stop-after 1.5         # stop Camille after 1.5 s
```

It prints the start and end events, the number of frames and the audio received.

To watch the test FML one by one in Unity: `uv run python tests/play.py` (see its docstring).

## API

```python
import asyncio
from greta_client import GretaClient, read_fml

async def main():
    async with GretaClient() as greta:            # host="localhost", port=61613
        greta.on_speech_start(lambda e: print("start", e.request_id))
        greta.on_speech_end(lambda e: print(e.type, e.request_id))   # "end" or "stopped"

        async def show_frames():
            async for f in greta.frames():         # Frame: kind "fap"/"bap", request_id, frame, t, mask, values
                ...

        task = asyncio.create_task(show_frames())
        rid = await greta.speak(read_fml("tests/fml/01-salutation.xml"))
        event = await greta.wait(rid, timeout=60)  # keep a timeout: TTS can hang
        task.cancel()

asyncio.run(main())
```

| Call | What it does |
|---|---|
| `await greta.speak(fml, request_id=None)` | Sends the FML (string), returns the request id (`gc-…`, or the one given). The id is written into the root element. |
| `await greta.stop(request_id=None)` | Stops one request, or every request still running. Face, body and audio stop; Camille goes back to rest. Returns the ids cancelled. |
| `await greta.wait(request_id, timeout=30)` | Waits for `end`, `stopped` or `dead` (stopped before it started), returns a `SpeechEvent(request_id, type, t)`. |
| `on_speech_start(cb)`, `on_speech_end(cb)` | Callbacks (plain or `async` functions) with a `SpeechEvent`. |
| `greta.frames()` | Async iterator of `Frame`. `mask` and `values` are numpy arrays indexed by the MPEG-4 parameter number (index 0 unused). `t` is on the Greta clock, 25 frames per second. |
| `greta.audio()` | Async iterator of `Audio(request_id, pcm, sample_rate, channels, sample_width, big_endian, start)`. One per speech; `start` is when Greta plays it. |
| `greta.dropped` | `{"frames": n, "audio": n}`: items thrown away because a reader was too slow (a warning is logged on the first one). |
| `read_fml(path)` | Reads an FML file as text (UTF-8). |

Each iterator gets every item from the moment it starts; a slow reader loses the oldest items (counted in `dropped`) instead of slowing Greta down.

## Notes

- Greta handles FML one after the other: a second `speak` waits for the first one to be prepared.
- A `<laugh>` alone ends without audio or animation: the minimal configs have no laugh synthesizer (its recorded data is not in the repository).
- Topics (`DEFAULT_TOPICS` in `client.py`): `greta.input.FML`, `greta.input.cancel`, `semaine.data.synthesis.lowlevel.video.FAP`, `BAP`, `audio`, `greta.output.feedback.BML`.

## Tests

```
uv run pytest                 # client unit tests, no Greta needed
uv run pytest tests/          # reference tests, need Greta (see BUILD.md)
```
