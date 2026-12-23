"""Records what Greta's own classes compute for the face and the lips: keyframes of action units, phonemes, FAP frames
(stage 3 of the Rust core).

Compiles FaceProbe.java against the compiled jars (`ant -f build-all.xml`; JDK 8 in JAVA_HOME) and runs it from bin/,
one JVM per session. Below is what the sessions are and how the files read. Never edit the output by hand:
record again and say why in the commit message. Stdlib only, except for --check-golden (numpy, from the repo's uv
environment).

    JAVA_HOME=<JDK 8> uv run python rust/crates/greta-core/tests/fixtures/face/record.py [session…]
    uv run python rust/crates/greta-core/tests/fixtures/face/record.py --check-golden

Sessions
--------

Each request starts 13 ms into a 40 ms frame, one second or more after the end of the previous one, unless told
otherwise. Except in `stream` and `modes`, each has an empty timeline to itself: its frames are what it gives alone.

- `pass1`, `pass2`, `pass3` (requests: 15 each; face, lip frames: 1472, 1537, 1306; 1666 each): the 45 recorded BML of
  `../java/` with audio, so all but the laugh of 10
- `whole` (requests: 15; face, lip frames: 1536; 1666): pass 2, on a whole frame (a known Java bug)
- `names` (requests: 128; face, lip frames: 6276; —): the 127 face and gaze names of `lexicon_Camille.xml`, one per
  request, `faceexp=neutral` twice because the lexicon gives it to a face and to a gaze; times, intensity and TMP go
  through fixed lists, with intensities of 0 and above 1 and TMP outside 0..1
- `faces` (requests: 11; face, lip frames: 631; —): faces that overlap, contain each other, share their frames, follow
  each other, or last no time or one frame; a face with a gaze; two gazes, given in the reverse order of their times
- `phonemes` (requests: 21; face, lip frames: —; 1604): no BML: all 256 ordered pairs of the 16 types of phoneme that a
  viseme can give, in 8 requests; 8 random lists; a consonant and a vowel, a single vowel, a list without pauses, one
  that ends in two, one of pauses only
- `tension` (requests: 21; face, lip frames: —; 1604): `phonemes` with the lip tension of `default.ini` (50 above, 70
  below) instead of Camille's (0, 0)
- `stream` (requests: 8; face, lip frames: 764 blended): the whole chain in one timeline: 07; 08 one second later; 15,
  16, the laugh of 10 and a `joy` without speech, each once the one before is over; 12, and 03 three seconds later,
  during its second sentence
- `modes` (requests: 10; face, lip frames: 906 blended): as `stream`, with requests that do not blend: 14, 02 two
  seconds later, `replace`; 08, 15 one second later, `replace`; 07, 03 one second later, `append`; `joy`, `surprise` one
  second later, `replace`; `joy`, and one second later what a cancel plays (`rest`), `replace`

44 requests of `names` have only empty keyframes: the 41 faces that the library does not have, and the entries without
action units (`neutral`, twice, and `embarrassment_signal_9`). The 11 gazes without an entry look straight ahead: AU 61
to 64 at 0.

What the loopback BML loses is put back: the names of the gazes of 07 (`look_down`) and 15 (`look_left`), as the lexicon
gives them for these FML, and the audio, whose phonemes come from `tests/tts/*.events` as `AzureTTS` makes them. In each
of the 48 recorded speeches the last phoneme has a negative duration: Azure gives its viseme after the end of the audio.

Files
-----

Text, LF. In each, `request <name> <clock> <start>` begins a request: Greta's clock when the realizer got it, and the
`absoluteStartTime` it chose, in seconds, then how it joins the one before, if not by `blend`. Numbers are written by
Java's `Double.toString`, so nothing is rounded. Times are relative to `start` (off by the rounding of `start + offset`,
up to 1e-13).

- `<session>.bml`: `request <name>`, then the BML, for the requests that are not in `../java/`.
- `<session>.keys`, in the order of Java's list:
  - `set <signal> <reference|tmp|start> <value>`: what the BML cannot carry and the probe sets on the signal before the
    realizer gets it: the name of a gaze, the TMP of a face, the start of the second speech of 12, which is
    `s1:end+0.3`;
  - `phonemes <offset> <type>:<seconds> …`: a speech, before the Lip Model adds pauses to the list;
  - `au <offset> <unit><r|l>=<value> …`: a keyframe with the units it marks; nothing after the offset if it marks none.
- `<session>.fap`: `face`, then the frames of the Simple AU Performer; `lips`, then those of the Lip Model, one part per
  speech. In each part, `channels <c1> <c2> …` each time the set of channels changes, and a line `<number> <v1> <v2> …`
  per frame, with Java's absolute frame number. A frame that sets nothing has only its number.
- `stream.fap`, `modes.fap`: what the Lip Blender gives out, one frame per number, without `request` lines: `out
  <request>` each time the id changes (`-` for an id that Java makes up, `AU Interpolation`), then the frames as above.
- `data.tsv`, tab-separated: `expression <name> <unit><r|l>=<intensity> …` for each entry of the face library; `unit
  <n><r|l> <value> <fap>=<value> …`: the FAPs of each action unit 1 to 64 and side, at 1000, 333 and 2500.
- `timeline.tsv`: 40 random scripts on `AUAPFrameInterpolator`, read 4 frames ahead of the clock: `script <n>`, then in
  the order they were made `blend <request or -> <frame>:<unit><r|l>=<value>,… …`, its keys as given, not sorted, and
  `read <frame> <clock> <request or -> <units>`, or `none` past the last key.

In `stream` Java's threads are replaced by one order, the one decided for the port: per frame number, 13 ms into the
frame, the Lip Model sends what is due, the timeline is read 4 frames ahead, the blender ticks. The first request comes
before the tick of its frame, the others after it. The Lip Model keeps its own thread, which the probe waits for.
"""

