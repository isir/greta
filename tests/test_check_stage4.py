"""rust/crates/greta-core/scripts/check_stage4.py on small made-up captures (no Greta needed)."""
from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent / "rust" / "crates" / "greta-core" / "scripts"
sys.path.insert(0, str(SCRIPTS))
from check_stage4 import SCENARIOS, problems  # noqa: E402

T = "c7x1x3x"  # what capture_stage4.py puts before the names of a scenario's requests
HELD, ELBOW, JAW = -155962, 38, 3
CANCELLED = 0.94  # when 04 is cancelled, 23.5 frames after its start
Event = list[str]


def sent(seconds: float, event: str, request: str, more: str = "") -> Event:
    return [f"{seconds:.4f}", "", event, T + request, "", more]


def came(seconds: float, core: str, event: str, request: str, clock: float, more: str = "") -> Event:
    name = f"cancel-{T}{request[7:]}" if request.startswith("cancel-") else T + request
    return [f"{seconds:.4f}", core, event, name, f"{clock:.3f}", more]


def begun(core: str, request: str, at: float, clock: float) -> list[Event]:
    return [came(at, core, "audio", request, clock, "5d51"), came(at, core, "start", request, clock + 0.002)]


def cancelled(core: str, at: float, zero: float) -> list[Event]:
    """What follows the cancel of `a`, 5 ms after it was sent at `at`; the core's clock then showed `zero` more."""
    at += 0.005
    return [came(at, core, "stopped", "a", zero + at), came(at, core, "start", "cancel-a", zero + at),
            came(at + 0.8, core, "end", "cancel-a", zero + at + 0.8)]


def frames(first: int, count: int, channel: int, value) -> dict[str, np.ndarray]:
    """Frames that set one channel, `value(i)`, every 40 ms."""
    mask, values = np.zeros((count, 296), bool), np.zeros((count, 296), np.int32)
    mask[:, channel], values[:, channel] = True, [int(value(i)) for i in range(count)]
    return {"frame": first + np.arange(count, dtype=np.int32), "mask": mask, "values": values,
            "request": np.array([f"{T}a" if i < 24 else f"cancel-{T}a" for i in range(count)])}


class Made:
    """A capture of `cancel 04`: the elbow, held by 04, goes back in ten steps, and the mouth closes in five."""

    def __init__(self) -> None:
        self.events = [sent(0, "fml", "a", "04"), sent(CANCELLED, "cancel", "a")]
        for core, zero in (("java", 500.0), ("rust", 100.0)):
            self.events += begun(core, "a", 0, zero) + cancelled(core, CANCELLED, zero)
        self.body = frames(2500, 44, ELBOW, lambda i: HELD * max(0, 10 - max(0, i - 23)) / 10)
        self.face = frames(2500, 80, JAW, lambda i: 500 * max(0, 5 - max(0, i - 23)) / 5)

    def write(self, folder: Path) -> Path:
        folder.mkdir(parents=True)
        table = [["seconds", "core", "event", "request", "clock", "more"], *self.events]
        (folder / "events.tsv").write_text("".join("\t".join(row) + "\n" for row in table), encoding="utf-8")
        np.savez(folder / "frames.npz", **{f"rust_bap_{name}": array for name, array in self.body.items()},
                 **{f"rust_fap_{name}": array for name, array in self.face.items()})
        return folder

    def change(self, core: str, event: str, request: str, column: int, value: str) -> None:
        name = f"cancel-{T}{request[7:]}" if request.startswith("cancel-") else T + request
        row = next(row for row in self.events if row[1:4] == [core, event, name])
        row[column] = value

    def without(self, core: str, event: str) -> None:
        self.events = [row for row in self.events if row[1:3] != [core, event]]


@pytest.fixture
def made() -> Made:
    return Made()


def found(made: Made, folder: Path, scenario: str = "cancel 04") -> str:
    return "\n".join(problems(made.write(folder / scenario)))


def test_accepts_the_same_feedback(tmp_path, made):
    assert found(made, tmp_path) == ""


def test_reports_a_missing_stopped(tmp_path, made):
    made.without("rust", "stopped")
    assert "feedback start a, start cancel-a, end cancel-a; Java start a, stopped a, " in found(made, tmp_path)


def test_reports_another_order(tmp_path, made):
    at = [row[1:3] for row in made.events].index(["rust", "stopped"])
    made.events[at], made.events[at + 1] = made.events[at + 1], made.events[at]
    assert "feedback start a, start cancel-a, stopped a, end cancel-a; Java" in found(made, tmp_path)


def test_reports_a_late_stop(tmp_path, made):
    made.change("rust", "stopped", "a", 0, f"{CANCELLED + 0.041:.4f}")
    assert found(made, tmp_path) == "stopped a came 41 ms after the message"


def test_reports_an_end_that_is_not_the_rest_poses(tmp_path, made):
    made.change("rust", "end", "cancel-a", 4, "101.700")
    assert found(made, tmp_path) == "cancel-a lasts 0.755 s"


def test_reports_other_audio(tmp_path, made):
    made.change("rust", "audio", "a", 5, "0000")
    assert found(made, tmp_path) == "audio of a is not Java's"


def test_reports_missing_audio(tmp_path, made):
    made.without("rust", "audio")
    assert "audio of nothing; Java of a" in found(made, tmp_path)


def test_reports_audio_far_from_its_start(tmp_path, made):
    made.change("rust", "audio", "a", 4, "99.950")
    assert found(made, tmp_path) == "audio of a starts 52 ms before its start"


