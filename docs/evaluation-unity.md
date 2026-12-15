# Evaluating the Unity player (phase 1.2)

Date: 2026-12-11. Machine: Windows 11, Intel i9-10885H, NVIDIA Quadro RTX 4000 Max-Q (8 GB), Temurin JDK 8.

## Test performed

- **Greta:** `GretaUnity - Basic configuration - WithoutOGRE- CereProc.xml` with CereProc replaced by **AzureTTS** (Azure TTS decision, see phase 1). Compiled with `ant -f build-all.xml`.
- **Unity:** project `isir/gretaUnity` (commit `b9601b0`, 2021-10-26), editor **2020.3.5f1** (Personal license), scene `Assets/Scenes/Basic configuration`, Play mode in the editor.
- **FML sent:** `bin/Examples/DemoEN/1-Welcome.xml` ("Hello, my name is Camille…"), voice `en-GB-AdaMultilingualNeural`.
- **Result:** Camille speaks and moves. Body animated, sound heard once, lips in sync.

## Answers

| Question | Answer |
|---|---|
| Do we have **the source project** for Unity (not just an `.exe`)? Where? | **Yes.** <https://github.com/isir/gretaUnity> (public, LGPL-3.0). No published `.exe` found. Variant: `isir/gretaUnity-SocialTouch` (updated 2025-02). |
| Unity version; does it open in a recent version (LTS)? | **2020.3.5f1** (`ProjectSettings/ProjectVersion.txt`), render pipeline **HDRP 10.4**. Not tried in a recent LTS: moving to Unity 6 means migrating HDRP 10 → 17, not trivial. Never open the project with a newer editor without working on a copy, because the conversion rewrites the project in place. |
| Native plugins in `Assets/Plugins`: which are Windows-only? | **None.** No `Assets/Plugins` folder; the only DLL, `Assets/Scripts/ThriftImpl/Thrift.dll`, is managed .NET. Linux constraint: HDRP needs Vulkan and a decent GPU. |
| Is the body (BAPs) animated, or only the face? | **Body and face.** BAPs via `BapMapper.applyBap`, FAPs via `FapMapper` (`GretaCharacterAnimator.cs`). Visually confirmed. |
| Who plays the audio (Greta or Unity)? Lip/sound sync correct? | **Unity.** Greta sends the audio over Thrift (Thrift Audio Sender), Unity plays it (`AudioClip.Create` in `GretaCharacterAnimator.cs`). The GretaUnity wiki saying the audio must be pre-generated is **out of date**. Sound heard only once, lip sync correct. |
| Characters available on the Unity side | Camille, Donatella, Eddy, Emma, Ingrid, Jack, John, Laura, Lena, Paul, Tom (`Assets/Prefabs/Characters/`). |
| Who maintains this player at the lab? | **Nobody besides the person leading this modernization**, the only person left on the subject. No one has maintained the base project since 2021-10-26 (last commit: Philippe Gauthier). Bus factor of 1: everything needed to rebuild and launch the player must be documented (phase 1.5). |

## Connection details

- **Thrift ports (Greta → Unity):** FAP 9700, BAP 9070, audio 9007; commands (Unity → Greta) 9912. The scene's values match the Greta config. The defaults in the C# code differ (9090/9900/9009/9912), so check them if a scene other than `Basic configuration` is used.
- **Scenes:** binary serialization, so they cannot be read or diffed as text outside the editor.
- **Unity license:** Unity Hub 4 requires an activated license (free Personal license) before opening the editor.

## Points to watch

- `check_env.py` (AzureTTS) fails under Python 3.14, but Greta carries on (Greta does not recognise the error and treats it as "environment present"). AzureTTS needs conda on the `PATH` (`py310_azuretts` environment).
- The Azure key in use is the old key from the git history (public repository). It must be regenerated.

## Decision

**`minimal-visual` renderer = Unity.**

The source is available, body and face are animated, audio and lip sync are correct, and no native plugin ties it to Windows. The Godot plan B (phase 7) is **not likely** at this stage. The real risk for phase 7 is the age of the project (Unity 2020.3 / HDRP 10) and the cost of migrating it to a recent LTS, not portability.