import hashlib
import itertools
import json
import os
import random
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[5]
BIN = REPO / "bin"
CLASSPATH = os.pathsep.join(["Common/Lib/Internal/*", "Common/Lib/External/*"])
LEXICON = BIN / "BehaviorPlanner/IntentionLexicon/lexicon_Camille.xml"
JAVA = HERE.parent / "java"
INTO_FRAME = "@13"  # ms into a second, so into a frame, as the measured starts of the goldens
WHOLE_FRAME = "@0"

# The gazes that the loopback BML loses: what the lexicon gives the intentions of these FML.
LOST_GAZES = {"07": "gaze=look_down", "15": "gaze=look_left"}

# For `names`: each list is read round and round, and their lengths have no common divisor, so that the names meet many
# combinations. TMP is limited to 0..1 and the intensity to 0..1 for the times, not for the values.
START = [0.05, 0.9, 0.4]
TMP = [0.0, 1.0, 0.4, -0.5]
LENGTH = [2.0, 0.6, 1.2, 0.3, 3.0, 0.9, 2.4]
INTENSITY = [1.0, 0.6, 1.3, 0.25, 0.9, 1.0, 0.0, 0.5, 2.0, 0.75, 0.1]

# The sixteen types that a viseme of Azure can give (AzureTTSConstants, ClientPhoneme).
SOUNDS = "pause a1 a o e y w r l s SS th f d k p".split()
LASTING = [0.0875, 0.05, 0.1, 0.0, 0.0625, 0.15, 0.0375, 0.2, 0.075, 0.4, 0.1125]


def audio():
    """{SHA-256 of the audio a request gave out: its recordings in tests/tts}, for one speech and for two in a row."""
    wavs = {path: path.read_bytes() for path in sorted((REPO / "tests/tts").glob("*.wav"))}
    found = {hashlib.sha256(data).hexdigest(): [path] for path, data in wavs.items()}
    for (a, first), (b, second) in itertools.permutations(wavs.items(), 2):
        found[hashlib.sha256(first + second).hexdigest()] = [a, b]
    return found


