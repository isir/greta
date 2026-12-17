# Archived modules (`attic` branch)

Modules removed from the repository because no supported config uses them (`tests/supported_configs.txt`) and no kept module needs them to compile. Nothing is lost: the `attic` branch (= tag `v3-portable`) keeps the repository as it was before the cleanup.

Check a module before removing it: `uv run python tools/module_inventory.py <Module>`.

## Recovering a module

```
git checkout attic -- <paths listed below>
```

Then put back its entries (copy them from the same files in `attic`):
- `bin/Modular.xml`: its `<lib>`, `<module>` blocks, menu items and connectors;
- `application/Modular/nbproject/project.properties`: `project.<Module>`, `reference.<Module>.jar` and its line in `javac.classpath`;
- `application/Modular/nbproject/project.xml`: its `<reference>` block.

Recompile (`ant -f build-all.xml`) and add the configs that use it to `tests/supported_configs.txt`.

## Removed

| Module | Paths | Why |
|---|---|---|
| MultiLayerAttitudePlanner | `auxiliary/MultiLayerAttitudePlanner`, `bin/Common/Data/MultiLayerAttitude` | No config uses it |
| SequenceMining | `auxiliary/SequenceMining`, `bin/Common/Lib/External/sequencemining` | Only MultiLayerAttitudePlanner used it |
| ConversationalGaze | `auxiliary/ConversationalGaze` | No config uses it |
| SSI | `auxiliary/SSI`, `bin/Examples/SSI` | Only ConversationalGaze used it; no config uses it |
| PlanCapture | `auxiliary/PlanCapture` | Only used by unsupported configs (below) |
| VideoCapture | `tools/VideoCapture` | Only used by unsupported configs (below). `bin/Player/Lib/External/xuggle-xuggler-5.4.jar` is kept: OgrePlayer lists it in its files |
| DialogueManager (Flipper) | `auxiliary/DialogueManager`, `bin/Common/Lib/External/Flipper`, `bin/Common/Lib/External/HMIFlipper`, `bin/Common/Data/FlipperResources` | Only used by unsupported configs (below) |
| ChatGPT | `auxiliary/ChatGPT`, `bin/Common/Data/ChatGPT` | Only used by an unsupported config (below) |
| EnvironmentManager | `auxiliary/EnvironmentManager` | No config uses it |
| FMLAnnotator | `auxiliary/FMLAnnotator`, `bin/Common/Data/FMLAnnotator` | Only used by an unsupported config (below) |
| GroupBehavior | `auxiliary/GroupBehavior` | No config uses it |
| SocialTouchClassifier | `auxiliary/SocialTouchClassifier`, `bin/TouchSequences.arff`, `bin/TrainTouchSequences.arff` | Not declared in `Modular.xml`: no config can load it |
| SpeechRecognizer | `auxiliary/SpeechRecognizer`, `bin/Common/Data/ASRResources` (with `chromedriver.exe`), `bin/Common/Lib/External/seleniumWebDriver` | No config uses it |
| ircamAlign | `auxiliary/ircamAlign`, `bin/ircamAlign` (140 MB) | No config uses it. Modular's `build-impl.xml` loaded its library definitions from `auxiliary/ircamAlign/lib/`: `build-all.xml` now gives it `tools/ant/nblibraries.properties` |
| Voxygen | `auxiliary/TTS/Voxygen`, `bin/Common/Lib/External/voxygen`, `bin/Common/Data/Voxygen` | No config uses it. Its settings in `bin/Greta.ini` and `characters/default.ini` are left, unused |

## Other files

| Files | Why |
|---|---|
| `bin/Common/Lib/External/jython-standalone-2.7.2.jar` (42 MB) | Referenced nowhere: Greta uses `jython.jar` |
| `bin/Modular_tmp.xml`, `bin/Modular_main.xml`, `bin/Modular_withTurnTaking.xml` | Old copies of `bin/Modular.xml`; Greta only reads `bin/Modular.xml` |
| `bin/Common/Data/AzureTTS/{init_env,run_azuretts_server,check_env,get_available_voices}.bat` | Conda launchers; since phase 3 Greta starts the AzureTTS worker with `uv run` |

Files written by Greta at run time are no longer tracked (they stay on disk, ignored by `.gitignore`): `bin/.jython_cache/`, `bin/fml_gpt3.xml`, `bin/fml_mistral_renew.xml`, `bin/interaction_log.csv`.

## Unsupported configs removed with their modules

| Config | Module |
|---|---|
| `bin/Configurations/Greta/Advanced/AU_OpenFace/Greta - Record AU.xml` | PlanCapture, VideoCapture |
| `bin/Configurations/Greta/Advanced/Greta - BVH - CereProc.xml` | VideoCapture |
| `bin/Configurations/Greta/Advanced/Greta - ActiveMQ - ASR - Flipper2.xml` | DialogueManager |
| `bin/Configurations/Greta/Advanced/Greta - ChatGPT - CereProc.xml` | ChatGPT, FMLAnnotator |
