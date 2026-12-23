"""Records what Greta's own classes compute for the body: keyframes and BAP frames (stage 2 of the Rust core).

Compiles BodyProbe.java against the compiled jars (`ant -f build-all.xml`; JDK 8 in JAVA_HOME) and runs it from bin/,
one JVM per session. Below is what the sessions are and how the files read. Never edit the output by hand:
record again and say why in the commit message. Stdlib only, except for --check-golden (numpy, from the repo's uv
environment).

    JAVA_HOME=<JDK 8> uv run python rust/crates/greta-core/tests/fixtures/body/record.py [session…]
    uv run python rust/crates/greta-core/tests/fixtures/body/record.py --check-golden

Sessions
--------

Each request starts 13 ms into a 40 ms frame, one second or more after the end of the previous one, unless told
otherwise.

- `pass1`, `pass2`, `pass3` (requests: 16 each; frames: 1882, 1880, 1880): the 48 recorded BML of `../java/`
- `half` (requests: 16; frames: 1870): pass 2, 20 ms into a frame (a known Java bug)
- `sweep` (requests: 173; frames: 11973): every gesture (173), head (38) and torso (29) that `lexicon_Camille.xml` names
  and a library has, one of each per request; times, SPC, TMP, FLD, PWR and REP go through fixed lists, which reach the
  five ease functions. Only every 5th frame is kept
- `squeezed` (requests: 7; frames: 249): gestures of up to 11 poses with less time than these need, which the sweep
  never does, and one that must be ready at 0
- `gazes` (requests: 6; frames: 854): gazes too short for the head to get there, two in a request, one with a nod that
  begins before it or ends after it
- `spines` (requests: 10; frames: 716): heads that overlap, add up to more than 1, repeat, or are found by their lexeme;
  a head that lasts no time, which gives no frame; torsos with angles, which the next torso starts from. No recorded
  request has any of these. Only every 5th frame is kept
- `unknown-head` (requests: 1; frames: 64): 03 with a head that no library has
- `unknown-torso` (requests: 2): 03 with a torso that no library has, then 04: Java throws for both (a known Java bug,
  which the port fixes)
- `two-gestures` (requests: 1; frames: 186): the gestures of 04 and 05 in one request, the second starting 0.65 s after
  the end of the first
- `chained` (requests: 65; frames: 8468): three gestures each, from 1.7 s apart to overlapping by 1.1 s: 13 shapes of
  one hand or both and of 1 to 11 poses, 10 times one of them is left out. Only every 5th frame is kept
- `overlap-gestures` (requests: 2; frames: 26 + 83): 04, then 05 one second later
- `overlap-gaze` (requests: 3; frames: 86 + 130 + 83): 07, itself 3.4 s later while the neck is turned to the right,
  then 15 once all is over
- `rest` (requests: 3; frames: 21; 26 + 20): what a cancel plays, alone; then 04, and it again one second later,
  `replace`
- `append` (requests: 3; frames: 83, 83, 64): 04; 05 one second later and 03 0.2 s after that, both `append`: each
  starts when the one before ends
- `replace` (requests: 6; frames: 26 + 83; 31 + 83; 26 + 19): 04, 05 one second later; 07, 04 1.2 s later; 05, a gesture
  of 0.7 s (`brief`) one second later; the second of each `replace`
- `halt` (requests: 6; frames: 26 + 83; 26 + 70; 31 + 83): 04, 05 one second later; 05, `brief` one second later; 07, 04
  1.2 s later; the second of each `replace` with the reaction HALT
- `overlap` (requests: 4; frames: 26 + 83; 26 + 45): the first two pairs of `halt`, with OVERLAP. A session of its own:
  OVERLAP changes the holds of later HALTs (a known Java bug)

`rest` in the last sessions is the signal that `CancelableFMLReceiver.cancelNow` makes; nothing is removed first, as a
cancel does (a known Java bug).

Left out of the sweep: the gestures of the category `rest`, which the port refuses, and the names of the lexicon that no
library has.

Files
-----

Text, LF. In each, `request <name> <clock> <start>` begins a request: Greta's clock when the realizer got it, and the
`absoluteStartTime` it chose, in seconds, then how it joins the one before, if not by `blend`. A request that made Java
throw has `-` as start and the line `throws <exception>` instead of data. Numbers are written by Java's
`Double.toString`, so nothing is rounded.

- `<session>.bml`: `request <name>`, then the BML, for the requests that are not in `../java/`.
- `<session>.kf`: the body's keyframes in the order the performers get them, taken before the performer changes them;
  tab-separated; times are relative to `start` (off by the rounding of `start + offset`, up to 1e-13).
  - `extent <first> <last>`: the first and the last keyframe of any modality, which set the length of the frames;
  - `head <time> <id> <sagittal> <vertical> <lateral> <pwr>`, an angle being `<value>:<direction or ->`;
  - `torso`: the same, then the joints' quaternions, `<joint>=<x>,<y>,<z>,<w>;…` sorted by name, or `-`;
  - `hand <time> <id> <left|right> <shape> <x> <y> <z> <wrist> <global|local> <openness> <fld> <pwr>
    <stroke_end|useless> <object>`: the wrist's quaternion `<x>,<y>,<z>,<w>`; `<object>` numbers the distinct `Hand`
    objects of the request, because the performer's spline changes them in place;
  - the ids `gazegenerator_<n>` and `restgenerator_<n>` are written without their number, which counts the JVM's.
- `<session>.bap`: `frames <count> every <k>`: how many frames Java gave out, and that every `k`th is here; then
  `channels <c1> <c2> …` each time the set of channels changes, and a line `<number> <v1> <v2> …` per frame, with Java's
  absolute frame number. Channel 0 (`null_bap`) is never sent and left out. A frame that sets nothing has only its
  number.
- `math.tsv`: method, inputs, result, tab-separated, of `greta.core.util.math.Quaternion`: 50 seeded draws per method,
  then identity, half turns and turns 0.001 rad from them, opposites, near and equal ends, `t` past 1, gimbal lock. The
  methods are named as in `src/math.rs`; quaternions are `x y z w`, a basis is its three vectors, Euler angles go in as
  degrees (`float`) and come out as radians.
- `ik.tsv`: `joint <name> <local position> <world position>` of the skeleton, then per arm 40 targets: `<left|right>
  <target> <openness> <loops> <shoulder> <elbow>`, `openness` already scaled as `ArmIKsolver` takes it, `loops` how many
  times it iterated (150 at most).
- `data.tsv`: the character's data as the performer holds them: `joint <name> <BAP of X> <Y> <Z>` (`JointType`, 0 for an
  axis it does not have); `bone <name> <world position at rest>`; `head` and `torso` with their greatest angles in
  degrees; `shape <name> <left|right> <joint>=<x>,<y>,<z>,<w>;…` for every shape of the character's file and the
  default's.

The frames of a request are those Java gave out under its id. A request that overlaps the previous one has no frame for
the moment it starts: the previous one's was already sent (`BodyAnimationBapBlender.java:106`).
"""