def spoken(wav):
    """The visemes of a recording, each until the next one, the last until the end of the audio, as AzureTTS makes its
    phonemes (trimUnprocessedEventsBuffer); the probe turns the ids into types. And the length of the audio."""
    length = wav.stat().st_size // 32 / 1000
    words = [line.split() for line in wav.with_suffix(".events").read_text(encoding="utf-8").splitlines()]
    visemes = sorted(((float(w[1]) / 1000, w[2]) for w in words if w[0] == "viseme"), key=lambda v: v[0])
    ends = [at for at, _ in visemes[1:]] + [length]
    if len(visemes) < 3:
        sys.exit(f"{wav.name}: fewer than 3 visemes, Java adds pauses")
    return "phonemes " + " ".join(f"{id}:{end - at!r}" for (at, id), end in zip(visemes, ends)), length


def recorded(name, when, recordings):
    """A recorded request (../java/); a laugh leaves no BML."""
    data = json.loads((JAVA / f"{name}.json").read_text(encoding="utf-8"))
    bml = "".join(data["bml"]) or "<bml composition=\"blend\"/>"
    more = []
    wavs = recordings[data["audio_sha256"]] if data["audio_sha256"] else []
    for i, wav in enumerate(wavs):
        phonemes, length = spoken(wav)
        more.append(phonemes)
        if i + 1 < len(wavs):  # the second speech of 12 starts at s1:end+0.3
            more.append(f"set s{i + 2} start {length + 0.3!r}")
    if name[:2] in LOST_GAZES:
        gazes = [node.get("id") for node in ET.fromstring(bml.encode()).iter() if node.tag.endswith("gaze")]
        if len(gazes) != 1:
            sys.exit(f"{name}: {len(gazes)} gazes")
        more.append(f"set {gazes[0]} reference {LOST_GAZES[name[:2]]}")
    return name, when, bml, more


def passes(number, when, recordings):
    names = sorted(path.stem for path in JAVA.glob(f"*-{number}.json"))
    return [recorded(name, when, recordings) for name in names if not name.startswith("10-")]  # 10 is a laugh


def face(name, start, end, intensity=1.0, tmp=0.0):
    lexeme = name.partition("=")[2]
    return (f'<face id="ID" start="{start:.3f}" end="{end:.3f}" amount="{intensity:.3f}">'
            f'<lexeme lexeme="{lexeme}"/></face>',
            f"set ID tmp {tmp}")


def gaze(name, start, end):
    return (f'<gaze id="ID" start="{start:.3f}" end="{end:.3f}" offsetAngle="0.0" offsetDirection="FRONT" target=""/>',
            f"set ID reference {name}")


def made(name, *signals):
    nodes, more = zip(*((node.replace("ID", f"n_{i}"), line.replace("ID", f"n_{i}"))
                        for i, (node, line) in enumerate(signals)))
    return name, INTO_FRAME, '<bml composition="blend">\n' + "\n".join(nodes) + "\n</bml>", list(more)


def names():
    """Each name that Camille's lexicon gives a face or a gaze, as what it is there, in its order."""
    uses = {}
    for signal in ET.parse(LEXICON).getroot().iter("signal"):
        if signal.get("modality") in ("face", "gaze"):
            for item in (signal, *signal.iter("alternative")):
                uses.setdefault((signal.get("modality"), item.get("name").lower()), item.get("name"))
    requests = []
    for i, ((modality, _), name) in enumerate(uses.items()):
        start = START[i % len(START)]
        end = start + LENGTH[i % len(LENGTH)]
        requests.append(made(f"name-{i + 1:03}", gaze(name, start, end) if modality == "gaze" else
                             face(name, start, end, INTENSITY[i % len(INTENSITY)], TMP[i % len(TMP)])))
    return requests


