//! Every FML document of the repository, with recordings of a made-up voice, to compare both cores beyond `tests/fml`:
//!     cargo run --release -p greta-core --example made_up_voice -- <folder>
//! writes into a folder that does not exist yet
//! - `fml/<NNN>.xml`: the documents of `bin/Examples` and `tests/fml`, identical ones once, without those that have a
//!   `<!DOCTYPE>`, which neither core reads;
//! - `names.tsv`: each number and the files it stands for;
//! - `tts/`: a recording of every sentence, for `GRETA_TTS_REPLAY`: 40 ms per character and the breaks asked for, a
//!   viseme per word, the bookmarks where they stand. The sound is silence, but for its first bytes, which name the
//!   sentence.

#[path = "../tests/common/files.rs"]
mod files;
#[path = "../tests/common/made_up.rs"]
mod made_up;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use files::{as_sent, xml_files};
use greta_core::character::Character;
use greta_core::draw::RandomDraw;
use greta_core::fml::parse;
use greta_core::planner::plan;
use greta_core::speech::DEFAULT_VOICE;
use made_up::MadeUp;

fn main() -> ExitCode {
    let Some(out) = std::env::args().nth(1).map(PathBuf::from) else {
        eprintln!("usage: made_up_voice <folder that does not exist yet>");
        return ExitCode::from(2);
    };
    match write(&out) {
        Ok(told) => {
            println!("{told}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("made_up_voice: {why}");
            ExitCode::FAILURE
        }
    }
}

fn write(out: &Path) -> Result<String, String> {
    let failed = |path: &Path, e: std::io::Error| format!("{}: {e}", path.display());
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let folders = ["bin/Examples", "tests/fml"].map(|folder| repo.join(folder));
    let files = folders.iter().flat_map(|folder| xml_files(folder));
    let mut documents: Vec<(Vec<u8>, Vec<String>)> = Vec::new();
    for file in files {
        let bytes = fs::read(&file).map_err(|e| failed(&file, e))?;
        if String::from_utf8_lossy(&bytes).contains("<!DOCTYPE") {
            continue;
        }
        let name = file.strip_prefix(&repo).unwrap().display().to_string();
        match documents.iter_mut().find(|(known, _)| *known == bytes) {
            Some((_, names)) => names.push(name),
            None => documents.push((bytes, vec![name])),
        }
    }

    if out.exists() {
        return Err(format!("{} exists", out.display()));
    }
    let (fml, tts) = (out.join("fml"), out.join("tts"));
    for folder in [&fml, &tts] {
        fs::create_dir_all(folder).map_err(|e| failed(folder, e))?;
    }
    let character = Character::load(
        &repo.join("bin"),
        "Common/Data/characters/Camille_deterministic.ini".as_ref(),
    )?;
    let mut voice = MadeUp::default();
    let mut names = String::from("number\tfile\n");
    for (number, (bytes, files)) in documents.iter().enumerate() {
        let number = format!("{:03}", number + 1);
        for file in files {
            names.push_str(&format!("{number}\t{file}\n"));
        }
        let path = fml.join(format!("{number}.xml"));
        fs::write(&path, bytes).map_err(|e| failed(&path, e))?;
        let planned = parse(&as_sent(bytes)).map_err(|e| e.to_string());
        let planned = planned.and_then(|intentions| {
            let mut draw = RandomDraw::new(0);
            plan(intentions, &character, DEFAULT_VOICE, &mut voice, &mut draw)
        });
        if let Err(why) = planned {
            println!("{number} ({}) cannot be planned: {why}", files[0]);
        }
    }
    let path = out.join("names.tsv");
    fs::write(&path, names).map_err(|e| failed(&path, e))?;
    let lasts = voice.write(&tts)?;
    Ok(format!(
        "{} documents ({} files), {} sentences, {} s",
        documents.len(),
        documents
            .iter()
            .map(|(_, files)| files.len())
            .sum::<usize>(),
        voice.said.len(),
        lasts / 1000
    ))
}
