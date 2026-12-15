# Compiling and running Greta (without NetBeans)

Tested on Windows 11. Linux: see `docs/notes-linux.md` (phase 1.6).

## Tools

| Tool | Version | Notes |
|---|---|---|
| JDK | **8** (Temurin 1.8.0_x) | Required. A more recent Java is refused by `build-all.xml`. |
| Ant | 1.10+ | Standalone Ant, or the one bundled with NetBeans (`NetBeans-25\netbeans\extide\ant\bin\ant.bat`). |
| conda | Miniconda / Anaconda | For AzureTTS (`py310_azuretts` environment). |
| Unity | **2020.3.5f1** (via Unity Hub) | Only for the `minimal-visual` config. |
| uv | 0.5+ | Python client and tests (`clients/python/`, `tests/`). Installs Python itself. |

The NetBeans `CopyLibs` task is provided in `tools/ant/`: NetBeans itself is not needed.

## Environment variables

- **`JAVA_HOME`** → the JDK 8, e.g. `C:\Program Files\Eclipse Adoptium\jdk-8.0.514.1-hotspot`. Used by Ant and by `run.bat`/`run.sh`.
- **`CONDA_ROOT`** (optional) → the conda install, if it is neither `~/miniconda3` nor `~/anaconda3`.

## Compiling

```
ant -f build-all.xml          # compiles everything (≈ 40 s), jars → bin/ and bin/Common/Lib/Internal/
ant -f build-all.xml clean    # deletes classes and jars
```

The jars produced are **ignored by git**: a fresh clone contains none, so compile before the first launch.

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

## AzureTTS

1. Conda environment (once): `bin\Common\Data\AzureTTS\init_env.bat` (creates `py310_azuretts`, Python 3.10, `azure-cognitiveservices-speech`).
2. Key: put it in `bin/Common/Data/AzureTTS/SPEECH_KEY.txt` (ignored by git, see `SPEECH_KEY.example.txt`). Region: `SPEECH_REGION.txt` (`westeurope`).
3. conda must be on Greta's `PATH`: `run.bat`/`run.sh` handle it.

## Python (client and tests)

1. Install uv: `winget install astral-sh.uv` (Windows) or `curl -LsSf https://astral.sh/uv/install.sh | sh`.
2. At the repository root: `uv sync` (creates `.venv`, ≈ 3 s).
3. Python goes through uv only: `uv add <package>` for a dependency, `uv run …` to run. Never `pip install`.

Client usage: `clients/python/README.md`.

## Reference tests

Each FML of `tests/fml/` is sent to Greta; the face (FAP), body (BAP) and audio it produces are compared with `tests/golden/<name>/`.

```
run minimal-headless-activemq     # in another terminal; wait ≈ 20 s
uv run pytest tests/              # ≈ 2 min for the 16 FML; skipped if Greta is not running
```

- On failure, the message gives the FML, the channel and the frames; the new capture is written to `tests/output/<name>/` (ignored by git).
- Tolerances: `tests/tolerances.toml` (why each value, measured noise). Eyes are not compared (random gaze in the Behavior Realizer); the face only during speech; ±1 frame.
- `uv run pytest` alone runs only the client unit tests (no Greta).
- **New references** (`uv run python tests/record.py [names]`) only by hand, when a change of behaviour is intended, with the reason in the commit message. Never to make a failing test pass without understanding why. `meta.json` records the Greta commit, date and machine.
- **Variants**: when the Behavior Planner randomly picks between several behaviours for an FML, each one gets its own reference in a subfolder of `tests/golden/<name>/`, and a capture passes if it matches any of them. `uv run python tests/record.py 07 --variant short` replays the FML until a capture matches none of the existing references, and saves only that one. Current variants: `docs/determinisme-headless.md`.
- **Replayed TTS** (`tests/tts/`): with `GRETA_TTS_REPLAY=tests/tts` set when Greta starts, the AzureTTS worker answers from recordings instead of Azure: no key, no network, identical audio on every run. A sentence that was never recorded gives an explicit error (the test fails with no audio). To record, start Greta with `GRETA_TTS_RECORD=tests/tts` (real Azure) and run `tests/record.py`: each new sentence is saved as `<hash>.wav`, `.events`, `.ssml` (hash of the SSML, voice included). Record again whenever a sentence, its marks or the voice change. PowerShell: `$env:GRETA_TTS_REPLAY = "tests/tts"` before `run`; Linux: `GRETA_TTS_REPLAY=tests/tts ./run.sh …`.
- Watch the test FML in Unity: `run minimal-visual-activemq`, then `uv run python tests/play.py`.

## Unity (`minimal-visual`)

1. Project: `git clone https://github.com/isir/gretaUnity` (outside this repository).
2. Unity Hub → editor **2020.3.5f1** (`unityhub://2020.3.5f1/8095aa901b9b`), no extra platform. Activate a license (free Personal license).
3. **Never** open the project with a more recent editor (Unity 6…): the conversion rewrites the project in place.
4. Open the scene `Assets/Scenes/Basic configuration` and click **Play**, then launch `run minimal-visual`.
5. Thrift ports (Greta → Unity): FAP 9700, BAP 9070, audio 9007, commands 9912. Details: `docs/evaluation-unity.md`.

## Known pitfalls

- **CopyLibs required**: some modules (TurnManagement…) compile only thanks to the `Class-Path` that CopyLibs adds to dependency jars. `build-all.xml` passes `tools/ant/…copylibstask.jar` automatically.
- **MODIFF / MODIFF_VQ** are not referenced by Modular: `build-all.xml` compiles them separately.
- **Project paths**: two `project.*` entries assumed the folder was named `greta` (fixed). Any new path in a `nbproject/project.properties` must stay relative to the repository.
- **Old `build.xml` at the root**: obsolete (incomplete module list), use `build-all.xml`.
- **`JAVA_HOME` on a recent Java**: Ant refuses to compile; `run.bat` shows a warning.
- **AzureTTS without conda or without a key**: the module crashes on opening (`ArrayIndexOutOfBoundsException` in `AzureTTSFrame`), because it receives an error message instead of the list of voices.
- **`check_env.py` under Python ≥ 3.12** (conda base): fails (`FileNotFoundError`) but Greta carries on. Harmless.
- **Errors at every startup, not blocking** (pre-existing): XML errors at lines 1337/1344 of `bin/Modular.xml`, `NullPointerException` in `IniManagerFrame`, "Failed to load parameter" for InterruptionClicker/TurnManagementWoZ, wrong jackson paths in `bin/Modular.xml` (`External/jackson/` does not exist).
- **Determinism**: two runs do not give identical files (Azure, body noise, Planner choices). See `docs/determinisme-headless.md`.
- **Laugh**: `<laugh>` produces neither audio nor animation (no laugh synthesizer in the configs; its recorded data is not in the repository). The request still ends.
- **Rare AzureTTS crash**: once, after a slow Azure answer (2.4 s), a `NullPointerException` in `Speech.getCurrentPlayingScheduledSpeech` (`Speech.java:1010`) left two sentences without animation. Not fixed yet.