def faces():
    joy, surprise, sadness = "faceexp=joy", "faceexp=surprise", "faceexp=sadness"
    left, down, unknown = "gaze=look_left", "gaze=look_down", "gaze=look_at"
    return [
        made("overlap", face(joy, 0.2, 2.2), face(surprise, 1.0, 3.0)),
        made("inside", face(joy, 0.2, 3.2), face(sadness, 1.0, 2.0)),
        made("same-frames", face(joy, 0.5, 2.0, 0.7), face(surprise, 0.5, 2.0)),
        made("no-time", face(joy, 1.0, 1.0)),
        made("one-frame", face(joy, 1.0, 1.05)),
        made("in-a-row", face(joy, 0.2, 1.2), face(sadness, 1.2, 2.2)),
        made("face-gaze", face(joy, 0.2, 2.2), gaze(left, 0.5, 2.5)),
        made("face-unknown-gaze", face(joy, 0.2, 2.2), gaze(unknown, 0.5, 1.5)),
        made("unknown-face-gaze", face("faceexp=frown", 0.2, 0.7), gaze(down, 0.5, 2.5)),
        made("two-gazes", gaze(down, 1.0, 2.6), gaze(left, 0.2, 1.4)),
        made("two-gazes-face", gaze(down, 1.0, 2.6), gaze(left, 0.2, 1.4), face(joy, 0.5, 1.5)),
    ]


def pairs():
    """A walk through every ordered pair of sounds, doubled ones included: a de Bruijn sequence, closed."""
    left = {a: list(range(len(SOUNDS))) for a in range(len(SOUNDS))}
    path, walk = [0], []
    while path:  # Hierholzer
        if left[path[-1]]:
            path.append(left[path[-1]].pop())
        else:
            walk.append(path.pop())
    walk.reverse()
    if len(set(zip(walk, walk[1:]))) != len(SOUNDS) ** 2:
        sys.exit("the walk misses a pair of sounds")
    return [SOUNDS[i] for i in walk]


def phonemes():
    walk, draw = pairs(), random.Random(20261222)
    eighth = len(SOUNDS) ** 2 // 8
    lists = {f"pairs-{i + 1}": walk[i * eighth:(i + 1) * eighth + 1] for i in range(8)}
    for i in range(8):
        lists[f"random-{i + 1}"] = [SOUNDS[int(draw.random() * len(SOUNDS))] for _ in range(30)]
    timed, turn = {}, 0
    for name, sounds in lists.items():
        timed[name] = [(sound, LASTING[(turn + k) % len(LASTING)]) for k, sound in enumerate(sounds)]
        turn += len(sounds)
    timed["two"] = [("d", 0.1), ("a", 0.2)]
    timed["one-vowel"] = [("a", 0.3)]
    timed["no-pauses"] = [("s", 0.1), ("o", 0.15), ("p", 0.08)]
    timed["two-pauses-after"] = [("pause", 0.05), ("a", 0.2), ("l", 0.1), ("pause", 0.1), ("pause", 0.1)]
    timed["silence"] = [("pause", 0.10000000149011612)] * 3  # what Java makes of a speech without a viseme
    return [(name, INTO_FRAME, None, ["phonemes " + " ".join(f"{sound}:{length!r}" for sound, length in sounds)])
            for name, sounds in timed.items()]


def stream(recordings):
    return [
        recorded("07-2", INTO_FRAME, recordings),
        recorded("08-2", "+1", recordings),
        recorded("15-2", INTO_FRAME, recordings),
        recorded("16-2", INTO_FRAME, recordings),
        recorded("10-2", INTO_FRAME, recordings),
        made("joy", face("faceexp=joy", 0.2, 2.2)),
        recorded("12-2", INTO_FRAME, recordings),
        recorded("03-2", "+3", recordings),
    ]


