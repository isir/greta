//! The characters: their names, where their files are, and how they become a `.glb`.
//!
//! What is made stays on the user's computer: whether the characters may be passed on is not known.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::figure::Figure;
use crate::glb;
use crate::ogre::{Bone, mesh, pictures, skeleton};

/// Those with the skeleton that the mapping knows. Their folders have these names, and `ASPECT` in the characters'
/// files too.
pub const NAMES: [&str; 9] = [
    "alice", "camille", "eddy", "emma", "jack", "john", "laura", "lena", "tom",
];

/// The only material that has no picture.
const GLASS: &str = "_Eye_trans";

/// Capitals do not matter. The error lists the names.
pub fn find(name: &str) -> Result<&'static str, String> {
    let known = NAMES.iter().find(|known| known.eq_ignore_ascii_case(name));
    let known = known.copied();
    known.ok_or_else(|| format!("no character {name:?}: there are {}", NAMES.join(", ")))
}

/// The Greta checkout of a folder in it, as an absolute path.
pub fn checkout(folder: &Path) -> Result<PathBuf, String> {
    let folder = std::path::absolute(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut above = folder.ancestors();
    let repo = above.find(|dir| dir.join("bin/Modular.xml").is_file());
    let repo = repo.ok_or_else(|| format!("no Greta checkout at {} or above", folder.display()))?;
    Ok(repo.to_path_buf())
}

/// What moves the character's bones.
pub fn figure(repo: &Path, name: &str) -> Result<Figure, String> {
    Figure::new(bones(repo, name)?).map_err(|why| format!("{name}: {why}"))
}

/// Where the character's `.glb` is, once it is made.
pub fn glb(repo: &Path, name: &str) -> PathBuf {
    let folder = repo.join("renderer").join("characters");
    folder.join(format!("{name}.glb"))
}

/// Makes the character's `.glb`. One that is there stays until the new one is whole.
pub fn convert(repo: &Path, name: &str) -> Result<PathBuf, String> {
    let bones = bones(repo, name)?;
    let parts = read(&media(repo).join(name).join("body.mesh"), mesh)?;
    let scripts = media(repo).join("autodesk.material");
    let known = read(&scripts, |text| {
        Ok(pictures(&String::from_utf8_lossy(text)))
    })?;
    let mut jpegs = HashMap::new();
    for part in &parts {
        let material = &part.material;
        if material == GLASS || jpegs.contains_key(material) {
            continue;
        }
        let picture = known.get(material);
        let picture =
            picture.ok_or_else(|| format!("{}: no picture for {material}", scripts.display()))?;
        let jpeg = read(&media(repo).join(picture), |bytes| {
            let begins = bytes.starts_with(&[0xff, 0xd8]);
            begins.then(|| bytes.to_vec()).ok_or("not a JPEG".into())
        })?;
        jpegs.insert(material.clone(), jpeg);
    }
    let path = glb(repo, name);
    write(&path, &glb::write(&bones, &parts, &jpegs))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

fn media(repo: &Path) -> PathBuf {
    repo.join("bin/Player/Data/media")
}

fn bones(repo: &Path, name: &str) -> Result<Vec<Bone>, String> {
    read(&media(repo).join(name).join("body.skeleton"), skeleton)
}

/// Errors name the file.
fn read<T>(path: &Path, with: impl Fn(&[u8]) -> Result<T, String>) -> Result<T, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string());
    let content = bytes.and_then(|bytes| with(&bytes));
    content.map_err(|why| format!("{}: {why}", path.display()))
}

/// Under another name first, so that there is never half a file under its own.
fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let unfinished = path.with_extension("glb.unfinished");
    let written = std::fs::write(&unfinished, content);
    let written = written.and_then(|()| std::fs::rename(&unfinished, path));
    if written.is_err() {
        // The first error is the one to tell.
        let _ = std::fs::remove_file(&unfinished);
    }
    written
}
