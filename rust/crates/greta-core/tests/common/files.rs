//! The FML files of the repository.

use std::path::{Path, PathBuf};

/// Every XML file in `folder` and below, in the order of their paths.
pub fn xml_files(folder: &Path) -> Vec<PathBuf> {
    fn add(folder: &Path, found: &mut Vec<PathBuf>) {
        let entries = std::fs::read_dir(folder);
        for entry in entries.unwrap_or_else(|e| panic!("{}: {e}", folder.display())) {
            let path = entry.unwrap().path();
            if path.is_dir() {
                add(&path, found);
            } else if path.extension().is_some_and(|e| e == "xml") {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    add(folder, &mut found);
    found.sort();
    found
}

/// The text that the Python client sends for a file (`greta_client.read_fml`).
pub fn as_sent(bytes: &[u8]) -> String {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_lowercase();
    if head.contains("iso-8859-1") || head.contains("latin-1") {
        bytes.iter().map(|&byte| char::from(byte)).collect()
    } else {
        String::from_utf8(bytes.to_vec()).unwrap()
    }
}
