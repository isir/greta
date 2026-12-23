# Determinism of `minimal-headless` (phase 1.3)

Date: 2026-12-11. Config `bin/Configurations/Minimal/minimal-headless.xml`, FML `bin/Examples/DemoEN/1-Welcome.xml`, TTS Azure (`en-GB-AdaMultilingualNeural`), output recorded by the **Frame Recorder** module in `bin/output/headless/` (`faps.tsv`, `baps.tsv`, `audio_NNN_<id>.wav`).

Protocol: launch Greta, send the FML once, stop Greta; start again. Frames of the FML request are compared in **relative time** (frame number minus the first frame), since Greta's absolute numbers depend on the clock.

## Results

| Stream | Blinking on | Blinking off (`blinking=false`) |
|---|---|---|
| **Audio** | Same duration (6.264 s), samples ≠ | Same |
| **BAP** (body) | 159/159 same frame numbers and masks, 111/159 identical values, max gap 2428 (≈ 1.4°) | 170/170 same frame numbers and masks, 124/170 identical, max gap 2428 |
| **FAP** (face) | Not comparable (0 identical frames) | Over the speech window (0–175): 139/150 frame times in common, **118/139 identical**, max gap 21 |

## Sources of randomness

1. **Azure (audio).** Not a timing problem: zero offset, identical durations, identical silences. Only the samples of the speech differ (≈ 28 % of samples, mean gap 26 out of 32,000, max 440: inaudible). This comes from server-side neural synthesis. Even within one run, the two audios of the request differ in the same way. **Timings are stable**, so animation does not depend on it.
2. **Blinking (face).** `FaceKeyframePerformer` draws the interval between blinks (`Math.random()`, 2.5–5 s), and blink frames get mixed in with lip frames. **Fixed in the headless config by `blinking=false`** on Face Keyframe Performer (only there, `minimal-visual` keeps blinking).
3. **Body.** Signal choices in the Planner (`MultimodalSignalSelector`, `SignalItem`; `MSESelector` is never used, see "Planner choices"). Timing stays stable, only values differ. *Corrected 2026-12-22*: this page also blamed random draws in `BodyAnimationPerformer` (arm noise, BAP emitter: ≈ 43 calls) and the shoulder phase in `ShoulderKeyframeGenerator`. That code exists, but the headless configs create none of the noise classes and the test FML make no shoulder keyframe: with the same Planner choices, a replay on macOS gives exactly the body frames of the goldens recorded on Windows.
4. **FAP emission timing.** The face interpolator sends its frames from a thread driven by the clock (`FaceKeyframePerformer.startInterpolation`), so a few frame times differ from one run to the next (11/150), and the "resting face" frames keep coming after the speech as long as Greta runs.

## Planner choices (update 2026-12-14)

Measured with `tests/fml/` (phase 2.3). The Planner draws at three levels, all driven by character data, not code:

- **Which modalities are used.** `MultimodalSignalSelector` keeps a modality only if `Math.random() <= OAC` (baseline expressivity; Camille uses `BehaviorPlanner/Baseline/baseline.xml`: OAC 0.95, head 0.8, one modality 0.4). With `deictic-youpoint`, 12 runs gave the full gesture 8 times, torso/head only twice, nothing twice. **Fixed in the test configs** (`minimal-headless`, `minimal-headless-activemq`, `minimal-visual-activemq`): their Ini Manager loads `Configurations/Minimal/deterministic.ini` over `Greta.ini`, which maps `CAMILLE` to `Common/Data/characters/Camille_deterministic.ini` (a copy of `Camille.ini` plus `BASELINE = baseline_deterministic.xml`, OAC = 1.0 everywhere). Same movement on every run afterwards. `minimal-visual` and `Camille.ini` are unchanged. Keep `Camille_deterministic.ini` in sync with `Camille.ini`.
- **Which combination of signals.** Among the combinations whose summed preference is within 0.1 of the best, one is drawn at random (`MultimodalSignalSelector.java:230-253`), whatever the OAC.
- **Which alternative of a signal.** Lexicon entries with `<alternative probability=...>` (e.g. `deictic-you`: four pointing gestures) are drawn regardless of OAC (`SignalItem.java:160-183`).
- *Corrected 2026-12-20.* This page said that the test FML only use intentions without alternatives. They do not: every spoken FML (15 of 16; two in `12`) ends its speech with a `boundary type="LL"`, and `boundary-LL` (`lexicon_Camille.xml:1544-1557`) is drawn at both levels above: head `DOWN_LEFT` (or `DOWN_RIGHT`, `DOWN_ASIDE_LEFT`, `DOWN_ASIDE_RIGHT`, `head=NeutralPosition`) or face `frown` (or `neutral`). Observed: in the `greta.log` of 2026-12-20 (not tracked), `s1b_0` was a `HeadSignal` 14 times and a `FaceSignal` 17 times, test 03 among both. The other intentions of the tests have no alternatives in `lexicon_Camille.xml`. The goldens still pass because the boundary is short and at the end of speech (FAP is compared during speech only; BAP allows 10 % of frames off per channel). So the test configuration does not make the Planner deterministic.

