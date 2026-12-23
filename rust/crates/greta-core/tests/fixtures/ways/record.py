"""Records what Greta's own classes do for the ways in of the MODIFF_VQ configuration.

Compiles WaysProbe.java, ../body/BodyProbe.java and ../face/FaceProbe.java against the compiled jars
(`ant -f build-all.xml`; JDK 8 in JAVA_HOME) and runs them from bin/, one JVM per part. Below is what the parts are and how the files read. Never
edit the output by hand: record again and say why in the commit message. Stdlib only. `modiff`, `chain` and `saccades`
open the module's window, so they need a display.

    JAVA_HOME=<JDK 8> uv run python rust/crates/greta-core/tests/fixtures/ways/record.py [part…]

The voice
---------

There is no TTS: everything between two markers takes a second, and the sound is silence. The phonemes are the three
pauses of 0.1 s that `AzureTTS` gives a speech without any (`AzureTTS.java:410-418`), the empty one of `silence.xml`
included. They matter: a request with a single keyframe would not reach the body at all
(`AnimationKeyframePerformer.java:152-155`), and she would go on waving while she is silent.

Sessions
--------

`<session>.kf` and `<session>.bap`, formats as in `../body/record.py`.

- `nods` (requests: 5; frames: 26, 39, 51; 16 + 25): the three nods of the turn manager
  (`bin/Examples/DemoEN/backchannel`), one after the other; then the long one, and the short one 0.6 s later, over it
- `turnshift` (requests: 3; frames: 26 + 12 + 64): `wave.xml`, a sentence of 2 s with a gesture; 1 s later
  `silence.xml`, `replace` with HALT, as `triggerHaltInterruption` does; 0.5 s after that `wave.xml` again, `append`

- `wave.xml` has no boundary, since the planner draws a movement of the head for each. It may leave the gesture out by
  chance as well; `record.py` then says so.
- `silence.xml` is the document of `TurnManagementModel.java:490-500`.

documents.tsv
-------------

Of the 15 documents that the turn manager plays, what the planner hands on to the realizer: `<file>`, then `head <id>
<lexeme> <start> <end>` for a head of the BML (those that the planner draws itself are left out), or `speech <id>`. Each
speech is there twice, a known Java bug, which the port does not have.

The face of a model
-------------------

The module of MODIFF_VQ (`MODIFF_VQFrame`, every box ticked, no port opened), its Simple AU Performer and the
`FaceBlender`, with the clock, the environment and the stream of `../face/FaceProbe.java`. The lines are made up by
`record.py`, in the form of `RealTimePipeVQ.py`: a time and 17 units.

- `modiff.lines`, `modiff.fap`: 60 lines, one per frame, and the frame that the module makes of each. In twelve of the
  first forty lines a field is one that the model never writes: with an exponent, a sign or a space, empty, `nan`, `5.`,
  a number beyond the range.
- `blend.tsv`: 200 pairs of random faces, with values on both sides, on one, on none: `<face 1>`, `<face 2>`, `<what
  FaceBlender.blend makes of them>`, each `<fap>=<value> …`.
- `chain.lines`: `<frame> <line>`, 30 lines at irregular distances, up to 8 frames, some two in one frame. `chain.keys`,
  `chain.bml` and `chain.fap`, formats as in `../face/record.py`, `-` for the ids of the model: these lines over a smile
  (`joy`) and, a second later, `07-2`; the model begins 0.8 s before the smile and is silent before the sentence is
  over. Java's two blenders, each with a thread and a clock of its own, tick here one after the other, so that both see
  the same frame.

OpenFace
--------

- `openface.messages`: a header and 25 frames, twice, the second header with its columns in another order; made up by
  `record.py` in the form that Greta reads, since no OpenFace was at hand. One frame is not successful,
  some numbers have many digits or an exponent.
- `openface.lines`: the line that `OpenFaceFrame` sends to a model for each of the 50 frames.

Microsaccades
-------------

`saccades.keys` and `saccades.fap`, formats as in `../face/record.py`: 32 movements, `<direction>-<degrees>`, every
direction by 1 to 4 degrees. The signals are what `MicrosaccadeFrame` sent by itself, with draws that `WaysProbe` gave
it. Two things are not as in Greta: each movement is realized with `blend` instead of `append`, 300 to 499 ms after the
one before, since that is what the port does; and the frames are those of the face performer, 4 frames ahead of the
clock as in `stream`, without the lip blender behind it: none where nothing moves.
"""

from __future__ import annotations

import importlib.util
import os
import random
import subprocess
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path
from types import ModuleType

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[5]
BIN = REPO / "bin"
CLASSPATH = os.pathsep.join(["Common/Lib/Internal/*", "Common/Lib/External/*"])
NODS = "Examples/DemoEN/backchannel"
WORDS = "Examples/DemoFR/backchannel/verbal_backchannel"
INTO_FRAME = "@13"  # as ../body/record.py


