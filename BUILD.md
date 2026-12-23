# Compiling and running Greta (without NetBeans)

Tested on Windows 11 and on Linux (WSL2, Ubuntu 26.04); checked on every pull request by the CI (Windows and Linux, see below).

## Tools

| Tool | Version | Notes |
|---|---|---|
| JDK | **8** (Temurin 1.8.0_x) | Required. A more recent Java is refused by `build-all.xml`. |
| Ant | 1.10+ | Standalone Ant, or the one bundled with NetBeans (`NetBeans-25\netbeans\extide\ant\bin\ant.bat`). |
| Unity | **2020.3.5f1** (via Unity Hub) | Only for the `minimal-visual` config. |
| uv | 0.5+ | Python client and tests (`clients/python/`, `tests/`), and the AzureTTS worker. Installs Python itself. Must be on the `PATH`. |

The NetBeans `CopyLibs` task is provided in `tools/ant/`: NetBeans itself is not needed.

## Environment variables

- **`JAVA_HOME`** → the JDK 8, e.g. `C:\Program Files\Eclipse Adoptium\jdk-8.0.514.1-hotspot`. Used by Ant and by `run.bat`/`run.sh`.

## Compiling

```
ant -f build-all.xml          # compiles everything (≈ 40 s), jars → bin/ and bin/Common/Lib/Internal/
ant -f build-all.xml clean    # deletes classes and jars
```

The jars produced are **ignored by git**: a fresh clone contains none, so compile before the first launch. A full build gives `bin/Modular.jar`, 39 jars in `bin/Common/Lib/Internal/` and 2 in `bin/Player/Lib/Internal/`.

## Supported configs and module inventory

`tests/supported_configs.txt` lists the configs the repository keeps working: the 4 minimal configs and `20260731- Greta - Expé Joel_MODIFF_VQ.xml`. Modules no supported config needs were archived in the `attic` branch (phase 4): list and recovery in `docs/attic.md`.

```
uv run pytest tests/test_configs.py                        # after compiling, no Greta needed
uv run python tools/module_inventory.py                    # every source module: supported configs and modules that need it
uv run python tools/module_inventory.py OgrePlayer         # one module, in detail
```

`tests/test_configs.py` checks that every module and connector of the supported configs is declared in `bin/Modular.xml`, that its jars and their dependencies exist, and that each class is in its jar (as Modular does at startup).

**Removing a module**: `ant -f build-all.xml clean` **before** `git rm`, otherwise its old jar stays on disk (ignored by git) and the local build still works while a fresh clone does not. Then remove it from `bin/Modular.xml`, `application/Modular/nbproject/project.properties` and `project.xml`, recompile, run `tests/test_configs.py` and the reference tests.

## Running

```
run minimal-visual        # Windows (run.bat)
./run.sh minimal-headless # Linux / Git Bash
run "Configurations/Greta/Basics/Greta - Basic configuration - AzureTTS.xml"
run                       # lists the aliases
```

The aliases match `bin/Configurations/Minimal/<alias>.xml`:

| Config | Contents | Prerequisites |
|---|---|---|
| `minimal-visual` | FML → Planner → Realizer → AzureTTS → **Unity** (Thrift) | Azure, Unity running |
| `minimal-headless` | Same pipeline, no renderer; **Frame Recorder** writes `bin/output/headless/` (`faps.tsv`, `baps.tsv`, `audio_*.wav`). Blinking disabled. | Azure |
| `minimal-headless-activemq` | `minimal-headless` + embedded ActiveMQ broker: driven from Python (`clients/python`). Used by the reference tests. | Azure |
| `minimal-visual-activemq` | `minimal-visual` + the same ActiveMQ modules: play FML from Python and watch them in Unity. | Azure, Unity running |

The `-activemq` configs and `minimal-headless` load Camille with OAC = 1 (`Configurations/Minimal/deterministic.ini`), so the Planner does not draw which modalities to use.

Send an FML: in the **FML File Reader** window (preloaded with `Examples/DemoEN/1-Welcome.xml`), click **Send**.

## Greta without Java (`rust/`)

The Rust program `greta-core` does what `minimal-headless-activemq` does, broker included, without a JDK: same port, same topics, same messages. `greta-avatar` and `renderer/godot` show the agent in a window, without Unity. Both are an alternative; the Java Greta is as before. How to build, run and test them: [`rust/README.md`](rust/README.md).

## AzureTTS

Greta runs the Python worker `bin/Common/Data/AzureTTS/azuretts_server.py` with `uv run`, in that folder's own uv project (`pyproject.toml`, `uv.lock`, Python 3.11; separate from the client so the Azure SDK stays out of it). No conda, no `.bat`.

