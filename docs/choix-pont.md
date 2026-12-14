# Choice of the Python ↔ Greta bridge (phase 2.1)

Date: 2026-12-11. Decision: **ActiveMQ over STOMP**, with two Java modules (embedded broker, cancel).
Not final: the bridge will be hidden behind the Greta plugin of greta-lab (phase 5).

## Need

A Python client must: send an FML, know when Greta starts and stops speaking, receive the FAP/BAP frames and the
audio, stop Greta in the middle of a sentence (turn taking), chain several FMLs without restarting Greta, and
later run in WSL2 / CI. **Latency matters** (turn taking).

## Method

Both options tried with the same checklist on `minimal-headless` (Windows 11, JDK 8, Azure TTS,
FML `bin/Examples/DemoEN/1-Welcome.xml`, 6.2 s of speech), timings measured on the Python side.
Code, raw results and detailed notes are on the trial branches (not merged):

- `test/pont-thrift`: `trials/thrift-bridge/NOTES.md`, config `minimal-headless-thrift`,
  module `CancelableFMLReceiver` (cancel feasibility test).
- `test/pont-activemq`: `trials/activemq-bridge/NOTES.md`, config `minimal-headless-activemq`,
  module `EmbeddedBroker`.

What the two options use:

- **Thrift**: `Thrift FML Receiver` (Greta = server), `Thrift FAP/BAP/Audio Sender` (Greta = client of servers
  run by Python), libthrift 0.13.0. Python: thriftpy2 (or thrift + generated code).
- **ActiveMQ**: embedded broker, `ActiveMQ FML Receiver`, `FAP/BAP/Audio Sender`, `BML Callbacks Sender`
  (topics). Python: `stomp.py` over STOMP (MQTT 3.1.1 drops the JMS properties that link messages to requests).

## Checklist

| # | Test | Thrift | ActiveMQ |
|---|---|---|---|
| 1 | Python sends an FML → Greta plays it | ✅ synchronous call, blocks ≈ 2.5 s (planning + TTS) | ✅ asynchronous publish; Greta handles FMLs **one at a time** |
| 2 | Speech start / end | ⚠️ no event; derivable from the audio message (±50 ms). Java needed for real events | ✅ `start`, `end`, `stopped` callbacks with the request id (existing module) |
| 3 | FAP frames | ✅ 1 frame/message, real time; identical to the Frame Recorder | ✅ same (text) |
| 4 | BAP frames | ✅ same | ✅ same |
| 5 | Audio | ✅ full WAV at the speech onset | ✅ raw PCM + format + onset time, at the speech onset |
| 6 | `stop()` mid-sentence | ⚠️ empty `replace` FML: face stops, **body continues** to the end; ineffective during planning. **With a cancel module: full stop** (face, body, Greta's audio), also during planning | ⚠️ same Greta behaviour; `stopped` callback 1.8 ms after the stop. During planning: face cancelled, body plays. Cancel module to port |
| 7 | Several FMLs without restarting | ✅ ~45 FMLs | ✅ 10 FMLs |
| 8 | WSL2 | ⏳ not tested; Greta must reach Python's servers | ⏳ not tested; Python only connects out to the broker |
| 9 | New Java | none to connect; callback sender for #2; cancel module for #6 (written, tested) | `EmbeddedBroker` to connect (written: OpenWire + STOMP, no `cmd.exe`); cancel module for #6 |

## Measurements (no target yet)

| | Thrift | ActiveMQ |
|---|---|---|
| FML sent → speech onset (warm) | 2.42–2.77 s | 2.50–2.93 s |
| of which Azure TTS (subprocess per utterance) | ≈ 2.6 s | ≈ 2.6 s |
| Transport Java → Python, per frame | ~1 ms | 0.5–0.6 ms median (p95 1.2) |
| Python cost per message | decoding 20–64 µs | text parsing 12–34 µs |
| Frame lead (scheduled − arrival), median / worst | FAP −20 / −67 ms, BAP −8 / −78 ms | FAP −20 / −43 ms, BAP −8 / −36 ms |
| Audio arrival vs onset | −13 to −48 ms | −10 to −21 ms |

The difference in onset between the two is Azure's variability. **The bridge costs under a millisecond; the
latency is the TTS's.** Frames are sent by Greta at the moment it plays them (0–80 ms late on arrival): a
renderer on the Python side must buffer ~100 ms.

## Decision

**ActiveMQ over STOMP**, for the Python client:

1. Native start/end/stopped events (no Java), central for turn taking.
2. Python only opens outgoing connections: simpler for WSL2, CI, a remote Greta (with Thrift, Greta connects to
   three servers run by Python).
3. Several subscribers on the same streams (client, logger, greta-lab) without extra code.
4. Equivalent Java effort: embedded broker (done) + cancel module (to port from the Thrift trial), against a
   callback sender + cancel module for Thrift.
5. Plain-text protocol, one pure-Python dependency, nothing to compile or generate.

Thrift stays as is for Unity (`minimal-visual`); nothing changes there.

**Known downside:** Greta's ActiveMQ FML Receiver processes FMLs one at a time. A sentence sent while another is
being planned waits up to the TTS time (~2.6 s today). To watch for turn taking; reduced by a faster TTS. The
cancel module will have its own topic so that a cancel is not queued behind planning.

## Consequences

- **Embedded broker**: module `EmbeddedBroker` (OpenWire 61616 for Greta's modules, STOMP 61613 for clients),
  replaces `ActiveMQ Broker` / `BrokerFrame` in the configs used by the client.
- **Full stop**: cancel module for ActiveMQ, based on `CancelableFMLReceiver`: keeps the `ID` object of each
  request (performers compare IDs by reference), cancels through `cancelSignalsById` on the Realizer (face,
  body), an empty `replace` FML (lips), a `replace` silence to the character (audio). To add: return to rest
  pose after a cancel (the body currently freezes in its last pose). No change to the Planner / Realizer.
- **Client (2.2)**: STOMP, request ids generated by the client and **never containing `stop` or `renew`**
  (special branch of the Realizer), callbacks filtered by request id, client-side timeout (Azure can hang ~60 s).
- **Latency**: the real lever is the TTS. Azure used to be launched in a subprocess via `conda` for every
  utterance (FML sent → speech start ≈ 2.5–2.9 s). It now runs in one long-lived Python worker
  (`bin/Common/Data/AzureTTS/azuretts_server.py`, connection to Azure kept open): ≈ 0.6–1.1 s.
