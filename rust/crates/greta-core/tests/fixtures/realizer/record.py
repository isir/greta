"""Records what Greta's own Behavior Realizer computes for the BML of each Java trace fixture (../java/).

Compiles RealizerProbe.java against the compiled jars (`ant -f build-all.xml`; JDK 8 in JAVA_HOME), runs it from
bin/ on every fixture's BML in file order (one JVM, one Character Manager, as one Greta run), and writes
<NN>-<pass>.json next to this script:

- `last`: lastKeyFrameTime − absoluteStartTime, seconds (what the `end` feedback waits for);
- `signals`: [class, id, {marker: value}] after the realizer's temporizer;
- `keyframes`: [class, modality, id, phase, offset from absoluteStartTime, duration (audio, phonemes) or null].

The probe has no TTS: a speech gets no audio keyframe; its audio end is the fixture's audio duration. Never edit the
output by hand; record again and say why in the commit message. Stdlib only.

    JAVA_HOME=<JDK 8> python3 rust/crates/greta-core/tests/fixtures/realizer/record.py
"""

import json
import math
import os
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[5]
BIN = REPO / "bin"
CLASSPATH = "Common/Lib/Internal/*:Common/Lib/External/*"


def number(text):
    value = float(text)
    return None if math.isnan(value) else value


def parse(tsv):
    record = {"last": None, "signals": [], "keyframes": []}
    for line in tsv.splitlines():
        fields = line.split("\t")
        if fields[0] == "last":
            record["last"] = float(fields[1])
        elif fields[0] == "signal":
            markers = {}
            if len(fields) > 3 and fields[3]:
                for pair in fields[3].split(","):
                    name, value = pair.split("=")
                    markers[name] = float(value)
            record["signals"].append([fields[1], fields[2], markers])
        elif fields[0] == "keyframe":
            record["keyframes"].append([fields[1], fields[2], fields[3], fields[4], float(fields[5]), number(fields[6])])
    return record


def main():
    java_home = os.environ.get("JAVA_HOME")
    if not java_home:
        sys.exit("set JAVA_HOME to a JDK 8")
    traces = sorted((HERE.parent / "java").glob("*.json"))
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        subprocess.run([f"{java_home}/bin/javac", "-cp", CLASSPATH, "-d", str(tmp), str(HERE / "RealizerProbe.java")],
                       cwd=BIN, check=True)
        args = []
        for trace in traces:
            data = json.loads(trace.read_text(encoding="utf-8"))
            bml = "".join(data["bml"]) or "<bml/>"
            (tmp / f"{trace.stem}.bml").write_text(bml, encoding="utf-8")
            args += [str(tmp / f"{trace.stem}.bml"), str(tmp / f"{trace.stem}.tsv")]
        subprocess.run([f"{java_home}/bin/java", "-cp", f"{tmp}:{CLASSPATH}", "RealizerProbe", *args],
                       cwd=BIN, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        for trace in traces:
            data = json.loads(trace.read_text(encoding="utf-8"))
            record = {"fml": data["fml"], "pass": data["pass"]}
            record.update(parse((tmp / f"{trace.stem}.tsv").read_text(encoding="utf-8")))
            (HERE / f"{trace.stem}.json").write_text(json.dumps(record, indent=1) + "\n", encoding="utf-8")
            print(trace.stem, "last", record["last"], len(record["keyframes"]), "keyframes")


if __name__ == "__main__":
    main()