import json
import os
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[5]
BIN = REPO / "bin"
CLASSPATH = os.pathsep.join(["Common/Lib/Internal/*", "Common/Lib/External/*"])
LEXICON = BIN / "BehaviorPlanner/IntentionLexicon/lexicon_Camille.xml"
LIBRARIES = BIN / "BehaviorRealizer/BehaviorLexicon"
INTO_FRAME = "@13"  # ms into a second, so into a frame: far from the half frame, as the measured starts of the goldens
HALF_FRAME = "@20"

# The sweep's timing and expressivity: each list is read round and round, and their lengths differ, so that the
# shapes meet many combinations. PWR reaches the five ease functions (linear under 0.1, then up to 0.3, 0.7, 0.95 and
# above), in full on the strokes and halved elsewhere.
READY = [0.05, 0.9, 0.4]
LENGTH = [2.0, 0.6, 1.2, 2.0, 0.3]
INTENSITY = [1.0, 0.6]
SPC = [0.0, 1.0, -1.0, 0.5, -0.4]
TMP = [0.02, -0.7, 1.0, 0.3, -1.0, 0.0, 0.6]
FLD = [1.0, 0.0, 0.4, -0.6]
PWR = [0.6, 0.2, 1.0, -0.5, 0.45, 0.8, 0.0, 0.96, 0.1, 0.3, 0.7]
REP = [0.0, -0.1, 0.5, 1.0]