def test_reports_lips_after_a_cancel(tmp_path, made):
    # The first frame of the cancel is 2523; from 2533 on all must be still.
    made.face["values"][34, JAW] = 7
    assert found(made, tmp_path) == "after cancel-a, face frame 2534 has 7 on channel 3"


def test_reports_a_face_that_stays(tmp_path, made):
    made.face["mask"][25:] = False
    assert found(made, tmp_path) == "cancel-a leaves channel 3 of the face at 400"


def test_reports_a_face_that_ends(tmp_path, made):
    made.face = {name: array[:30] for name, array in made.face.items()}
    assert "no face frame after cancel-a" in found(made, tmp_path)


def test_lips_of_the_next_request_may_move(tmp_path, made):
    made.events += [sent(1.1, "fml", "b", "02 append")]
    for core, zero in (("java", 500.0), ("rust", 100.0)):
        made.events += begun(core, "b", 1.745, zero + 1.745)
    made.face["values"][44:, JAW] = 300
    assert found(made, tmp_path) == ""
    made.face["values"][42, JAW] = 300
    assert "face frame 2542 has 300" in found(made, tmp_path / "early")


def test_reports_an_elbow_that_jumps(tmp_path, made):
    made.body["values"][24:, ELBOW] = 0
    assert "the elbow goes from -155962 to 0 in step 1 of 10" in found(made, tmp_path)


def test_reports_a_fade_of_nine_steps(tmp_path, made):
    made.body["values"][24:34, ELBOW] = [HELD * max(0, 9 - i) / 9 for i in range(1, 11)]
    assert "the elbow goes from -155962 to -138632 in step 1 of 10" in found(made, tmp_path)


def test_reports_an_elbow_that_was_not_held(tmp_path, made):
    made.body["values"][:, ELBOW] = 0
    assert "the elbow is not held" in found(made, tmp_path)


def appended() -> Made:
    made = Made()
    made.events = [sent(0, "fml", "a", "02"), sent(0.5, "fml", "b", "04 append")]
    for core, zero in (("java", 500.0), ("rust", 100.0)):
        made.events += [*begun(core, "a", 0, zero), came(3.4, core, "start", "b", zero + 3.4),
                        came(3.4, core, "end", "a", zero + 3.4), came(6.7, core, "end", "b", zero + 6.7)]
    return made


def test_an_appended_request_starts_when_the_other_one_ends(tmp_path):
    assert found(appended(), tmp_path, "a gesture appended") == ""
    late = appended()
    late.change("rust", "start", "b", 4, "103.450")
    assert found(late, tmp_path / "late", "a gesture appended") == "b starts 50 ms after the end of a"


def lost(event: str = "") -> Made:
    """Request and cancel sent together: Java plays all, the Rust core stops all, before or after their start."""
    made = Made()
    made.events = []
    for k in range(6):
        at = 1.3 * k
        made.events += [sent(at, "fml", str(k), "02"), sent(at, "cancel", str(k))]
        made.events += begun("java", str(k), at, 500 + at) + [came(at + 3.4, "java", "end", str(k), 503.4 + at)]
        made.events += [came(at, "rust", "audio", str(k), 100 + at, "5d51")]
        if k % 2:
            made.events += [came(at, "rust", "start", str(k), 100 + at)]
        made.events += [came(at, "rust", event or ("stopped" if k % 2 else "dead"), str(k), 100 + at),
                        came(at, "rust", "start", f"cancel-{k}", 100 + at),
                        came(at + 0.8, "rust", "end", f"cancel-{k}", 100.8 + at)]
    made.face["values"][:] = 0
    made.face["frame"] = 2500 + np.arange(80, dtype=np.int32) * 3
    return made


def test_takes_only_the_listed_exceptions(tmp_path):
    together = "request and cancel sent together"
    assert found(lost(), tmp_path, together) == ""
    assert "; Java start 0, end 0" in found(lost(), tmp_path, "cancel 06")
    assert "feedback start 0, end 0" not in found(lost(), tmp_path / "b", together)
    assert "expected 0 stopped or dead, then start and end of cancel-0" in found(lost("end"), tmp_path / "c", together)


def test_a_request_that_is_dead_before_it_is_prepared_has_no_audio(tmp_path):
    together = "request and cancel sent together"
    made = lost()
    made.events = [row for row in made.events if row[1:4] != ["rust", "audio", f"{T}0"]]  # dead
    assert found(made, tmp_path, together) == ""
    made.events = [row for row in made.events if row[1:4] != ["rust", "audio", f"{T}1"]]  # stopped
    assert found(made, tmp_path / "b", together) == "audio of 2, 3, 4, 5; Java of 0, 1, 2, 3, 4, 5"


def test_reports_an_end_told_twice(tmp_path):
    made = lost()
    at = next(i for i, row in enumerate(made.events) if row[1:4] == ["rust", "dead", f"{T}2"])
    made.events.insert(at, made.events[at])
    assert "feedback dead 0, " in found(made, tmp_path, "request and cancel sent together")


def test_a_capture_needs_every_scenario_three_times(tmp_path, made):
    for p in range(1, 4):
        made.write(tmp_path / str(p) / "cancel 04")
    done = subprocess.run([sys.executable, str(SCRIPTS / "check_stage4.py"), str(tmp_path)], capture_output=True,
                          text=True)
    assert done.stderr == ""
    assert done.returncode == 1
    assert "cancel 06: 0 passes, at least 3 needed" in done.stdout
    assert "cancel 04: " not in done.stdout
    assert done.stdout.rstrip().endswith(f"REFUSED: 3 scenarios played, {len(SCENARIOS) - 1} problems")
