"""Records what Greta's own classes make of FAP and BAP: the bones of the characters.

Compiles BoneProbe.java with AutodeskAgent, BapMapper, FapMapper and MPEG4Agent, unchanged, against the stand-ins for
Ogre's native classes and the compiled jars (`ant -f build-all.xml`; JDK 8 in JAVA_HOME), and runs it from bin/, one JVM
per character. Below is what the frames are and how the files read. Never edit the output by hand: record again
and say why in the commit message.

    JAVA_HOME=<JDK 8> uv run python rust/crates/greta-avatar/tests/fixtures/bones/record.py

Frames
------

Each on an agent of its own, so nothing is left from the one before, unless told otherwise. Camille and Lena have all of
them (633), the other seven characters only the first three of `random`.

- `<fml>-<number>`: five of each of the 16 FML of `tests/golden/`, at a tenth, three tenths, … of its length: the
  current frame at that number, so every channel keeps its last value
- `alone-f<n>+`, `alone-f<n>-`, `alone-b<n>+`, …: each FAP (1 to 69) and each BAP (1 to 186) by itself, one way and the
  other; also those that move nothing
- `random-<i>`: 20 frames with every channel at random, far beyond what a body can do
- `kept-<i>`: every fourth frame of 05, with only what that frame sets, one after the other on **one** agent: what one
  sets stays for the next

<character>.bones
-----------------

Text, LF. `start` begins the bones that Java has turned before the first frame, compared with Ogre's file. Then for each
frame `frame <name>` with its channels, `f<FAP>=<value>` and `b<BAP>=<value>`; `agent <x> <y> <z>`, the place of the
whole figure in metres; and the bones that are no longer as at the start.

A line of a bone is its name and what has changed by more than a millionth, relative to its parent: `r <x> <y> <z> <w>`
(rotation), `p <x> <y> <z>` (place), `s <x> <y> <z>` (size). What has not changed is not listed, so there is no copy of
a skeleton here. Numbers as Java's `Float.toString` writes them.

Frames `alone-f62+` and `alone-f62-` show a bug of Java: only the right nostril is set, and the nose does not move. The
port repairs it.

files.tsv
---------

What `ogre.py`, a second reader of Ogre's files, reads from each character: a line `<character> bones <count>` with the
sums over parents (−1 for none), rotations, places and sizes; then a line for each part of the mesh: material, vertices,
triangles, and the sums over the triangles' vertices, places, normals, picture coordinates, and for each vertex Σ (bone
+ 1) × weight. In every sum the value number `k` counts `k mod 97 + 1` times, so a change of the order shows.
"""

import os
import random
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
from ogre import read_mesh, read_skeleton

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[5]
BIN = REPO / "bin"
MEDIA = BIN / "Player/Data/media"
GOLDEN = REPO / "tests/golden"
AGENT = REPO / "auxiliary/OgrePlayer/src/greta/auxiliary/player/ogre/agent"
SOURCES = [
    AGENT / "MPEG4Agent.java",
    *(AGENT / f"autodesk/{n}.java" for n in ("AutodeskAgent", "BapMapper", "FapMapper")),
]
CLASSPATH = os.pathsep.join(["Common/Lib/Internal/*", "Common/Lib/External/*"])

FIRST = ("camille", "lena")
OTHERS = ("alice", "eddy", "emma", "jack", "john", "laura", "tom")
FAPS, BAPS = range(1, 70), range(1, 187)  # all that have a name; 0 is `null_fap`, `null_bap`
EYEBALLS = range(23, 27)  # FAPs that are angles, 1/100000 rad
PLACES = range(181, 184)  # BAPs that are lengths, mm


def words(values):
    return "".join(f" {kind}{channel}={value}" for (kind, channel), value in sorted(values.items()))


def golden(name):
    """{frame number: {channel: value}} of a recorded FML, with what each frame sets."""
    frames = {}
    for file, kind in (("faps", "f"), ("baps", "b")):
        with np.load(GOLDEN / name / f"{file}.npz") as z:
            for number, mask, row in zip(z["frame"], z["mask"], z["values"]):
                frame = frames.setdefault(int(number), {})
                frame.update({(kind, int(c)): int(row[c]) for c in np.flatnonzero(mask) if c > 0})
    return dict(sorted(frames.items()))


def current(frames, number):
    """The current frame at that number: every channel keeps its last value."""
    values = {}
    for at, frame in frames.items():
        if at <= number:
            values.update(frame)
    return values