Other findings:
- In an FML file, the `<bml>` block is read **only for `<speech>`** (`FMLTranslator`): a `<gaze>`, `<head>` or `<gesture>` there is silently ignored. Gaze in FML: `performative type="lookleft"` (head ≈ 14°, eyes). It still varies slightly (7 or 14 head channels moving). The missing end callbacks seen at first came from the gaze bug below.
- Head nods (`nod`, `NOD`, `Nod_Big`) all give the same ≈ 2° movement: the sizes of `HeadGestures.xml` do not seem to apply (Behavior Realizer, not investigated).

## Gaze bug: requests that never end (fixed 2026-12-14)

After a few gazes (FML `15-regard`, and `07-emotion-tristesse` whose sadness includes a gaze), requests stopped receiving their `end` callback, then every following request did too (laugh, plain sentences). Cause, in `GazeKeyframeGenerator` (Behavior Realizer):

1. A "gaze expression" builds its eye frames with an `AUAPFrameInterpolator` kept for the whole session, and **never cleared it**: each new gaze sent again the frames of every previous gaze.
2. Those old frames already carried absolute times (`AUs_at_36.08`); the Realizer added the request start to them a second time (36.08 + 48.06 = 84.14 s).
3. The Realizer ends a request at its last keyframe (`lastKeyFrameTime`), and in blend mode this value is a maximum that never goes down: the end moved tens of seconds away for that request and all the following ones.

The delay was about the Greta clock at the previous gaze, so it grew during a session: early gazes ended late but within the wait, later ones did not. Fix: `interpolator.clear()` after use, as `FaceKeyframeGenerator` does (branch `fix/regard-interpolateur-vide`). The earlier fix `fix/regard-copie-pose-repos` (copies in `handleGazeStillInProgress`) is sound but was not this case.

## Reference tests (phase 2.3)

`tests/test_reference.py` compares each FML of `tests/fml/` with `tests/golden/`; values and reasons in `tests/tolerances.toml`. Measured after the gaze fix, on 3 complete runs plus the references:

- **BAP**: same frames ±1 (the audio start, origin of the frame numbers, falls between two frames); values within 3000 (≈ 1.7°). The gaps of ~1440 seen then were put down to arm noise; most likely they are the boundary head, drawn by the Planner (*corrected 2026-12-22*).
- **FAP**: during speech, noise under ~35 on 90 % of frames; tolerance 150. Eyes (FAP 23–26) not compared.
- **`07-emotion-tristesse` has two variants** (`tests/golden/07-emotion-tristesse/` and its `short/` subfolder). In `emotion-sadness` (`bin/BehaviorPlanner/IntentionLexicon/lexicon_Camille.xml`, the lexicon of the test configuration, `Camille_deterministic.ini:12`; identical in `lexicon.xml`) only the face is required; the gesture `adjectival=dispersed` and the gaze `look_down` are optional and come together. The Planner left both out in 2 of 5 runs on 2026-12-15: head and face only, request ≈ 1.5 s shorter (3.71 s instead of 5.17 s in the Realizer).
- **Emotions are not drawn by `MSESelector`** (*corrected 2026-12-20*; this page said that emotions with an MSE version are). `MSESelector.acceptIntention` always returns `false` (`MSESelector.java:1133-1138`), so every intention, emotions included, goes through `MultimodalSignalSelector` and the three levels above. `06` (`emotion-joyStrong`) and `09` (`emotion-small_anger`) have no alternatives in `lexicon_Camille.xml`.
- **Sensitivity**: moving the hands of the beat `Beat_Pos_B_Social` closer to the body makes `04` and `11` fail (8 arm channels, up to ≈ 32°), the others pass. Halving AU12 of `joy` is not seen: during speech the smile is faint in the FAP (≈ 200–470), the lip movement dominates the mouth.

## Consequences for phase 2

- **Audio:** compare duration (and phoneme timings), **not the bytes**.
- **BAP:** frame numbers and masks must match exactly; values within a tolerance (or a fixed seed, but that means touching the Planner/Realizer, which is forbidden by the roadmap).
- **FAP:** compare over the speech window only, with a time tolerance (±1 frame) and on values.
- **Recording:** `faps.tsv` keeps growing as long as Greta runs (resting face). Phase 2 must stop the recording or cut at the end of the request.
