# Compiling and running Greta (without NetBeans)

Tested on Windows 11. Linux: see `docs/notes-linux.md` (phase 1.6).

## Tools

| Tool | Version | Notes |
|---|---|---|
| JDK | **8** (Temurin 1.8.0_x) | Required. A more recent Java is refused by `build-all.xml`. |
| Ant | 1.10+ | Standalone Ant, or the one bundled with NetBeans (`NetBeans-25\netbeans\extide\ant\bin\ant.bat`). |
| conda | Miniconda / Anaconda | For AzureTTS (`py310_azuretts` environment). |
| Unity | **2020.3.5f1** (via Unity Hub) | Only for the `minimal-visual` config. |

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

Send an FML: in the **FML File Reader** window (preloaded with `Examples/DemoEN/1-Welcome.xml`), click **Send**.

## AzureTTS

1. Conda environment (once): `bin\Common\Data\AzureTTS\init_env.bat` (creates `py310_azuretts`, Python 3.10, `azure-cognitiveservices-speech`).
2. Key: put it in `bin/Common/Data/AzureTTS/SPEECH_KEY.txt` (ignored by git, see `SPEECH_KEY.example.txt`). Region: `SPEECH_REGION.txt` (`westeurope`).
3. conda must be on Greta's `PATH`: `run.bat`/`run.sh` handle it.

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