def modes(recordings):
    """Requests that do not blend with the one before them. "rest" is what a cancel plays, in place of a BML. Each
    `replace` that speaks does so at once, and none comes over a sentence without speaking: there Java's lips go on
    (a known Java bug)."""
    def then(request, when, mode):
        name, _, bml, more = request
        return name, when, bml, more, mode

    joy = made("joy", face("faceexp=joy", 0.2, 2.2))
    return [
        recorded("14-2", INTO_FRAME, recordings),
        then(recorded("02-2", None, recordings), "+2", "replace"),
        recorded("08-2", INTO_FRAME, recordings),
        then(recorded("15-2", None, recordings), "+1", "replace"),
        recorded("07-2", INTO_FRAME, recordings),
        then(recorded("03-2", None, recordings), "+1", "append"),
        joy,
        then(made("surprise", face("faceexp=surprise", 0.1, 1.5)), "+1", "replace"),
        joy,
        ("rest", "+1", "rest", [], "replace"),
    ]


def sessions():
    """{session: (what the probe does, requests)}; a request is (name, when, BML or None, additions to it), and its mode
    if it is not `blend`."""
    recordings = audio()
    return {
        "pass1": ("session", passes(1, INTO_FRAME, recordings)),
        "pass2": ("session", passes(2, INTO_FRAME, recordings)),
        "pass3": ("session", passes(3, INTO_FRAME, recordings)),
        "whole": ("session", passes(2, WHOLE_FRAME, recordings)),
        "names": ("session", names()),
        "faces": ("session", faces()),
        "phonemes": ("session", phonemes()),
        "tension": ("tension", phonemes()),
        "stream": ("stream", stream(recordings)),
        "modes": ("stream", modes(recordings)),
    }


def record(chosen):
    java_home = os.environ.get("JAVA_HOME")
    if not java_home:
        sys.exit("set JAVA_HOME to a JDK 8")
    everything = sessions()
    tables = ["data", "timeline"]
    unknown = [name for name in chosen if name not in (*everything, *tables)]
    if unknown:
        sys.exit(f"no such session: {', '.join(unknown)}")
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        subprocess.run([f"{java_home}/bin/javac", "-encoding", "UTF-8", "-cp", CLASSPATH, "-d", str(tmp),
                        str(HERE / "FaceProbe.java")], cwd=BIN, check=True)

        def probe(*args):
            run = subprocess.run([f"{java_home}/bin/java", "-Djava.awt.headless=true", "-cp",
                                  f"{tmp}{os.pathsep}{CLASSPATH}", "FaceProbe", *args],
                                 cwd=BIN, capture_output=True, text=True, timeout=300)
            if run.returncode:
                sys.exit(f"FaceProbe {args[0]}: {run.stderr[-2000:]}")

        def session(name):
            if name in tables:
                probe(name, str(HERE / f"{name}.tsv"))
                return name
            kind, requests = everything[name]
            folder = tmp / f"in-{name}"
            folder.mkdir()
            listing = []
            for i, (request, when, bml, more, *mode) in enumerate(requests):
                source = {None: "-", "rest": "rest"}.get(bml, folder / f"{i}.bml")
                if source not in ("-", "rest"):
                    source.write_text(bml, encoding="utf-8")
                (folder / f"{i}.more").write_text("".join(line + "\n" for line in more), encoding="utf-8")
                listing.append(f"{request}\t{when}\t{source}\t{folder / f'{i}.more'}\t"
                               f"{mode[0] if mode else 'blend'}\n")
            (folder / "list").write_text("".join(listing), encoding="utf-8")
            probe(kind, str(folder / "list"), str(HERE / name))
            own = {request: bml for request, _, bml, *_ in requests
                   if bml not in (None, "rest") and not (JAVA / f"{request}.json").exists()}
            if own:
                text = "".join(f"request {request}\n{bml.strip()}\n" for request, bml in own.items())
                (HERE / f"{name}.bml").write_text(text, encoding="utf-8", newline="\n")
            return f"{name}: {len(requests)} requests"

        with ThreadPoolExecutor(4) as pool:
            for done in pool.map(session, chosen or [*tables, *everything]):
                print(done)