def sessions() -> dict[str, list[tuple[str, str, str, str]]]:
    """{session: [(name, when, FML file, mode)]}, as the lines of BodyProbe's LIST."""

    def nod(name: str, when: str) -> tuple[str, str, str, str]:
        return name, when, f"{NODS}/{name}.xml", "blend"

    return {
        "nods": [
            nod("woz_nod_short", INTO_FRAME),
            nod("woz_nod_long", INTO_FRAME),
            nod("woz_nod_long_twice", INTO_FRAME),
            nod("woz_nod_long", INTO_FRAME),
            nod("woz_nod_short", "+0.6"),
        ],
        "turnshift": [
            ("wave", INTO_FRAME, str(HERE / "wave.xml"), "blend"),
            ("silence", "+1", str(HERE / "silence.xml"), "halt"),
            ("wave", "+0.5", str(HERE / "wave.xml"), "append"),
        ],
    }


def documents() -> list[str]:
    """What the turn manager plays, relative to bin/."""
    nods = [f"{NODS}/woz_nod_{which}.xml" for which in ("short", "long", "long_twice")]
    words = sorted((BIN / WORDS).glob("*/*.xml"))
    return nods + [path.relative_to(BIN).as_posix() for path in words]


UNITS = 17
# How many frames after the one before a line of `chain` comes: a model is not on time.
LATER = [1, 1, 0, 2, 5, 1, 3, 8, 1, 4]


def model(count: int, seed: int) -> list[str]:
    """Lines as RealTimePipeVQ.py writes them: a time, 40 ms apart, and 17 units that move at random, 0 to 5."""
    draw = random.Random(seed)
    units = [draw.uniform(0, 1) for _ in range(UNITS)]
    lines = []
    for i in range(count):
        units = [min(max(u + draw.uniform(-0.6, 0.65), 0), 5) for u in units]
        lines.append(",".join(f"{value:.4f}" for value in [i * 0.04, *units]))
    return lines


def odd(lines: list[str]) -> list[str]:
    """Some fields as the model never writes them: a field that Java does not read leaves its unit out."""
    fields = [line.split(",") for line in lines]
    for line, field, text in [
        (10, 9, "8e-1"),
        (15, 3, ""),
        (20, 1, "-0.8"),
        (21, 1, "+0.8"),
        (22, 1, " 0.8"),
        (23, 1, "  0.8"),
        (25, 5, "nan"),
        (26, 5, ".5"),
        (27, 5, "5."),
        (30, 12, "3"),
        (35, 17, "99999999999"),
    ]:
        fields[line][field] = text
    return [",".join(line) for line in fields]


GAZE = [f"gaze_{eye}_{axis}" for eye in (0, 1) for axis in "xyz"]
POSE = [f"pose_{kind}{axis}" for kind in "TR" for axis in "xyz"]
RATED = [1, 2, 4, 5, 6, 7, 9, 10, 12, 14, 15, 17, 20, 23, 25, 26, 45]


def openface() -> list[str]:
    """Messages in the form that Greta reads: a header, frames 40 ms apart, and halfway a header in another order. One
    frame is not successful; some numbers have many digits, or are written in another way."""
    draw = random.Random(3)
    names = ["frame", "face_id", "timestamp", "confidence", "success", *GAZE]
    names += ["gaze_angle_x", "gaze_angle_y", *POSE]
    names += [f"AU{unit:02d}_r" for unit in RATED]
    names += [f"AU{unit:02d}_c" for unit in [*RATED, 28]]
    messages = []
    for i in range(50):
        if i % 25 == 0:
            if i:
                draw.shuffle(names)
            messages.append("HEADER:" + ", ".join(names))
        values = {name: f"{draw.uniform(-1, 1):.3f}" for name in names}
        values.update({name: f"{draw.uniform(-90, 700):.1f}" for name in POSE[:3]})
        values.update(
            {f"AU{unit:02d}_r": f"{draw.uniform(0, 5):.2f}" for unit in RATED}
        )
        values.update({name: "1" for name in names if name.endswith("_c")})
        values |= {"frame": str(i + 1), "face_id": "0", "timestamp": f"{i * 0.04:.3f}"}
        values |= {"confidence": "0.98", "success": "0" if i == 7 else "1"}
        if i == 10:
            values |= {"gaze_angle_x": "0.0002", "pose_Tz": "12345678.9"}
        if i == 11:
            values |= {"gaze_angle_y": "-4e-05", "pose_Tx": "1E7", "AU01_r": "0"}
        separator = "," if i in (12, 40) else ", "
        messages.append("DATA:" + separator.join(values[name] for name in names))
    return messages


