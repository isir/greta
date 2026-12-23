//! The agent's picture without Java: what the core says becomes bones and voice for a window in Godot
//! (`rust/README.md`).

use std::path::Path;
use std::process::ExitCode;

use greta_avatar::bridge::Bridge;
use greta_avatar::characters::{checkout, convert, figure, glb};
use greta_avatar::options::{Options, Show, Task, USAGE};
use greta_avatar::server::{PATIENCE, listen, serve};

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let options = match Options::read(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(why) => {
            eprintln!("greta-avatar: {why}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(options).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("greta-avatar: {why}");
            ExitCode::FAILURE
        }
    }
}

async fn run(options: Options) -> Result<(), String> {
    let repo = checkout(&options.greta)?;
    match options.task {
        Task::Convert { characters } => {
            for name in characters {
                println!("greta-avatar: made {}", convert(&repo, name)?.display());
            }
            Ok(())
        }
        Task::Show(what) => show(&repo, what).await,
    }
}

/// Until the user ends it.
async fn show(repo: &Path, what: Show) -> Result<(), String> {
    let Show {
        character,
        host,
        port,
        listen: windows,
    } = what;
    let path = glb(repo, character);
    if !path.is_file() {
        let path = path.display();
        return Err(format!(
            "no {path}. This makes it: greta-avatar convert {character}"
        ));
    }
    let bridge = Bridge::new(character, figure(repo, character)?, &path);
    let windows = listen(windows).await?;
    let address = windows.local_addr().map_err(|e| e.to_string())?;
    println!("greta-avatar ready on {address}: {character}");
    match serve(bridge, windows, format!("{host}:{port}"), PATIENCE).await {}
}