1. uv on the `PATH` (`run.bat`/`run.sh` warn otherwise). On the first launch, uv creates `bin/Common/Data/AzureTTS/.venv` by itself (a few seconds).
2. Key: put it in `bin/Common/Data/AzureTTS/SPEECH_KEY.txt` (ignored by git, see `SPEECH_KEY.example.txt`). Region: `SPEECH_REGION.txt` (`westeurope`).
3. For the tests, no key is needed: the worker can replay recorded answers (see "Replayed TTS" below).

The old `.bat` files (`init_env.bat`, `run_azuretts_server.bat`…) were archived in phase 4 (`docs/attic.md`).

## Python (client and tests)

1. Install uv: `winget install astral-sh.uv` (Windows) or `curl -LsSf https://astral.sh/uv/install.sh | sh`.
2. At the repository root: `uv sync` (creates `.venv`, ≈ 3 s).
3. Python goes through uv only: `uv add <package>` for a dependency, `uv run …` to run. Never `pip install`.

Client usage: `clients/python/README.md`.

## Reference tests

Each FML of `tests/fml/` is sent to Greta; the face (FAP), body (BAP) and audio it produces are compared with `tests/golden/<name>/`.

```
$env:GRETA_TTS_REPLAY = "tests/tts"; run minimal-headless-activemq   # in another terminal; wait ≈ 20 s
uv run pytest tests/              # ≈ 2 min for the 16 FML; skipped if Greta is not running
```

- **Only one Greta at a time.** Two Gretas (e.g. one in WSL2 and one on Windows: WSL forwards its ports to Windows) both answer every FML, and every capture gets doubled. Before a run: `Get-NetTCPConnection -LocalPort 61613 -State Listen` should show a single `java`.

- On failure, the message gives the FML, the channel and the frames; the new capture is written to `tests/output/<name>/` (ignored by git).
- Tolerances: `tests/tolerances.toml` (why each value, measured noise). Eyes are not compared (random gaze in the Behavior Realizer); the face only during speech; ±1 frame.
- `uv run pytest` alone runs only the client unit tests (no Greta).
- **New references** (`uv run python tests/record.py [names]`) only by hand, when a change of behaviour is intended, with the reason in the commit message. Never to make a failing test pass without understanding why. `meta.json` records the Greta commit, date and machine.
- **Variants**: when the Behavior Planner randomly picks between several behaviours for an FML, each one gets its own reference in a subfolder of `tests/golden/<name>/`, and a capture passes if it matches any of them. `uv run python tests/record.py 07 --variant short` replays the FML until a capture matches none of the existing references, and saves only that one. Current variants: `docs/determinisme-headless.md`.
- **Replayed TTS** (`tests/tts/`): with `GRETA_TTS_REPLAY=tests/tts` set when Greta starts, the AzureTTS worker answers from recordings instead of Azure: no key, no network, identical audio on every run. A sentence that was never recorded gives an explicit error (the test fails with no audio). To record, start Greta with `GRETA_TTS_RECORD=tests/tts` (real Azure) and run `tests/record.py`: each new sentence is saved as `<hash>.wav`, `.events`, `.ssml` (hash of the SSML, voice included). Record again whenever a sentence, its marks or the voice change. PowerShell: `$env:GRETA_TTS_REPLAY = "tests/tts"` before `run`; Linux: `GRETA_TTS_REPLAY=tests/tts ./run.sh …`.
- Watch the test FML in Unity: `run minimal-visual-activemq`, then `uv run python tests/play.py`.
- `GRETA_REQUIRED=1` turns "Greta is not running" into an error instead of skipping the tests (used by the CI).

## Linux (WSL2)

1. Packages: `sudo apt install openjdk-8-jdk ant`; uv: `curl -LsSf https://astral.sh/uv/install.sh | sh`, then **open a new terminal** (or `source ~/.local/bin/env`): uv is not on the `PATH` of the shell that installed it.
2. Clone **in the Linux file system** (`~/projets/greta`), not under `/mnt/c` (slow, case and permissions wrong). To test a branch not pushed yet, add the Windows repository as a remote: `git remote add windows /mnt/c/Users/<you>/projets/greta`.
3. `ant -f build-all.xml`, then `GRETA_TTS_REPLAY=tests/tts ./run.sh minimal-headless-activemq`. For real Azure, copy `SPEECH_KEY.txt` and `SPEECH_REGION.txt` (ignored by git) into `bin/Common/Data/AzureTTS/`. No extra system package is needed by the Azure SDK.
4. Swing windows can stay blank under WSLg until resized (`docs/notes-linux.md`, L3); `_JAVA_AWT_WM_NONREPARENTING=1` may help. Without a screen (CI, SSH): `xvfb-run -a ./run.sh …`.
5. **Stop the WSL Greta when you go back to Windows** (see "Only one Greta at a time").

