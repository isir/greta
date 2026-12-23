#![allow(dead_code)]

pub mod bones;
pub mod glb;
pub mod running;

use std::path::{Path, PathBuf};

pub const NINE: [&str; 9] = [
    "alice", "camille", "eddy", "emma", "jack", "john", "laura", "lena", "tom",
];

pub fn repo() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.."))
}

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/bones")
        .join(name)
}

/// A checkout with only these files of `media/`, in an empty folder of its own.
pub fn checkout(folder: &str, files: &[impl AsRef<str>]) -> PathBuf {
    let repo = Path::new(env!("CARGO_TARGET_TMPDIR")).join(folder);
    if repo.exists() {
        std::fs::remove_dir_all(&repo).unwrap();
    }
    std::fs::create_dir_all(repo.join("bin")).unwrap();
    for file in files.iter().map(AsRef::as_ref) {
        let path = repo.join("bin/Player/Data/media").join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, media(file)).unwrap();
    }
    std::fs::write(repo.join("bin/Modular.xml"), "").unwrap();
    repo
}

/// A file of a character's, below `bin/Player/Data/media/`.
pub fn media(path: &str) -> Vec<u8> {
    let path = repo().join("bin/Player/Data/media").join(path);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}
