//! greta-tts on the real AzureTTS.java traffic (tests/fixtures/record.py) and the recordings of tests/tts/.

use std::io::Cursor;
use std::path::PathBuf;

use greta_tts::protocol::{Event, Next, read_request};
use greta_tts::ssml::{adapt, key, python_strip};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn store() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/tts")
}

#[test]
fn every_request_java_sent_maps_to_its_recording() {
    let mut input = Cursor::new(std::fs::read(fixture("requests.bin")).unwrap());
    let mut count = 0;
    loop {
        match read_request(&mut input).unwrap() {
            Next::End => break,
            Next::BadRequest(line) => panic!("unexpected {line}"),
            Next::Request(req) => {
                count += 1;
                let body = String::from_utf8(req.body).unwrap();
                let adapted = adapt(python_strip(&body), &req.voice);
                let k = key(&adapted);
                let recorded = std::fs::read_to_string(store().join(format!("{k}.ssml")))
                    .unwrap_or_else(|e| panic!("request {count}: no recording {k}: {e}"))
                    .replace("\r\n", "\n"); // a text file: Git checks it out with CRLF on Windows
                assert_eq!(recorded, format!("{adapted}\n"), "request {count}");
            }
        }
    }
    assert_eq!(count, 17);
}

#[test]
fn every_recorded_event_line_formats_back_to_itself() {
    let mut lines = 0;
    for entry in std::fs::read_dir(store()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "events") {
            for line in std::fs::read_to_string(&path).unwrap().lines() {
                let event =
                    Event::parse(line).unwrap_or_else(|| panic!("{}: {line:?}", path.display()));
                assert_eq!(event.line(), line, "{}", path.display());
                lines += 1;
            }
        }
    }
    assert!(lines > 500, "only {lines} event lines");
}

#[test]
fn the_rust_worker_answers_javas_requests_exactly_like_the_python_worker() {
    use greta_tts::worker::{Replay, run, store_from_env};
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap();
    let store = store_from_env(Some(std::ffi::OsStr::new("tests/tts")), &repo).unwrap();
    let dir = std::env::temp_dir().join(format!("greta-tts-differential-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let mut out = Vec::new();
    let banner = format!("replaying TTS from {}", store.display());
    let mut replay = Replay {
        store: store.clone(),
    };
    run(
        Some(&banner),
        Some(&mut replay),
        &dir,
        &mut Cursor::new(std::fs::read(fixture("requests.bin")).unwrap()),
        &mut out,
    )
    .unwrap();

    let python = std::fs::read_to_string(fixture("responses.txt"))
        .unwrap()
        .replace("<repo>/tests/tts", store.to_str().unwrap()); // with the system's separators
    let rust = String::from_utf8(out).unwrap();
    assert_eq!(rust.lines().count(), 688);
    assert_eq!(rust, python);

    // The last request was 16-hochement's sentence: output0.wav is its recording, byte for byte.
    let mut input = Cursor::new(std::fs::read(fixture("requests.bin")).unwrap());
    let mut last = None;
    while let Next::Request(req) = read_request(&mut input).unwrap() {
        last = Some(req);
    }
    let last = last.unwrap();
    let k = key(&adapt(
        python_strip(std::str::from_utf8(&last.body).unwrap()),
        &last.voice,
    ));
    assert_eq!(
        std::fs::read(dir.join("output0.wav")).unwrap(),
        std::fs::read(store.join(format!("{k}.wav"))).unwrap()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
