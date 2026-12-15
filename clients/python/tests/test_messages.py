import io
import wave

import numpy as np
import pytest

from greta_client.messages import (
    parse_audio,
    parse_feedback,
    parse_frames,
    read_fml,
    request_id_of,
    set_fml_id,
)


def test_parse_frames_two_frames():
    text = "\n1 0 1 0 \n100 5 -7 \n0 1 0 0 \n101 42 \n"
    f1, f2 = parse_frames("bap", text, "gc-1")
    assert (f1.frame, f2.frame) == (100, 101)
    assert f1.t == pytest.approx(4.0)
    assert f1.values.tolist() == [0, 5, 0, -7, 0]
    assert f1.mask.tolist() == [False, True, False, True, False]
    assert f2.values[2] == 42 and f2.mask.sum() == 1
    assert f1.kind == "bap" and f1.request_id == "gc-1"


def test_parse_frames_empty():
    assert parse_frames("fap", "", "x") == []


def test_request_id_of():
    assert request_id_of("gc-abc_11797010176367") == "gc-abc"
    assert request_id_of("gc-abc_1") == "gc-abc"
    assert request_id_of("gc-abc") == "gc-abc"


def test_parse_audio_and_wav():
    pcm = np.arange(-100, 100, dtype="<i2").tobytes()
    headers = {"content-id": "gc-a_1", "sample rate": "16000.0", "channels": "1",
               "sample size in bits": "16", "is big endian": "false", "start at": "15.214"}
    a = parse_audio(headers, pcm)
    assert (a.request_id, a.sample_rate, a.sample_width, a.start) == ("gc-a", 16000, 2, 15.214)
    assert a.duration == pytest.approx(200 / 16000)
    with wave.open(io.BytesIO(a.wav_bytes())) as w:
        assert (w.getframerate(), w.getnchannels(), w.getnframes()) == (16000, 1, 200)
        assert w.readframes(200) == pcm


def test_big_endian_audio_converted():
    pcm = np.array([1, -2], ">i2").tobytes()
    headers = {"sample rate": "8000", "channels": "1", "sample size in bits": "16",
               "is big endian": "true", "start at": "0"}
    with wave.open(io.BytesIO(parse_audio(headers, pcm).wav_bytes())) as w:
        assert np.frombuffer(w.readframes(2), "<i2").tolist() == [1, -2]


def test_parse_feedback():
    e = parse_feedback({"feedback-type": "start", "feedback-id": "gc-1", "feedback-time": "15257"})
    assert (e.request_id, e.type, e.t) == ("gc-1", "start", 15.257)


@pytest.mark.parametrize("fml, expected", [
    ('<?xml version="1.0"?>\n<fml-apml>\n<bml/></fml-apml>', '<fml-apml id="R">'),
    ('<fml-apml id="old" composition="replace"><bml/></fml-apml>', '<fml-apml id="R" composition="replace">'),
    ("<!-- c --><fml-apml\n  id='old'>", '<fml-apml\n  id="R">'),
])
def test_set_fml_id(fml, expected):
    assert expected in set_fml_id(fml, "R")


def test_set_fml_id_keeps_child_ids():
    out = set_fml_id('<fml-apml><bml id="b1"/></fml-apml>', "R")
    assert out == '<fml-apml id="R"><bml id="b1"/></fml-apml>'


def test_read_fml_latin1(tmp_path):
    p = tmp_path / "f.xml"
    p.write_bytes('<?xml version="1.0" encoding="ISO-8859-1"?><fml-apml>é</fml-apml>'.encode("iso-8859-1"))
    assert "é" in read_fml(p)
