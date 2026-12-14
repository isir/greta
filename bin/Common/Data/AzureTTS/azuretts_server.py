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
"""

import re
import sys
import threading
from pathlib import Path

import azure.cognitiveservices.speech as speechsdk

HERE = Path(__file__).resolve().parent
out_lock = threading.Lock()


def emit(line):
    with out_lock:
        sys.stdout.write(line + "\n")
        sys.stdout.flush()


def adapt_ssml(ssml, voice_name):
    ssml = ssml.replace("<mark name", "<bookmark mark")
    ssml = re.sub("(<prosody ).+?(>)", '<voice name="{}">'.format(voice_name), ssml)
    return ssml.replace("</prosody>", "</voice>")


def make_synthesizer():
    key = (HERE / "SPEECH_KEY.txt").read_text().strip()
    region = (HERE / "SPEECH_REGION.txt").read_text().strip()
    config = speechsdk.SpeechConfig(subscription=key, region=region)
    synthesizer = speechsdk.SpeechSynthesizer(speech_config=config, audio_config=None)
    synthesizer.viseme_received.connect(
        lambda evt: emit("viseme {:.2f} {}".format(evt.audio_offset / 10000, evt.viseme_id)))
    synthesizer.bookmark_reached.connect(
        lambda evt: emit("bookmark {} {:.2f}".format(evt.text, evt.audio_offset / 10000)))
    connection = speechsdk.Connection.from_speech_synthesizer(synthesizer)
    connection.open(True)
    return synthesizer, connection


def synthesize(synthesizer, ssml, audio_path):
    result = synthesizer.speak_ssml_async(ssml).get()
    if result.reason == speechsdk.ResultReason.SynthesizingAudioCompleted:
        audio_path.write_bytes(result.audio_data)
        return None
    details = result.cancellation_details
    return "{} {}".format(details.reason, details.error_details or "").strip()


def main():
    synthesizer, connection = make_synthesizer()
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
        try:
            error = synthesize(synthesizer, ssml, HERE / Path(audio_name).name)
        except Exception as exc:
            error = repr(exc)
        emit("error " + error.replace("\n", " ") if error else "done")
        connection.open(True)
    connection.close()


if __name__ == "__main__":
    main()