def recorded(name):
    """The recorded BML of a request (../java/); a laugh leaves none."""
    data = json.loads((HERE.parent / "java" / f"{name}.json").read_text(encoding="utf-8"))
    return "".join(data["bml"]) or "<bml/>"


def replaced(text, *pairs):
    for old, new in pairs:
        if text.count(old) != 1:
            sys.exit(f"{old!r} is {text.count(old)} times in the BML")
        text = text.replace(old, new)
    return text


def passes(number, when):
    names = sorted(p.stem for p in (HERE.parent / "java").glob(f"*-{number}.json"))
    return [(name, when, recorded(name)) for name in names]


def shapes():
    """The gesture, head and torso shapes that the lexicon names and a library has, in the lexicon's order. The
    `rest` gestures are left out: the port refuses them."""
    named = {"gesture": {}, "head": {}, "torso": {}}
    for signal in ET.parse(LEXICON).getroot().iter("signal"):
        if signal.get("modality") in named:
            for item in (signal, *signal.iter("alternative")):
                named[signal.get("modality")].setdefault(item.get("name").upper(), item.get("name"))
    gestures = {
        f"{g.get('category')}={g.get('id')}".upper()
        for file in ("gestuary.xml", "gestuary_camille.xml")
        for g in ET.parse(LIBRARIES / file).getroot().iter("gesture")
        if g.get("category").lower() != "rest"
    }
    heads = {k for h in ET.parse(LIBRARIES / "HeadGestures.xml").getroot() for k in (h.get("id"), h.get("lexeme")) if k}
    torsos = {t.get("id") for t in ET.parse(LIBRARIES / "TorsoGestures.xml").getroot()}

    def known(names, library):
        library = {k.strip().upper() for k in library}
        return [name for upper, name in names.items() if upper[upper.find("=") + 1 :].strip() in library]

    return (
        [name for upper, name in named["gesture"].items() if upper in gestures],
        known(named["head"], heads),
        known(named["torso"], torsos),
    )


def signal(tag, ident, shape, times, turn):
    values = {name: values[turn % len(values)] for name, values in
              (("intensity", INTENSITY), ("SPC.value", SPC), ("TMP.value", TMP), ("FLD.value", FLD),
               ("PWR.value", PWR), ("REP.value", REP), ("OPN.value", [0.0]), ("TEN.value", [0.0]))}
    at = " ".join(f'{name}="{value:.3f}"' for name, value in times)
    description = f"<reference>{shape}</reference>" + "".join(f"<{k}>{v:.3f}</{k}>" for k, v in values.items())
    return (f'<{tag} id="{ident}" lexeme="{shape}" {at}><description priority="1" type="gretabml">'
            f"{description}</description></{tag}>")


def sweep():
    gestures, heads, torsos = shapes()
    requests = []
    for i, gesture in enumerate(gestures):
        ready, length = READY[i % len(READY)], LENGTH[i % len(LENGTH)]
        signals = [signal("gesture", "g_0", gesture, (("ready", ready), ("relax", ready + 2.0)), i)]
        for tag, library in (("head", heads), ("torso", torsos)):
            if i < len(library):
                times = (("start", ready), ("end", ready + length))
                signals.append(signal(tag, f"{tag[0]}_0", library[i], times, i + 1))
        requests.append((f"sweep-{i + 1:03}", INTO_FRAME, together(signals)))
    if max(len(heads), len(torsos)) > len(gestures):
        sys.exit("fewer gestures than heads or torsos: the sweep would leave some out")
    return requests


def together(signals):
    return '<bml composition="blend">\n' + "\n".join(signals) + "\n</bml>"


def squeezed():
    """Gestures of many poses with less time than these need, down to none, which the sweep never gives them, and one
    that must be ready at the very start."""
    lengths = {"iconic=ScratchChest01": 0.3, "iconic=HandWave_Ges_R": 0.5, "iconic=TouchHands": 0.1,
               "performative=SafeLf01": 0.2, "deictic=Move_Ges_R": 0.05, "iconic=ScratchTempleLf01": 0.0}
    return [
        (shape.partition("=")[2], INTO_FRAME, together(
            [signal("gesture", "g_0", shape, (("ready", 0.9), ("relax", 0.9 + length)), turn)]))
        for turn, (shape, length) in enumerate(lengths.items())
    ] + [("at-once", INTO_FRAME, together(
        [signal("gesture", "g_0", "iconic=TouchHands", (("ready", 0.0), ("relax", 1.5)), 0)]))]


