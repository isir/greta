# Linux notes: first look under WSL2 (phase 1.6)

Date: 2026-12-11. **Nothing is fixed here**: a list of problems that will feed phase 3.

**Environment**
- **System:** WSL2, Ubuntu 26.04.1 LTS, kernel 6.18 (WSL), WSLg (X11 + Wayland).
- **Java:** `openjdk-8-jdk` 8u514 (Ubuntu package).
- **Ant:** 1.10.15 (Ubuntu package).
- **Clone:** `~/projets/greta` (not under `/mnt/c`), at the `master` of the Windows repository (`16101a44`).

## 1. Compiling: `ant -f build-all.xml`

| # | Problem | Severity | Details |
|---|---|---|---|
| L1 | **Path case** | Blocking | `auxiliary/MultiLayerAttitudePlanner/nbproject/project.properties`: `project.Cereproc=../TTS/Cereproc` and `Cereproc.jar`, while the folder is `TTS/CereProc` and the jar `CereProc.jar`. Windows does not care about case, Linux does. **The only case problem** in all the `project.properties` (exhaustive scan). |
| L2 | `\\` path in SpeechRecognizer | None at compile time | `file.reference.activemq-all-5.15.10.jar=..\\..\\bin\\...`: no error or warning (the jar is also on the classpath through another route). To normalize anyway. |

With L1 bypassed (temporary symlinks, untracked), **compiling succeeds in 21 s**: 54 jars + `Modular.jar`, same set as under Windows.

## 2. Running: `./run.sh minimal-headless`

`run.sh` works (alias resolved, JDK 8 detected, warning "conda not found" shown correctly).

| # | Problem | Severity | Details |
|---|---|---|---|
| L3 | **Empty Swing windows under WSLg** | Annoying | The windows (FML File Reader…) are blank until they are **resized/maximized**. The EDT is not blocked (checked with `jstack`): it is a repaint problem with Java 8 under WSLg. Relaunched with `_JAVA_AWT_WM_NONREPARENTING=1`, the effect of this variable not yet isolated. Not to be confused with a crash. In CI (`xvfb-run`), check that it is not a problem. |
| L4 | **AzureTTS: `python` missing** | Blocking for TTS | `Cannot run program "python"` (`AzureTTSFrame.java:168`): Ubuntu only has `python3`. Then `NullPointerException` at `AzureTTSFrame.java:174` (unchecked null process). |
| L5 | **AzureTTS: `.bat` scripts** | Blocking for TTS | `Cannot run program "Common\Data\AzureTTS\run_azuretts.bat"`: `.bat` script + path with `\`. Even with Python/conda, AzureTTS cannot work as is under Linux. |
| L6 | **Windows paths hard-coded in Java** | Moderate | Files created with backslashes **in their name**: `bin/Common\Data\AzureTTS\ssml0.txt`, `bin\fml_to_bml.xml` (`FMLFileReader.java:338`, `FML_Jieyeon.java:271`: `user.dir + "\\fml_to_bml.xml"`). Scale: **225 lines with `\\` in a string, in 51 Java files**. |
| L7 | **`.bat` / `cmd.exe` calls** | Moderate (outside minimal) | **77 lines in 30 files**, mostly LLM (34), TurnManagement (13), MODIFF (6), DeepASR (5), MeaningMiner (5), TTS (4), Microphone (3). `MaryTTSClient.startMaryTTS` explicitly refuses non-Windows ("We only support Windows"). |
| L8 | Known startup errors | Same as Windows | Errors in `bin/Modular.xml` (lines 1342/1349 here), `IniManagerFrame` NPE, "Failed to load parameter" InterruptionClicker/TurnManagementWoZ. Not specific to Linux. |

**Behaviour after Send (without TTS):** the Planner and Realizer work, but speech has a duration of 0 (`Temporizer: start=0.0, end=0.0`). Frame Recorder writes **4 BAP frames, 0 FAP, 0 audio**. So the pipeline turns, but `minimal-headless` is useless under Linux without a working TTS.

## Estimate for phase 3

- **Compiling:** easy. One case fix (L1), possibly L2.
- **Launching:** easy (`run.sh` OK). L3 to settle for CI (`xvfb-run`).
- **TTS: the real work.** AzureTTS depends on `.bat` and Windows paths (L4–L5). Options:
  1. port the AzureTTS launch to call Python directly (cross-platform);
  2. use a Linux-compatible TTS for the reference tests.
- **Windows paths (L6–L7):** widespread (51 + 30 files), but mostly outside the minimal configs. To be done module by module, as they are needed (phase 4 inventory).
