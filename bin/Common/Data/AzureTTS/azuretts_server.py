"""Long-lived Azure TTS worker for Greta's AzureTTS module.

Started once by AzureTTS.java, it keeps the Speech SDK loaded and the
connection to Azure open, so each sentence only pays for the synthesis.

Protocol (stdin, binary):
    synth <voice> <audio_file_name> <nbytes>\n<nbytes of UTF-8 SSML>
Answer (stdout, one event per line):
    viseme <offset_ms> <id>
    bookmark <name> <offset_ms>
    done            or      error <message>
The process exits when stdin is closed.

Recording and replay, for the reference tests (paths relative to the repository root):
    GRETA_TTS_RECORD=tests/tts   synthesize with Azure and also save each answer in the folder
    GRETA_TTS_REPLAY=tests/tts   answer from the folder only: no Azure, no key, no network;
                                 an SSML that was never recorded gives an error, never silence
Entries are named after a hash of the SSML sent to Azure (voice included):
<hash>.wav, <hash>.events (the viseme/bookmark lines, in order), <hash>.ssml (for reading).
"""

import hashlib
import os
import re
import shutil
import sys
import threading
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
out_lock = threading.Lock()
recorded_events = None  # list while recording a synthesis


def emit(line):
    with out_lock:
        sys.stdout.write(line + "\n")
        sys.stdout.flush()


def event(line):
    emit(line)
    if recorded_events is not None:
        recorded_events.append(line)


def store_from_env(name):
    value = os.environ.get(name)
    if not value:
        return None
    path = Path(value)
    return path if path.is_absolute() else REPO / path


def ssml_key(ssml):
    return hashlib.sha256(ssml.encode("utf-8")).hexdigest()[:16]


def save_entry(store, key, ssml, audio_path, events):
    store.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(audio_path, store / (key + ".wav"))
    (store / (key + ".events")).write_text("".join(e + "\n" for e in events), encoding="utf-8")
    (store / (key + ".ssml")).write_text(ssml + "\n", encoding="utf-8")


def replay_entry(store, key, ssml, audio_path):
    wav = store / (key + ".wav")
    if not wav.is_file():
        text = re.sub("<[^>]+>", "", ssml).strip()
        return "replay: no recording {} in {} for: {}".format(key, store, text)
    for line in (store / (key + ".events")).read_text(encoding="utf-8").splitlines():
        emit(line)
    shutil.copyfile(wav, audio_path)
    return None


def adapt_ssml(ssml, voice_name):
    ssml = ssml.replace("<mark name", "<bookmark mark")
    ssml = re.sub("(<prosody ).+?(>)", '<voice name="{}">'.format(voice_name), ssml)
    return ssml.replace("</prosody>", "</voice>")


def make_synthesizer():
    import azure.cognitiveservices.speech as speechsdk
    key = (HERE / "SPEECH_KEY.txt").read_text().strip()
    region = (HERE / "SPEECH_REGION.txt").read_text().strip()
    config = speechsdk.SpeechConfig(subscription=key, region=region)
    synthesizer = speechsdk.SpeechSynthesizer(speech_config=config, audio_config=None)
    synthesizer.viseme_received.connect(
        lambda evt: event("viseme {:.2f} {}".format(evt.audio_offset / 10000, evt.viseme_id)))
    synthesizer.bookmark_reached.connect(
        lambda evt: event("bookmark {} {:.2f}".format(evt.text, evt.audio_offset / 10000)))
    connection = speechsdk.Connection.from_speech_synthesizer(synthesizer)
    connection.open(True)
    return synthesizer, connection


def synthesize(synthesizer, ssml, audio_path):
    import azure.cognitiveservices.speech as speechsdk
    result = synthesizer.speak_ssml_async(ssml).get()
    if result.reason == speechsdk.ResultReason.SynthesizingAudioCompleted:
        audio_path.write_bytes(result.audio_data)
        return None
    details = result.cancellation_details
    return "{} {}".format(details.reason, details.error_details or "").strip()


def main():
    global recorded_events
    replay = store_from_env("GRETA_TTS_REPLAY")
    record = None if replay else store_from_env("GRETA_TTS_RECORD")
    synthesizer = connection = None
    if replay:
        emit("replaying TTS from {}".format(replay))
    else:
        synthesizer, connection = make_synthesizer()
        if record:
            emit("recording TTS into {}".format(record))
    emit("ready")
    stdin = sys.stdin.buffer
    while True:
        header = stdin.readline()
        if not header:
            break
        parts = header.decode("utf-8").split()
        if len(parts) != 4 or parts[0] != "synth":
            emit("error bad request: {!r}".format(header))
            continue
        _, voice, audio_name, size = parts
        ssml = adapt_ssml(stdin.read(int(size)).decode("utf-8").strip(), voice)
        (HERE / "python_log.txt").write_text(
            "##### SSML received #####\n{}\n#########################\n".format(ssml),
            encoding="utf-8")
        audio_path = HERE / Path(audio_name).name
        key = ssml_key(ssml)
        try:
            if replay:
                error = replay_entry(replay, key, ssml, audio_path)
            else:
                recorded_events = [] if record else None
                error = synthesize(synthesizer, ssml, audio_path)
                if record and not error:
                    save_entry(record, key, ssml, audio_path, recorded_events)
        except Exception as exc:
            error = repr(exc)
        finally:
            recorded_events = None
        emit("error " + error.replace("\n", " ") if error else "done")
        if connection:
            connection.open(True)
    if connection:
        connection.close()


if __name__ == "__main__":
    main()