def gazes():
    """Gazes that no recorded request has: too short for the head to get there, two of them in a request, the one that
    ends last given first, and heads that begin before the gaze or end after it."""
    def gaze(ident, start, end):
        return (f'<gaze id="{ident}" start="{start:.3f}" end="{end:.3f}" offsetAngle="0.0" offsetDirection="FRONT" '
                f'target=""/>')

    def nod(start, end):
        return signal("head", "h_0", "Nod_Big", (("start", start), ("end", end)), 16)

    requests = {
        "short": [gaze("e_0", 0.5, 1.4)],
        "shorter": [gaze("e_0", 0.5, 0.6)],
        "apart": [gaze("e_0", 4.0, 7.0), gaze("e_1", 0.2, 3.2)],
        "crossing-gazes": [gaze("e_0", 1.0, 4.5), gaze("e_1", 0.2, 3.2)],
        "late-nod": [gaze("e_0", 0.2, 2.6), nod(2.0, 4.4)],
        "early-nod": [gaze("e_0", 1.2, 4.2), nod(0.2, 2.6)],
    }
    return [(name, INTO_FRAME, together(signals)) for name, signals in requests.items()]


def spines():
    """Heads and torsos that no recorded request has: heads that overlap, that add up to more than 1, that repeat or
    are found by their lexeme, and torsos with angles, which the next torso starts from."""
    requests = {
        "above-one": [("head", "RightTurn", 0.5, 2.5, 16), ("head", "RightTurn", 0.5, 2.5, 16)],
        "crossing": [("head", "LeftTurnUpward", 1.0, 3.2, 16), ("head", "RightTurnDownwardLeftTilt", 0.3, 2.0, 6)],
        "repeated": [("head", "Nod_Big", 0.2, 6.2, 16), ("head", "LeftTilt", 1.0, 2.0, 6)],
        "by-lexeme": [("head", "TILT", 0.1, 5.1, 16), ("head", "SHAKE", 0.1, 5.1, 3)],
        "same-end": [("head", "LeftTilt", 1.0, 3.0, 6), ("head", "Nod_Big", 0.2, 3.0, 16)],
        "no-time": [("head", "Nod_Big", 1.0, 1.0, 16)],
        "in-a-row": [("head", "ShakeLeftUpRight", 0.2, 1.0, 1), ("head", "shakerightdownleft", 1.0, 4.0, 16)],
        "torso-angles": [("torso", "LinearForwardBackwardSwing", 0.2, 1.2, 0), ("torso", "You", 1.5, 2.0, 1)],
        "torso-carried": [("torso", "LinearRLLateralSwing", 0.2, 1.0, 2), ("torso", "LinearRLVerticalSwing", 1.0, 2.0, 5),
                          ("torso", "LeftVRightLForward", 2.2, 3.0, 4)],
        "torso-after": [("torso", "NeutralPosition", 0.2, 1.2, 0)],
    }
    return [
        (name, INTO_FRAME, together(
            signal(tag, f"{tag[0]}_{i}", shape, (("start", start), ("end", end)), turn)
            for i, (tag, shape, start, end, turn) in enumerate(signals)))
        for name, signals in requests.items()
    ]


def two_gestures():
    """The gestures of 04 and 05 in one request, the second starting 0.6 s after the end of the first."""
    first, second = (re.search(r"<gesture .*?</gesture>", recorded(name), re.S).group() for name in ("04-2", "05-2"))
    second = replaced(second, ('ready="0.050"', 'ready="4.150"'), ('relax="2.776"', 'relax="6.876"'))
    return [("two-gestures", INTO_FRAME, together([first, second]))]


