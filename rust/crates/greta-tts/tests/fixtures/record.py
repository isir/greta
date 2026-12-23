"""Record the worker traffic of a whole Greta run, for greta-tts's tests. Never edit the recorded files by hand.

    (cd rust && cargo build -q -p greta-launcher -p greta-bus)
    JAVA_HOME=<JDK 8> uv run python -I rust/crates/greta-tts/tests/fixtures/record.py

Starts Greta (minimal-headless-activemq, replayed TTS) with greta-launcher and GRETA_TTS_WORKER set to
tee_worker.sh, which runs the Python worker and copies both directions of its stdin/stdout; plays the 16 FML of
tests/fml/ with greta-capture; stops Greta. Writes, next to this script:
- `requests.bin`: every byte AzureTTS.java wrote to the worker's stdin (readiness check included);
- `responses.txt`: every line the Python worker answered;
- `meta.json`.
The only processing: the checkout's absolute path, which the worker prints in some lines, becomes `<repo>`.
Port 61613 must be free (no other Greta).
"""
from __future__ import annotations

import datetime
import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[4]
TARGET = REPO / "rust" / "target" / "debug"


def main() -> None:
    launcher, capture = TARGET / "greta-launcher", TARGET / "greta-capture"
    for exe in (launcher, capture):
        if not exe.is_file():
            sys.exit(f"missing {exe}: cargo build -p greta-launcher -p greta-bus first")
    with tempfile.TemporaryDirectory() as tmp:
        tee, captures = Path(tmp) / "tee", Path(tmp) / "captures"
        tee.mkdir()
        env = dict(os.environ, GRETA_TTS_REPLAY="tests/tts", GRETA_TTS_WORKER=str(HERE / "tee_worker.sh"),
                   GRETA_TTS_TEE=str(tee))
        greta = subprocess.Popen([str(launcher), "--wait", "--log", str(Path(tmp) / "greta.log"),
                                  "minimal-headless-activemq"], cwd=REPO, env=env, stdout=subprocess.PIPE, text=True)
        try:
            for line in greta.stdout:
                print(line, end="")
                if "ready" in line:
                    break
            if "not ready" in line or greta.poll() is not None:
                sys.exit("Greta did not get ready")
            fml = sorted(str(p) for p in (REPO / "tests" / "fml").glob("*.xml"))
            subprocess.run([str(capture), "--out", str(captures), *fml], cwd=REPO, check=True)
        finally:
            greta.terminate()
            greta.wait(timeout=30)
        time.sleep(1)  # let tee flush after the worker's stdin closed
        repo = str(REPO).encode()
        (HERE / "requests.bin").write_bytes((tee / "requests.bin").read_bytes())
        (HERE / "responses.txt").write_bytes((tee / "responses.txt").read_bytes().replace(repo, b"<repo>"))
        shutil.rmtree(captures, ignore_errors=True)
    commit = subprocess.run(["git", "rev-parse", "HEAD"], cwd=REPO, capture_output=True, text=True).stdout.strip()
    java_home = os.environ.get("JAVA_HOME")
    java = subprocess.run([str(Path(java_home) / "bin" / "java") if java_home else "java", "-version"],
                          capture_output=True, text=True).stderr.splitlines()
    meta = {
        "recorded": datetime.datetime.now().isoformat(timespec="seconds"),
        "greta_commit": commit,
        "config": "minimal-headless-activemq",
        "tts": "Python worker replaying tests/tts (GRETA_TTS_REPLAY)",
        "played": "the readiness check (01-salutation) then tests/fml/*.xml in name order, by greta-capture",
        "os": f"{platform.system()} {platform.release()} {platform.machine()}",
        "java": java[0] if java else "unknown",
        "requests.bin": f"{(HERE / 'requests.bin').stat().st_size} bytes",
        "responses.txt": f"{len((HERE / 'responses.txt').read_text(encoding='utf-8').splitlines())} lines",
    }
    (HERE / "meta.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(meta, indent=2))


if __name__ == "__main__":
    main()