def written(name: str, lines: list[str]) -> str:
    path = HERE / name
    text = "".join(f"{line}\n" for line in lines)
    path.write_text(text, encoding="utf-8", newline="\n")
    return str(path)


def face_record() -> ModuleType:
    """../face/record.py, which knows how to make a request for FaceProbe."""
    path = HERE.parent / "face" / "record.py"
    spec = importlib.util.spec_from_file_location("face_record", path)
    if spec is None or spec.loader is None:
        sys.exit(f"cannot read {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def chain(folder: Path) -> tuple[list[str], list[str]]:
    """The model's lines, each with its frame, and FaceProbe's list: a smile, and a sentence a second later. The model
    begins before the smile, at 102 s, and is silent before the sentence is over."""
    frame, lines = 2530, []
    for i, line in enumerate(model(30, 2)):
        lines.append(f"{frame}\t{line}")
        frame += LATER[i % len(LATER)]
    faces = face_record()
    requests = [
        faces.made("joy", faces.face("faceexp=joy", 0.2, 2.2)),
        faces.recorded("07-2", "+1", faces.audio()),
    ]
    listing = []
    for name, when, bml, more in requests:
        (folder / f"{name}.bml").write_text(bml, encoding="utf-8")
        additions = "".join(f"{line}\n" for line in more)
        (folder / f"{name}.more").write_text(additions, encoding="utf-8")
        files = f"{folder / name}.bml\t{folder / name}.more"
        listing.append(f"{name}\t{when}\t{files}\tblend")
    name, _, bml, _ = requests[0]  # the other one is in ../java
    written("chain.bml", [f"request {name}", bml.strip()])
    return lines, listing


def blocks_with_hands(keyframes: Path) -> int:
    """How many requests of a session move a hand."""
    requests = keyframes.read_text(encoding="utf-8").split("request ")
    return sum("\nhand\t" in request for request in requests)


def record(chosen: list[str]) -> None:
    java_home = os.environ.get("JAVA_HOME")
    if not java_home:
        sys.exit("set JAVA_HOME to a JDK 8")
    with tempfile.TemporaryDirectory() as folder:
        tmp = Path(folder)
        sources = [
            str(HERE / "WaysProbe.java"),
            str(HERE.parent / "body" / "BodyProbe.java"),
            str(HERE.parent / "face" / "FaceProbe.java"),
        ]
        compiler = [
            f"{java_home}/bin/javac",
            "-encoding",
            "UTF-8",
            "-cp",
            CLASSPATH,
            "-d",
            str(tmp),
        ]
        subprocess.run([*compiler, *sources], cwd=BIN, check=True)

        def probe(*args: str) -> None:
            java = [
                f"{java_home}/bin/java",
                "-cp",
                f"{tmp}{os.pathsep}{CLASSPATH}",
                "WaysProbe",
            ]
            run = subprocess.run(
                [*java, *args],
                check=False,
                cwd=BIN,
                capture_output=True,
                text=True,
                timeout=600,
            )
            if run.returncode:
                sys.exit(f"WaysProbe {args[0]}: {run.stderr[-2000:]}")

        def listed(lines: list[str]) -> str:
            (tmp / "list").write_text(
                "".join(f"{line}\n" for line in lines), encoding="utf-8"
            )
            return str(tmp / "list")

        parts: dict[str, Callable[[], None]] = {
            name: lambda name=name, requests=requests: probe(
                "session",
                listed(["\t".join(request) for request in requests]),
                str(HERE / name),
                "1",
            )
            for name, requests in sessions().items()
        }
        parts["documents"] = lambda: probe(
            "documents", listed(documents()), str(HERE / "documents.tsv")
        )
        parts["modiff"] = lambda: probe(
            "modiff",
            written("modiff.lines", odd(model(60, 1))),
            str(HERE / "modiff.fap"),
        )
        parts["blend"] = lambda: probe("blend", str(HERE / "blend.tsv"))

        parts["openface"] = lambda: probe(
            "openface",
            written("openface.messages", openface()),
            str(HERE / "openface.lines"),
        )

        def run_chain() -> None:
            lines, requests = chain(tmp)
            probe(
                "chain",
                written("chain.lines", lines),
                listed(requests),
                str(HERE / "chain"),
            )

        parts["chain"] = run_chain
        parts["saccades"] = lambda: probe("saccades", str(HERE / "saccades"))
        unknown = set(chosen) - set(parts)
        if unknown:
            sys.exit(f"no such part: {', '.join(sorted(unknown))}")
        for name, run in parts.items():
            if not chosen or name in chosen:
                run()
                print(name)
        if not chosen or "turnshift" in chosen:
            waves = blocks_with_hands(HERE / "turnshift.kf")
            if waves != 2:
                sys.exit(
                    f"{waves} of 2 waves: the planner left a gesture out, by chance; record again"
                )


if __name__ == "__main__":
    record(sys.argv[1:])
