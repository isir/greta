"""Do both cores answer the documents of bin/Examples alike?

    uv run python rust/crates/greta-core/scripts/check_examples.py <capture>...

Each <capture> is a folder of capture_stage3.py, played with the voice of examples/made_up_voice.rs; a document that is
in several of them counts as in the last one. For each request:
1. the same feedback types from both cores;
2. the same audio bytes;
3. end - start at most 40 ms apart. Each core draws its own signals, so that more is no fault by itself:
   tests/live_draws.rs and tests/live_faces.rs then tell whether some draw of the port gives Java's frames, down to the
   last one.
Prints one line per difference; exit code 0 when there is none.
"""
from __future__ import annotations

import csv
import sys
from pathlib import Path

FRAME_MS = 40


def read(path: Path) -> dict[str, dict]:
    with path.open(encoding="utf-8", newline="") as f:
        return {row["fml"]: row for row in csv.DictReader(f, delimiter="\t")}


def length(row: dict) -> int | None:
    return int(row["end_ms"]) - int(row["start_ms"]) if row["start_ms"] and row["end_ms"] else None


def differences(java: dict, rust: dict) -> list[str]:
    found = []
    if java["feedback"] != rust["feedback"]:
        found.append(f"feedback {java['feedback'] or 'none'}, core {rust['feedback'] or 'none'}")
    if java["audio_sha256"] != rust["audio_sha256"]:
        found.append(f"audio of {java['audio_bytes']} bytes, core {rust['audio_bytes']}")
    ms = length(java), length(rust)
    if None not in ms and abs(ms[0] - ms[1]) > FRAME_MS:
        found.append(f"end - start {ms[0]} ms, core {ms[1]}")
    return found


def main() -> int:
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    folders = [Path(folder) for folder in sys.argv[1:]]
    java, rust = ({fml: row for folder in folders for fml, row in read(folder / f"{side}-timing.tsv").items()}
                  for side in ("java", "rust"))
    found = {fml: differences(row, rust[fml]) for fml, row in java.items()}
    for fml, what in found.items():
        for difference in what:
            print(f"{fml}: Java {difference}")
    alike = [java[fml] for fml, what in found.items() if not what]
    print(f"{len(java)} documents, {len(alike)} without a difference, "
          f"{sum(row['audio_sha256'] != '' for row in alike)} of these with audio")
    return 1 if len(alike) < len(java) else 0


if __name__ == "__main__":
    sys.exit(main())
