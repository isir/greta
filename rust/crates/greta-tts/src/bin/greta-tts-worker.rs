//! The Rust TTS worker, a drop-in for `bin/Common/Data/AzureTTS/azuretts_server.py`. Greta starts it when
//! `GRETA_TTS_WORKER` names it, in `bin/Common/Data/AzureTTS/`; it replays `GRETA_TTS_REPLAY` (relative to the
//! repository root, found four folders up, as the Python worker does). Without it, every request is answered with an
//! error for now.

use std::io::{BufReader, Write};
use std::process::ExitCode;

use greta_tts::worker::{Replay, run, store_from_env};

fn main() -> ExitCode {
    let dir = match std::env::current_dir() {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!("greta-tts-worker: no working directory: {e}");
            return ExitCode::FAILURE;
        }
    };
    let repo = dir.ancestors().nth(4).unwrap_or(&dir).to_path_buf();
    let mut input = BufReader::new(std::io::stdin().lock());
    let mut output = std::io::stdout().lock();
    let result = match store_from_env(std::env::var_os("GRETA_TTS_REPLAY").as_deref(), &repo) {
        Some(store) => {
            let banner = format!("replaying TTS from {}", store.display());
            let mut replay = Replay { store };
            run(
                Some(&banner),
                Some(&mut replay),
                &dir,
                &mut input,
                &mut output,
            )
        }
        None => run(None, None, &dir, &mut input, &mut output),
    };
    let _ = output.flush();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("greta-tts-worker: {e}");
            ExitCode::FAILURE
        }
    }
}
