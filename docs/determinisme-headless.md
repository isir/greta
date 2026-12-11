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
3. **Body.** Random draws in `BodyAnimationPerformer` (arm noise, BAP emitter: ≈ 43 calls), the shoulder phase in `ShoulderKeyframeGenerator` (Behavior Realizer), and signal choices in the Planner (`MSESelector`, `MultimodalSignalSelector`, `SignalItem`). Timing stays stable, only values differ.
4. **FAP emission timing.** The face interpolator sends its frames from a thread driven by the clock (`FaceKeyframePerformer.startInterpolation`), so a few frame times differ from one run to the next (11/150), and the "resting face" frames keep coming after the speech as long as Greta runs.

## Consequences for phase 2

- **Audio:** compare duration (and phoneme timings), **not the bytes**.
- **BAP:** frame numbers and masks must match exactly; values within a tolerance (or a fixed seed, but that means touching the Planner/Realizer, which is forbidden by the roadmap).
- **FAP:** compare over the speech window only, with a time tolerance (±1 frame) and on values.
- **Recording:** `faps.tsv` keeps growing as long as Greta runs (resting face). Phase 2 must stop the recording or cut at the end of the request.