def random_frames(count):
    draw = random.Random(5)

    def big(kind, channel):
        if kind == "f":
            return 30_000 if channel in EYEBALLS else 900
        return 300 if channel in PLACES else 150_000

    channels = [("f", c) for c in FAPS] + [("b", c) for c in BAPS]
    return [
        (f"random-{i}", {(kind, c): draw.randint(-big(kind, c), big(kind, c)) for kind, c in channels})
        for i in range(count)
    ]


def alone():
    """Each channel by itself, one way and the other."""
    for kind, channels in (("f", FAPS), ("b", BAPS)):
        for c in channels:
            if kind == "f":
                values = (20_000, -13_000) if c in EYEBALLS else (700, -450)
            else:
                values = (250, -170) if c in PLACES else (60_000, -35_000)
            for value in values:
                yield f"alone-{kind}{c}{'+' if value > 0 else '-'}", {(kind, c): value}


def all_frames():
    for folder in sorted(GOLDEN.iterdir()):
        frames = golden(folder.name)
        numbers = list(frames)
        for i in range(5):  # at a tenth, three tenths, ... of its length
            number = numbers[len(numbers) * (2 * i + 1) // 10]
            yield f"{folder.name}-{number}", current(frames, number)
    yield from alone()
    yield from random_frames(20)
    frames = golden("05-geste-iconique")
    for i, frame in enumerate(list(frames.values())[::4]):
        yield f"kept-{i}", frame


def weighted(values):
    """A sum in which the order counts."""
    values = np.asarray(values, float).reshape(-1)
    return repr(float(np.dot(np.arange(len(values)) % 97 + 1, values)))


def files(name):
    """What ogre.py reads: a line for the skeleton and one for each part of the mesh."""
    bones = read_skeleton(MEDIA / name / "body.skeleton")
    parents = [-1 if bone.parent is None else bone.parent for bone in bones]
    yield [name, "bones", len(bones), weighted(parents)] + [
        weighted([getattr(b, what) for b in bones]) for what in ("turn", "place", "size")
    ]
    for part in read_mesh(MEDIA / name / "body.mesh"):
        of_vertex = np.zeros(len(part.places))
        for vertex, bone, weight in part.weights:
            of_vertex[vertex] += (bone + 1) * weight
        yield [name, part.material, len(part.places), len(part.triangles)] + [
            weighted(v) for v in (part.triangles, part.places, part.normals, part.picture, of_vertex)
        ]


def record():
    java_home = os.environ.get("JAVA_HOME")
    if not java_home:
        sys.exit("set JAVA_HOME to a JDK 8")
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        sources = [HERE / "BoneProbe.java", *SOURCES, *sorted((HERE / "standins").rglob("*.java"))]
        built = subprocess.run(
            [
                f"{java_home}/bin/javac",
                "-nowarn",
                "-encoding",
                "UTF-8",
                "-cp",
                CLASSPATH,
                "-d",
                str(tmp),
                *map(str, sources),
            ],
            cwd=BIN,
            check=False,
            capture_output=True,
            text=True,
        )
        if built.returncode:
            sys.exit(built.stderr)

        def character(name):
            frames = list(all_frames()) if name in FIRST else random_frames(3)
            (tmp / f"{name}.in").write_text("".join(f"frame {n}{words(v)}\n" for n, v in frames), encoding="utf-8")
            bones = read_skeleton(MEDIA / name / "body.skeleton")
            rows = (
                [b.name, "-" if b.parent is None else bones[b.parent].name, *map(repr, (*b.turn, *b.place, *b.size))]
                for b in bones
            )
            (tmp / f"{name}.skeleton").write_text("".join("\t".join(row) + "\n" for row in rows), encoding="utf-8")
            run = subprocess.run(
                [
                    f"{java_home}/bin/java",
                    "-Djava.awt.headless=true",
                    "-cp",
                    f"{tmp}{os.pathsep}{CLASSPATH}",
                    "BoneProbe",
                    str(tmp / f"{name}.skeleton"),
                    str(tmp / f"{name}.in"),
                    str(HERE / f"{name}.bones"),
                ],
                cwd=BIN,
                check=False,
                capture_output=True,
                text=True,
                timeout=300,
            )
            if run.returncode:
                sys.exit(f"BoneProbe {name}: {run.stderr[-2000:]}")
            return f"{name}: {len(frames)} frames"

        with ThreadPoolExecutor(4) as pool:
            for done in pool.map(character, (*FIRST, *OTHERS)):
                print(done)
    rows = [row for name in sorted((*FIRST, *OTHERS)) for row in files(name)]
    text = "".join("\t".join(map(str, row)) + "\n" for row in rows)
    (HERE / "files.tsv").write_text(text, encoding="utf-8", newline="\n")
    print(f"files.tsv: {len(rows)} lines")


if __name__ == "__main__":
    record()