Status of the Linux problems found in phase 1: `docs/notes-linux.md`.

## CI (GitHub Actions)

`.github/workflows/tests.yml`, on Windows and Linux in parallel: JDK 8, uv, Ant 1.10.15 (downloaded, checksum checked), `build-all.xml`, client unit tests, `tests/test_configs.py`, Greta `minimal-headless-activemq` in replay mode (`xvfb-run` on Linux), `tests/wait_greta.py` (waits until Greta answers `01` with audio), then the 16 reference tests. No secret: TTS is replayed from `tests/tts/`. ≈ 4–5 min per system.

- Runs on every push to `master`, on every pull request to `master`, and by hand (Actions tab → tests → Run workflow; the button appears once the workflow is on `master`).
- On failure: the artifact `failure-<os>` holds `tests/output/` and Greta's log (`greta.log`).
- Checked on 2026-12-15: green on both systems; a deliberately broken beat gesture makes `04` and `11` fail on both.

`.github/workflows/rust.yml`, on Windows, Linux and macOS, checks the Rust port: format, lints and tests of `rust/`, and, in the job `reference`, the same 16 reference tests on `greta-core` alone, without Java; the job `godot` tests the agent's window on Linux, without a screen (Godot 4.8, downloaded, checksum checked). It runs on every push to `master` and `rust-port`, and on every pull request to `master`; on failure, `failure-reference-<os>` holds the captures and the core's log.

## Unity (`minimal-visual`)

1. Project: `git clone https://github.com/isir/gretaUnity` (outside this repository).
2. Unity Hub → editor **2020.3.5f1** (`unityhub://2020.3.5f1/8095aa901b9b`), no extra platform. Activate a license (free Personal license).
3. **Never** open the project with a more recent editor (Unity 6…): the conversion rewrites the project in place.
4. Open the scene `Assets/Scenes/Basic configuration` and click **Play**, then launch `run minimal-visual`.
5. Thrift ports (Greta → Unity): FAP 9700, BAP 9070, audio 9007, commands 9912. Details: `docs/evaluation-unity.md`.

## Known pitfalls

- **CopyLibs required**: some modules (TurnManagement…) compile only thanks to the `Class-Path` that CopyLibs adds to dependency jars. `build-all.xml` passes `tools/ant/…copylibstask.jar` automatically, and the library definitions Modular loads at startup (`tools/ant/nblibraries.properties`).
- **MODIFF / MODIFF_VQ** are not referenced by Modular: `build-all.xml` compiles them separately.
- **Project paths**: two `project.*` entries assumed the folder was named `greta` (fixed). Any new path in a `nbproject/project.properties` must stay relative to the repository.
- **Old `build.xml` at the root**: obsolete (incomplete module list), use `build-all.xml`.
- **`JAVA_HOME` on a recent Java**: Ant refuses to compile; `run.bat`/`run.sh` show a warning. Check the terminal you launch Greta from: a JDK 23 there runs Greta on Java 23.
- **AzureTTS without a key or without network**: the voice list stays empty and the default voice (`en-GB-AdaMultilingualNeural`) is used; each sentence then fails with an explicit error in the log (no audio). With `GRETA_TTS_REPLAY`, neither is needed.
- **Errors at every startup, not blocking** (pre-existing): two XML errors in `bin/Modular.xml` (`frame` found where `parameter` is expected; the line numbers move as the file changes), `NullPointerException` in `IniManagerFrame`, "Failed to load parameter" for InterruptionClicker/TurnManagementWoZ.
- **Broker port taken by Windows** (Windows): 61613 and 61616 lie in Windows' range of temporary ports, so another program (seen: the Settings app, even with its window closed) can hold one by chance. The embedded broker then does not start, its error goes only to Greta's log window, and `tests/wait_greta.py` waits in vain. Check with `Get-NetTCPConnection -LocalPort 61613,61616 | Select-Object LocalPort, State, OwningProcess`, stop that process, restart Greta.
- **Determinism**: two runs do not give identical files (Azure, body noise, Planner choices). See `docs/determinisme-headless.md`.
- **Laugh**: `<laugh>` produces neither audio nor animation (no laugh synthesizer in the configs; its recorded data is not in the repository). The request still ends.
- **Failed Azure request** (slow answer, network cut): that sentence has no audio and no animation. Before phase 3 the next sentence was lost too (`NullPointerException` in `Speech.getCurrentPlayingScheduledSpeech`); fixed in `fix/speech-crash-slow-azure`.