def read_frames(path):
    """{request: (first frame number, face frames, lip frames)} of a .fap file, frames as {number: {channel: value}}."""
    requests, channels = {}, []
    for line in path.read_text(encoding="utf-8").splitlines():
        kind, *rest = line.split()
        if kind == "request":
            face, lips = {}, {}
            requests[rest[0]] = int(float(rest[2]) * 25), face, lips
        elif kind in ("face", "lips"):
            frames = face if kind == "face" else lips
        elif kind == "channels":
            channels = [int(c) for c in rest]
        else:
            frames[int(kind)] = dict(zip(channels, map(int, rest), strict=True))
    return requests


HALF = (3, 4, 5, 8, 9, 10, 11, 16, 17, 51, 52, 55, 56, 57, 58, 63)
LIPS_HELD = 5  # LipBlender.LIP_STATE_HOLD_FRAMES
SHARED = (6, 7, 12, 13, 41, 42, 53, 54, 59, 60, 61, 62)


def blended(face, lips):
    """LipBlender.blend, one value per FAP; without a mark, 0. Without lips, the face as it is."""
    if lips is None:
        return [face.get(c, 0) for c in range(70)]
    share = lips.get(1, 0) / 1000
    out = [face.get(c, 0) for c in range(70)]
    for c in HALF:
        out[c] = int((out[c] + lips.get(c, 0)) / 2)
    for c in SHARED:
        out[c] = int(out[c] * (1 - share) + lips.get(c, 0) * share)
    return out


def check_golden():
    """Every frame of tests/golden/ is the blend of Java's lip frame of its time and its face frame 3 to 5 later, within
    1 unit on every channel; after the last face frame, that one or one of the two before it (a tick was skipped); more
    than 5 frames after the last lip frame, the face alone. One shift of 0 or 1 frame per FML (12: of up to 1 more or
    less, its sentences may start one frame apart), and the pass of the three that explains the most, since the
    planner's draws differ. What is left must be among the first three frames, where the previous request's face may
    still be held; the eyes of 16 are those of 15, recorded before it."""
    import numpy as np

    recorded_passes = [read_frames(HERE / f"pass{p}.fap") for p in (1, 2, 3)]
    total, left, problems = 0, 0, 0
    for golden in sorted((REPO / "tests/golden").iterdir()):
        with np.load(golden / "faps.npz") as z:
            numbers, mask, values = z["frame"], z["mask"], np.where(z["mask"], z["values"], 0)
        if not len(numbers):
            continue
        fml = golden.name[:2]
        held = {23, 24} if fml == "16" else set()

        def explained(request, frame, shift, seen):
            first, face, lips = request
            for shift in (shift, shift - 1, shift + 1) if fml == "12" else (shift,):
                at = first + int(frame) + shift
                spoken = max((n for n in lips if n <= at), default=None)
                if spoken is None:
                    continue
                mouth = lips[spoken] if at <= spoken + LIPS_HELD else None
                last = max(face, default=None)
                for ahead in (4, 5, 3):
                    options = [None] if last is None else [min(at + ahead, last)]
                    if last is not None and at + ahead > last:
                        options += [last - 1, last - 2]
                    for option in options:
                        wanted = blended(face.get(option, {}), mouth)
                        if all(abs(int(seen[c]) - wanted[c]) <= 1 for c in range(1, 70) if c not in held):
                            return True
            return False

        best = min(
            ([int(n) for n, seen in zip(numbers, values) if not explained(requests[f"{fml}-{p}"], n, shift, seen)]
             for p, requests in enumerate(recorded_passes, 1) for shift in (0, 1)),
            key=len)
        wrong = any(n > 2 for n in best)
        total, left, problems = total + len(numbers), left + len(best), problems + wrong
        print(f"{golden.name:24} {len(numbers):4} frames, not explained: {best or 'none'}", "PROBLEM" if wrong else "")
    print(f"{total} frames, {left} not explained")
    return problems


if __name__ == "__main__":
    if sys.argv[1:] == ["--check-golden"]:
        sys.exit(check_golden() and 1)
    record(sys.argv[1:])
