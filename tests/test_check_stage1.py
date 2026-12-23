"""rust/crates/greta-core/scripts/check_stage1.py on small made-up measurements (no Greta needed)."""
from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import pytest

SCRIPT = Path(__file__).resolve().parents[1] / "rust" / "crates" / "greta-core" / "scripts" / "check_stage1.py"
SPOKEN, LAUGH = "01-salutation", "10-rire"  # golden audio: 3.8264 s (122446 bytes), none
COLUMNS = ["pass", "fml", "request_id", "feedback", "start_ms", "end_ms", "audio_start_s", "audio_bytes", "audio_sha256"]


def rows(spoken: list[int], start_lag: int = 10) -> list[dict]:
    """One pass per duration of `spoken` (end - start, ms), each followed by a laugh."""
    out = []
    for i, ms in enumerate(spoken, 1):
        t = i * 10_000
        out.append(dict(zip(COLUMNS, [i, SPOKEN, f"s{i}", "start,end", t + start_lag, t + start_lag + ms, t / 1000, 122446, "aa"])))
        out.append(dict(zip(COLUMNS, [i, LAUGH, f"l{i}", "start,end", t + 9000, t + 9000, "", 0, ""])))
    return out


# Java: 4300 to 4320 ms, so a Rust pass may take 4260 to 4360 ms.
REFERENCE = rows([4300, 4305, 4310, 4315, 4320])
JAVA = rows([4310] * 5)
RUST = rows([4260, 4300, 4310, 4320, 4360], start_lag=40)


def check(tmp_path: Path, reference: list[dict], java: list[dict], rust: list[dict]) -> subprocess.CompletedProcess:
    files = []
    for name, table in (("reference", reference), ("java", java), ("rust", rust)):
        # The reference of 2026-12-20 was measured before the hash column existed.
        columns = COLUMNS[:-1] if name == "reference" else COLUMNS
        path = tmp_path / f"{name}.tsv"
        path.write_text("\n".join("\t".join(str(r[c]) for c in columns) for r in [dict(zip(COLUMNS, COLUMNS)), *table]) + "\n")
        files.append(path)
    return subprocess.run([sys.executable, SCRIPT, *files], capture_output=True, text=True)


def changed(table: list[dict], index: int, **values) -> list[dict]:
    return [dict(r, **values) if i == index else r for i, r in enumerate(table)]


def test_accepts_passes_at_the_edges_of_the_range(tmp_path):
    result = check(tmp_path, REFERENCE, JAVA, RUST)
    assert result.returncode == 0, result.stdout + result.stderr
    assert "accepted: 10 requests, 2 FML" in result.stdout


@pytest.mark.parametrize(
    ("rust", "why"),
    [
        (changed(RUST, 0, end_ms=10_040 + 4259), "01-salutation pass 1: end - start 4259 ms, outside [4260, 4360]"),
        (changed(RUST, 0, end_ms=10_040 + 4361), "01-salutation pass 1: end - start 4361 ms, outside [4260, 4360]"),
        (changed(RUST, 2, audio_sha256="bb"), "01-salutation pass 2: not Java's audio"),
        (changed(RUST, 2, start_ms=20_041, end_ms=20_041 + 4300), "01-salutation pass 2: start 41 ms after the audio"),
        (changed(RUST, 2, start_ms=19_999, end_ms=19_999 + 4300), "01-salutation pass 2: start -1 ms after the audio"),
        (changed(RUST, 2, feedback="start"), "01-salutation pass 2: feedback start"),
        (changed(RUST, 1, feedback="dead", start_ms=""), "10-rire pass 1: feedback dead"),
        (changed(RUST, 1, audio_bytes=640, audio_start_s=19.0, audio_sha256="cc"), "10-rire pass 1: audio 0.020 s, golden 0.000 s"),
        (changed(RUST, 2, request_id="other"), "01-salutation pass 2: request other is not in Java's measurement"),
        (RUST[:8], "01-salutation: 4 Rust passes, at least 5 needed"),
        ([r for r in RUST if r["fml"] != LAUGH], "10-rire: 0 Rust passes, at least 5 needed"),
    ],
)
def test_refuses(tmp_path, rust, why):
    result = check(tmp_path, REFERENCE, JAVA, rust)
    assert result.returncode == 1, result.stdout + result.stderr
    assert why in result.stdout


def test_a_wrong_duration_is_refused_even_when_java_has_it_too(tmp_path):
    short = [dict(r, audio_bytes=100_000) if r["fml"] == SPOKEN else r for r in JAVA]
    rust = [dict(r, audio_bytes=100_000) if r["fml"] == SPOKEN else r for r in RUST]
    result = check(tmp_path, REFERENCE, short, rust)
    assert result.returncode == 1
    assert "01-salutation pass 1: audio 3.125 s, golden 3.826 s" in result.stdout


def test_a_reference_that_is_too_small_or_too_spread_is_refused(tmp_path):
    result = check(tmp_path, REFERENCE[:8], JAVA, RUST)
    assert result.returncode == 1
    assert "01-salutation: 4 Java reference passes, at least 5 needed" in result.stdout
    result = check(tmp_path, rows([4300, 4300, 4300, 4300, 4341]), JAVA, RUST)
    assert result.returncode == 1
    assert "01-salutation: Java alone varies by 41 ms" in result.stdout
    never_ends = [dict(r, feedback="start", end_ms="") if r["fml"] == SPOKEN else r for r in REFERENCE]
    result = check(tmp_path, never_ends, JAVA, RUST)
    assert result.returncode == 1
    assert "01-salutation: no Java reference pass has a start and an end" in result.stdout


def sad(rows_: list[dict]) -> list[dict]:
    """The same passes, as 07-emotion-tristesse (golden audio 3.2139 s)."""
    return [dict(r, fml="07-emotion-tristesse", audio_bytes=102846) for r in rows_ if r["fml"] == SPOKEN]


def test_07_may_also_take_its_short_variant(tmp_path):
    reference = sad(rows([5164, 5165, 5166, 5168, 5169]))
    java = sad(rows([5166] * 5))
    result = check(tmp_path, reference, java, sad(rows([5124, 5209, 3636, 3700, 3750])))
    assert result.returncode == 0, result.stdout + result.stderr
    result = check(tmp_path, reference, java, sad(rows([5170, 5170, 3635, 3751, 4400])))
    assert result.returncode == 1
    for number, ms in ((3, 3635), (4, 3751), (5, 4400)):
        why = f"07-emotion-tristesse pass {number}: end - start {ms} ms, outside [5124, 5209] and [3636, 3750]"
        assert why in result.stdout


def test_the_short_variant_is_for_07_only(tmp_path):
    result = check(tmp_path, REFERENCE, JAVA, changed(RUST, 0, end_ms=10_040 + 3700))
    assert result.returncode == 1
    assert "01-salutation pass 1: end - start 3700 ms, outside [4260, 4360]\n" in result.stdout