def chained():
    """Requests of three gestures less than 0.5 s apart, as `GestureKeyframeGenerator` joins them: the lists below have
    different lengths, so that the shapes meet many gaps. Shapes for the left hand, the right one and both, of one to
    eleven poses, some without a shape, a wrist or, at first, a hand; a gap is the time from the relax of one gesture to
    the ready of the next, below 0 when it falls into its hold or its stroke."""
    shapes = ["beat=Beat_Pos_B_Social", "iconic=HandWave_Ges_R", "beat=BeatLowLf1", "iconic=TouchHands",
              "deictic=Self_Pos_R", "imageschema=INTERVAL_Ges_B", "deictic=PointLeft1", "iconic=ScratchChest01",
              "performative=good", "deictic=Besides_Ges_L", "beat=Beat_Ges_B_Social", "deictic=Move_Ges_R",
              "performative=SafeLf01"]
    gaps = [1.7, 0.6, 0.05, 0.9, -0.4, 0.3, 1.2, -1.1]
    lengths = [1.2, 0.3, 2.5, 0.0, 1.8]
    requests = []
    for i in range(65):
        signals, relax = [], 0.0
        for j in range(3):
            turn = 3 * i + j
            ready = max(0.9, relax + gaps[turn % len(gaps)]) if j else 0.9
            relax = ready + lengths[turn % len(lengths)]
            shape = shapes[(turn + i // len(shapes)) % len(shapes)]
            signals.append(signal("gesture", f"g{j}_0", shape, (("ready", ready), ("relax", relax)), turn))
        requests.append((f"chain-{i + 1:02}", INTO_FRAME, together(signals)))
    return requests


def modes():
    """The sessions of a request that does not blend with the one before it. "rest" is what a cancel plays, in place of a
    BML. One JVM per session: OVERLAP changes the hold of later HALTs (a known Java bug)."""
    def first(name):
        return name, INTO_FRAME, recorded(name)

    def then(name, when, mode):
        return name, when, recorded(name), mode

    def brief(mode):
        return "brief", "+1", together(
            [signal("gesture", "g_0", "iconic=TouchHands", (("ready", 0.05), ("relax", 0.35)), 0)]), mode

    return {
        "rest": ([("rest", INTO_FRAME, "rest"), first("04-2"), ("rest", "+1", "rest", "replace")], 1),
        "append": ([first("04-2"), then("05-2", "+1", "append"), then("03-2", "+0.2", "append")], 1),
        "replace": ([first("04-2"), then("05-2", "+1", "replace"), first("07-2"), then("04-2", "+1.2", "replace"),
                     first("05-2"), brief("replace")], 1),
        "halt": ([first("04-2"), then("05-2", "+1", "halt"), first("05-2"), brief("halt"),
                  first("07-2"), then("04-2", "+1.2", "halt")], 1),
        "overlap": ([first("04-2"), then("05-2", "+1", "overlap"), first("05-2"), brief("overlap")], 1),
    }


def sessions():
    """{session: (requests, every)}; a request is (name, when it starts, BML), and its mode if it is not `blend`; only
    each `every`th frame is kept."""
    pointing = recorded("03-2")
    head = replaced(pointing, ("<reference>Nod_Big<", "<reference>no_such_head<"),
                    ('lexeme="NOD"', 'lexeme="no_such_head"'))
    torso = replaced(pointing, ("<greta:reference>You<", "<greta:reference>anger<"),
                     ('lexeme="You" start', 'lexeme="anger" start'))
    return {
        "pass1": (passes(1, INTO_FRAME), 1),
        "pass2": (passes(2, INTO_FRAME), 1),
        "pass3": (passes(3, INTO_FRAME), 1),
        "half": (passes(2, HALF_FRAME), 1),
        "sweep": (sweep(), 5),
        "squeezed": (squeezed(), 1),
        "gazes": (gazes(), 1),
        "spines": (spines(), 5),
        "unknown-head": ([("unknown-head", INTO_FRAME, head)], 1),
        "unknown-torso": ([("unknown-torso", INTO_FRAME, torso), ("04-2", INTO_FRAME, recorded("04-2"))], 1),
        "two-gestures": (two_gestures(), 1),
        "chained": (chained(), 5),
        "overlap-gestures": ([("04-2", INTO_FRAME, recorded("04-2")), ("05-2", "+1", recorded("05-2"))], 1),
        "overlap-gaze": ([("07-2", INTO_FRAME, recorded("07-2")), ("07-2", "+3.4", recorded("07-2")),
                          ("15-2", INTO_FRAME, recorded("15-2"))], 1),
        **modes(),
    }


def record(chosen):
    java_home = os.environ.get("JAVA_HOME")
    if not java_home:
        sys.exit("set JAVA_HOME to a JDK 8")
    everything = sessions()
    unknown = [name for name in chosen if name not in everything]
    if unknown:
        sys.exit(f"no such session: {', '.join(unknown)}")
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        subprocess.run([f"{java_home}/bin/javac", "-encoding", "UTF-8", "-cp", CLASSPATH, "-d", str(tmp),
                        str(HERE / "BodyProbe.java")], cwd=BIN, check=True)

        def probe(*args):
            run = subprocess.run([f"{java_home}/bin/java", "-cp", f"{tmp}{os.pathsep}{CLASSPATH}", "BodyProbe", *args],
                                 cwd=BIN, capture_output=True, text=True, timeout=600)
            if run.returncode:
                sys.exit(f"BodyProbe {args[0]}: {run.stderr[-2000:]}")
            return run.stdout

        if not chosen:
            for table in ("math", "ik", "data"):
                probe(table, str(HERE / f"{table}.tsv"))
                print(table)
        for name, (requests, every) in everything.items():
            if chosen and name not in chosen:
                continue
            listing = []
            for i, (request, when, bml, *mode) in enumerate(requests):
                (tmp / f"{i}.bml").write_text(bml, encoding="utf-8")
                listing.append(f"{request}\t{when}\t{'rest' if bml == 'rest' else tmp / f'{i}.bml'}\t"
                               f"{mode[0] if mode else 'blend'}\n")
            (tmp / "list").write_text("".join(listing), encoding="utf-8")
            said = probe("session", str(tmp / "list"), str(HERE / name), str(every))
            if name == "sweep" and "There is no entry" in said:
                sys.exit("the sweep has a shape that no library has")
            made = {request: bml for request, _, bml, *_ in requests
                    if bml != "rest" and not (HERE.parent / "java" / f"{request}.json").exists()}
            if made:
                text = "".join(f"request {request}\n{bml.strip()}\n" for request, bml in made.items())
                (HERE / f"{name}.bml").write_text(text, encoding="utf-8", newline="\n")
            print(name, len(requests), "requests")


def read_frames(path):
    """{request: {frame number: {channel: value}}} of a .bap file whose request names differ."""
    requests, channels = {}, []
    for line in path.read_text(encoding="utf-8").splitlines():
        kind, *rest = line.split()
        if kind == "request":
            frames = requests.setdefault(rest[0], {})
        elif kind == "channels":
            channels = [int(c) for c in rest]
        elif kind not in ("frames", "throws"):
            frames[int(kind)] = dict(zip(channels, map(int, rest), strict=True))
    return requests


def check_golden():
    """Pass 2 made the planner's choices of the goldens for these FML: every value and every mask must be equal. When a
    request lasts a whole number of frames, the rounding of the clock decides whether Java repeats the last one: the
    golden may have that copy more, or less."""
    import numpy as np

    problems = 0
    requests = read_frames(HERE / "pass2.bap")
    for golden in sorted((REPO / "tests/golden").iterdir()):
        if golden.name[:2] not in ("02", "03", "04", "05", "07", "09", "11", "13"):
            continue
        with np.load(golden / "baps.npz") as z:  # a column per channel, 0 (null_bap) included
            numbers, mask, values = z["frame"], z["mask"], z["values"]
        expected = [{int(c): int(values[i, c]) for c in np.flatnonzero(mask[i])} for i in range(len(mask))]
        frames = list(requests[f"{golden.name[:2]}-2"].values())
        shared = min(len(expected), len(frames))
        wrong = sum(a != b for a, b in zip(expected, frames))
        rest = expected[shared:] + frames[shared:]
        holes = (np.diff(numbers) != 1).any() or (np.diff(list(requests[f"{golden.name[:2]}-2"])) != 1).any()
        right = not wrong and not holes and (not rest or rest == [expected[shared - 1]])
        problems += not right
        print(f"{golden.name:24} {len(expected):4} frames, probe {len(frames):4}, {wrong} different",
              "and one copy of the last" * bool(rest), "" if right else "DIFFERENT")
    return problems


if __name__ == "__main__":
    if sys.argv[1:] == ["--check-golden"]:
        sys.exit(check_golden() and 1)
    record(sys.argv[1:])
