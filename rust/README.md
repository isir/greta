# Greta in Rust: a headless core and a window, without Java

An alternative next to the Java Greta, not a replacement: no Java module was removed, and `run.sh` and `run.bat` start
it as before. It is made of two programs and a window:

- **`greta-core`** does what the configuration `minimal-headless-activemq` does: FML in; audio, face frames (FAP), body
  frames (BAP) and feedback out, on the same topics of a STOMP broker on port 61613. The Python client
  (`clients/python`) and the reference tests (`tests/`) work with either. With options it also does the Java part of
  the MODIFF_VQ configuration. It runs on Windows, Linux and macOS and needs no JDK.
- **`greta-avatar`** turns those frames into the bones of Greta's Ogre characters, for
- **`renderer/godot`**, a window in Godot 4.8 that shows the agent and plays her voice.

What is ported follows the Java code method by method, and its results are compared with Java's: see "Tests". Where the
port does something else on purpose, it is listed under "Differences from Java"; what nobody has tried yet, under "Not
verified".

Contents: [Quick start](#quick-start) · [Speech](#speech) · [Options](#options) · [The window](#the-window) ·
[The configuration MODIFF_VQ](#the-configuration-modiff_vq) · [Differences from Java](#differences-from-java) ·
[Not verified](#not-verified) · [Code](#code) · [Tests](#tests)

## Quick start

Needed: Rust, stable (<https://rustup.rs>), and [uv](https://docs.astral.sh/uv/) for the Python client. All commands are
for the root of the repository.

```bash
cargo build --release --manifest-path rust/Cargo.toml -p greta-core
GRETA_TTS_REPLAY=tests/tts rust/target/release/greta-core
```

In PowerShell: `$env:GRETA_TTS_REPLAY = "tests/tts"; rust\target\release\greta-core.exe`.

It is ready when it prints `greta-core ready on 127.0.0.1:61613: …`; Ctrl+C ends it. `GRETA_TTS_REPLAY=tests/tts` makes
it speak the recorded sentences of the tests, without a key or a network. Then, in another terminal:

```bash
uv run python tests/play.py 01
```

Only one Greta at a time: if the port is taken, by a Java Greta for example, the core says so and does not start. To go
back to Java, stop the core and start `./run.sh minimal-headless-activemq`.

## Speech

The core takes the first of these that there is, and says at the start which one it is:

1. `GRETA_TTS_WORKER`: a program that speaks the protocol of `bin/Common/Data/AzureTTS/azuretts_server.py`;
2. `GRETA_TTS_REPLAY=<folder>`: recordings, such as `tests/tts`. A sentence without a recording is not spoken;
3. CereProc, if its library and the character's voice are on the computer;
4. Azure, through the same Python worker and key files as the Java Greta (`BUILD.md`, "AzureTTS").

`GRETA_TTS=cereproc` or `GRETA_TTS=azure` asks for one of the last two. If the voice cannot be had, the core says why and
does not start.

### CereProc

The voice is the one that the character's ini file names (`CEREPROC_LANG`, `CEREPROC_VOICE`). Library and voices are
looked for where Java has them; three variables name other places:

| | Default | Variable |
|---|---|---|
| Library | `bin/Common/Lib/External/cereproc/<system>/`; the repository has it for Windows only | `CEREPROC_SDK_DIR` (a folder) |
| Voice | `bin/Common/Data/CereProc/<language>-<Name>/`, ignored by git | `CEREPROC_VOICE` (a `.voice` file) |
| Licence | beside the voice | `CEREPROC_LICENSE` (a `.lic` file) |

Voices, licences and recordings of a voice are proprietary: never commit them. `GRETA_TTS_RECORD=<folder>` keeps what the
voice says; `GRETA_TTS=cereproc GRETA_TTS_REPLAY=<folder>` says it again without the library. A build with
`--no-default-features` has nothing of CereProc in it.

The code was compared with Java's module on a stand-in for the engine, **not yet on the real one**. To do that, on
Windows with the voices in place, JDK 8 in `JAVA_HOME` and the jars compiled, in Git Bash:

```bash
GRETA_TTS=cereproc cargo run --release --manifest-path rust/Cargo.toml -p greta-core
```

should say `speech from CereProc's …` and speak. If it ends with `CereProc's library calls JNI function <number>`, the
library wants something of Java that `crates/greta-tts-cereproc-sys/src/java.rs` does not have yet. Then both cores on the same
27 sentences:

```bash
voice="$PWD/bin/Common/Data/CereProc/fr-FR-Suzanne"
export CEREPROC_SDK_DIR="$(cygpath -am bin/Common/Lib/External/cereproc/Win64)"
export CEREPROC_VOICE="$(cygpath -am "$voice/cerevoice_Suzanne_48k_standard.voice")"
export CEREPROC_LICENSE="$(cygpath -am "$voice/Suzanne.lic")"
export GRETA_CEREPROC_JAVA="$(cygpath -am "$TEMP/java.tsv")"
rust/crates/greta-core/tests/fixtures/cereproc/record.sh "$TEMP/java.tsv" "$voice" "$CEREPROC_SDK_DIR/cerevoice_eng.dll"
cargo test --manifest-path rust/Cargo.toml -p greta-core --test cereproc -- --ignored --nocapture
```

The test passes if markers, phonemes and audio are the same. If only the SHA-256 of the audio differs, run `record.sh`
twice and compare its two files: the engine may not say a sentence twice in the same way.

## Options

| Option of `greta-core` | |
|---|---|
| `--greta <checkout>` | where Greta's files are; default: the current folder |
| `--character <file>` | relative to `bin/`; default: `Common/Data/characters/Camille_deterministic.ini`, as in the tests |
| `--port <n>` | default 61613; 0 takes any free port |
| `--listen <address>` | `0.0.0.0` lets other computers connect. **There is no password**; the default is this computer only |
| `--shadow` | beside a running Java Greta: joins its broker, hears what it hears, and answers on the topics after `greta.shadow.`, to compare the two. `--host` and `--port` say where it is |

`GRETA_CORE_SEED=<number>` makes the random choices of the planner the same in every run. The options for a conversation
are under "The configuration MODIFF_VQ"; a wrong option prints them all.

| Topic | |
|---|---|
| `greta.input.FML`, `greta.input.cancel` | requests and cancels, as `clients/python` sends them |
| `semaine.data.synthesis.lowlevel.video.FAP`, `BAP` | frames of the face and of the body, 25 a second while they move |
| `audio` | the sound of a request, whole, with the time at which it starts |
| `greta.output.feedback.BML` | `start`, `end`, `stopped`, `dead` |
| `greta.input.conversation` | commands for the counsellor and DeepGram (below) |

## The window

`renderer/godot` needs Godot 4.8 (standard, not .NET, <https://godotengine.org/download>). Nothing has to be installed or
imported, and the editor is not needed. First, once, make the characters from the files of the Ogre player:

```bash
cargo run --release --manifest-path rust/Cargo.toml -p greta-avatar -- convert camille lena
```

`--all` makes all nine: alice, camille, eddy, emma, jack, john, laura, lena, tom. They go to `renderer/characters/`, 3 to
7 MB each, and stay on this computer: git ignores them, because it is not known whether they may be passed on.

Then three programs, each in its own terminal, in any order:

```bash
GRETA_TTS_REPLAY=tests/tts cargo run --release --manifest-path rust/Cargo.toml -p greta-core
```

```bash
cargo run --release --manifest-path rust/Cargo.toml -p greta-avatar -- --character camille
```

```bash
godot --path renderer/godot
```

and something for her to say: `uv run python tests/play.py`. A headless Java Greta can stand in for `greta-core`.

- The key **B** shows the whole body, and head and shoulders again.
- No topic says who speaks: if the core was started with Lena, `greta-avatar` needs `--character lena`.
- `greta-avatar` finds the core with `--host` and `--port`, and waits for windows on port 9913 of this computer
  (`--listen <n>`; for the window `-- --port <n>`, after Godot's own options). Several windows may be open.
- The picture and the sound are 100 ms behind Greta's clock, so that a late frame does not show.

When nothing moves, the line at the bottom of the window says what is missing:

| It says | Then |
|---|---|
| Waiting for greta-avatar on port 9913 | start `greta-avatar`; or it listens elsewhere: its first line names the port |
| Waiting for greta-core | `greta-avatar` runs but no frame has come: start the core; `greta-avatar` says whether it found it |
| There is no ….glb | the `convert` above, with the character's name |

## The configuration MODIFF_VQ

The Python programs of this configuration stay as they are. Each option stands for a window of the Java Greta and is off
unless it is given. The core says which ports are open and when a program connects or leaves; a program may leave and
come back. For Lena, as in that configuration: `--character Common/Data/characters/Lena.ini`.

| Option | What it does | The program to start |
|---|---|---|
| `--openface[=localhost:5000]` | reads what OpenFace sees and passes it on to the models | OpenFace. Start the core first: it may name its columns only once. On macOS the system holds port 5000 |
| `--modiff-vq[=5561]` | shows the listening face of the model; `--units 1,2,4` takes only these action units | `python RealTimePipeVQ.py` in `bin/Common/Data/MODIFFVQ`, environment `env/greta_modiff_vqvae.yml` |
| `--turn-manager[=5961,5960]` | nods, says "oui", stops at a turn shift | Sam VAP: `RealTimeGreta.py` in `bin/Common/Data/TurnManagement`, options as in `run_RealTimeGreta.bat`, with a checkpoint that is not in the repository. Start the core first: the model tries once |
| `--counsellor[=4000]` | speaks the answers of the language model | the core starts the script itself, with the Python that `GRETA_COUNSELLOR` names (environment `greta_mistral`, made by `init_env.bat` in `bin/Common/Data/LLM/MICounselorRL`; key in `api_key.txt`) |
| `--deepgram[=4040]` | with `--counsellor`: hears what the user says | the core starts the script itself, with the Python that `GRETA_DEEPGRAM` names (environment `greta_deepgram`, made by `init_env.bat` in `bin/Common/Data/DeepASR/DeepGram`; key in `api_key.txt`). Start `mic_server.py` in `bin/Common/Data/microphone` first |
| `--microsaccades` | small movements of the eyes, 1 to 4 degrees every 300 to 499 ms | – |

- MODIFF_VQ and Sam VAP both want OpenFace's data on port 5963. To run both, start the first with
  `python RealTimePipeVQ.py --greta_in_port 5964` and give the core
  `--openface --pass-on localhost:5963 --pass-on localhost:5964`.
- `--theme`, `--user-type`, `--condition` and `--system-prompt` are the settings of the counsellor's window, `--language`
  the language of those that talk.
- The buttons of the Java windows are texts on the topic `greta.input.conversation`: `start`, `stop`,
  `send <what the user says>`, `listen`, `stop listening`. `--listen-automatically` listens at once, and again after each
  answer. To send one, and to see in numbers what comes on the topics:

  ```bash
  uv run python rust/crates/greta-core/scripts/watch_core.py --ask start --seconds 60
  ```

**Privacy.** With `--counsellor`, what the user says goes to the service of the language model; with `--deepgram`, the
user's voice goes to DeepGram while it listens. The programs also write files that git does not ignore: the counsellor
its conversations (`bin/Common/Data/LLM/MICounselorRL/logs/`), `RealTimeGreta.py` the user's voice (`--record_dir`;
`--record_csv_only` keeps no sound), `RealTimePipeVQ.py` its action units. Do not commit them.

## Differences from Java

Known bugs of Java that are visible in the frames are kept, and a comment in the code says so. On purpose otherwise:

- **A request that cannot be played gets `dead` at once**, with the reason in the core's output; Java often says nothing,
  or plays it without sound. Refused are: XML that cannot be read or has a `<!DOCTYPE>`, FML or BML elements that the
  port does not know, gazes at an object of the scene, rest gestures, gestures given by start and end only, and ids that
  contain `stop` or `renew`. The core reads all FML of `bin/Examples` and `tests/fml` that has no `<!DOCTYPE>`.
- **A cancel** acts at once, also on requests that are still being prepared, and the lips stop with it. Java loses some
  cancels, lets the lips go on and leaves the head turned; there a HALT with nothing to hold loses the request.
- **Speech is made beside the frames**: while a sentence is on its way from the voice, what plays goes on. A voice that
  says nothing for 30 s is started again.
- **The face of a listening model, the turn manager and the counsellor**: sentences are made once, not twice, and spoken
  in their order; one bad line does not end the reading; both models can have OpenFace's data; microsaccades do not delay
  sentences.
- **The broker** (`crates/greta-bus/src/broker/`) does for STOMP 1.1 and 1.2 clients what ActiveMQ did, but listens on this
  computer only, refuses to start on a busy port, ends the connection after every `ERROR`, cuts off a client for which
  more than 64 MiB wait, does not send heart-beats, and refuses queues, wildcards, transactions and `ack` other than
  `auto`. It adds no `timestamp`, `priority` or `expires` header.
- **The window** turns the eyes by 45 degrees at most; Java's Ogre player turns them until only the white is seen.

Not ported: the windows of Modular, Unity (`minimal-visual`), the Frame Recorder, SEMAINE's command messages, the topics
for the Furhat robot, NVBG, Body Head Noise, and voices other than CereProc's and Azure's.

Changed outside `rust/` and `renderer/`, and good for both: `AzureTTS.java` starts the program that `GRETA_TTS_WORKER`
names, if it is set; `CallbackSender.java` no longer answers a request without length, such as a laugh, with `dead` when
the clock has just passed it; the Python client takes `dead` as the end of a request.

## Not verified

- CereProc with its real library (see "CereProc"), and on Linux and macOS, for which the repository has no library.
- Azure through the worker that `greta-core` starts. The worker itself was tested with recordings.
- MODIFF_VQ with the real programs: OpenFace, `RealTimePipeVQ.py`, Sam VAP, the counsellor and DeepGram. Programs that
  stand in for them were used instead.
- The window on Windows, and on Linux with a screen. It was seen on macOS; the CI runs it on Linux without one.
- The frame-by-frame comparison with a running Java Greta on Windows and Linux. It was done on macOS; the reference tests
  run on all three.

## Code

| Folder | |
|---|---|
| `crates/greta-core` | planner, realizer, body, face, lips, the ways into a conversation; the program `greta-core` |
| `crates/greta-bus` | the STOMP client and broker, and Greta's messages |
| `crates/greta-tts` | the trait for a voice, the protocol of the Python worker, recordings, CereProc |
| `crates/greta-tts-cereproc-sys` | CereProc's library, called through the functions it has for Java, without a JVM |
| `crates/greta-tts-azure` | empty: the place for an Azure client in Rust |
| `crates/greta-avatar` | the Ogre characters as glTF, FAP and BAP as bones, the connection to the window |
| `crates/greta-launcher` | starts and watches the **Java** Greta, in place of `run.sh` and `run.bat` |
| `../renderer/godot` | the window. `scripts/link.gd` is the connection, `clock.gd` Greta's time, `track.gd` the poses, `voice.gd` the sound, `figure.gd` the character, `main.gd` the rest; `shaders/` is the light of the Ogre player |

The messages between `greta-avatar` and the window are described in `crates/greta-avatar/src/wire.rs`. The scripts of
the window have no `class_name`: Godot finds those names only through a list that its editor makes.

## Tests

Without a running Greta:

```bash
cd rust && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

```bash
uv run pytest
```

or both with `just check`. Most of these compare the port with **fixtures**: what Greta's own Java classes computed for
the same input. They lie in `tests/fixtures/` of each crate, with the `record.py` or `record.sh` that made them; its
header says what the files hold and how to record them again. They are never edited by hand.

**The 16 reference tests**, with nothing changed in `tests/golden/` or `tests/tolerances.toml`, against a core that runs
with `GRETA_TTS_REPLAY=tests/tts`:

```bash
GRETA_REQUIRED=1 uv run pytest tests/test_reference.py
```

**The window**, with `GRETA_GODOT` naming the program of Godot 4.8. The first compares the bones that Godot holds with
those it was told, and lips with voice; the second does so for all 16 FML through the whole chain:

```bash
cargo test --manifest-path rust/Cargo.toml -p greta-avatar --test godot -- --ignored
```

```bash
uv run python rust/crates/greta-avatar/scripts/check_window.py
```

**Side by side with a running Java Greta.** The core was built in four stages, and each has a script in
`crates/greta-core/scripts/` that compares both: `check_stage1.py` timing and audio, `check_stage2.py` the body,
`check_stage3.py` face and lips, `check_stage4.py` cancel and composition. They read what `capture_stage3.py` (for the
first three) and `capture_stage4.py` record from both at once; the header of each says how to run it.

**CI**: `.github/workflows/rust.yml` runs format, lints and tests on Windows, Linux and macOS, the 16 reference tests on
`greta-core` alone on the same three, and the window's tests on Linux. The Java Greta keeps its own `tests.yml`.
