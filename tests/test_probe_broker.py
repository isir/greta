"""The comparison of two brokers' answers (rust/crates/greta-bus/scripts/probe_broker.py, `--against`)."""
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "rust/crates/greta-bus/scripts"))

from probe_broker import differences, read_table  # noqa: E402

ACTIVEMQ = ROOT / "rust/crates/greta-bus/tests/fixtures/broker-activemq.tsv"

JAVA = [
    ("version", "CONNECT 1.2", "CONNECTED | heart-beat:0,0 | server:ActiveMQ/x | session:* | version:1.2 | ''"),
    ("message", "text", "MESSAGE | destination:/topic/t | expires:0 | message-id:* | priority:4 | subscription:s"
                        " | timestamp:* | 'hello'"),
    ("error", "receipt", "ERROR | content-type:text/plain | message:Not connected. | receipt-id:1 | '<text>'"
                         " ## CLOSED"),
    ("~latency", "600 face frames, ms", "p50 0.52"),
    ("greta", "FML with content-length", "no feedback"),
]
RUST = [
    ("version", "CONNECT 1.2", "CONNECTED | heart-beat:0,0 | server:greta-bus/0 | session:* | version:1.2 | ''"),
    ("message", "text", "MESSAGE | destination:/topic/t | message-id:* | subscription:s | 'hello'"),
    ("error", "receipt", "ERROR | message:the first frame must be CONNECT | receipt-id:1 | '' ## CLOSED"),
    ("~latency", "600 face frames, ms", "p50 0.10"),
    ("greta", "FML with content-length", "start end"),
]


def test_what_may_differ_is_no_difference():
    assert differences(RUST, JAVA) == []
    assert differences(JAVA, JAVA, greta=True) == []


def test_the_greta_lines_count_when_asked_for():
    assert [case for _, case, *_ in differences(RUST, JAVA, greta=True)] == ["FML with content-length"]


def test_a_changed_answer_is_a_difference():
    scenario, case, answer = RUST[1]
    changed = [RUST[0], (scenario, case, answer.replace("hello", "hell")), *RUST[2:]]
    [(_, case, ours, theirs)] = differences(changed, JAVA)
    assert case == "text"
    assert "'hell'" in ours and "'hello'" in theirs


def test_an_error_that_stays_open_is_a_difference():
    scenario, case, answer = RUST[2]
    still_open = [*RUST[:2], (scenario, case, answer.removesuffix(" ## CLOSED")), *RUST[3:]]
    assert len(differences(still_open, JAVA)) == 1


def test_a_missing_line_is_a_difference_on_either_side():
    assert [(d[1], d[2]) for d in differences(RUST[1:], JAVA)] == [("CONNECT 1.2", "missing")]
    assert [(d[1], d[3]) for d in differences(RUST, JAVA[1:])] == [("CONNECT 1.2", "missing")]


def test_a_table_is_read_as_it_was_written():
    rows = read_table(ACTIVEMQ)
    assert len(rows) == 155
    assert rows[0][:2] == ("version", "CONNECT without accept-version")
    assert differences(rows, rows, greta=True) == []
