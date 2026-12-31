use std::fs;
use std::path::{Path, PathBuf};

/// All packages, including the test support crate and UI workbench.
pub(super) fn source_roots(root: &Path) -> Vec<(String, PathBuf)> {
    let mut roots = Vec::new();
    for group in ["crates", "apps", "tests"] {
        for entry in fs::read_dir(root.join(group)).unwrap() {
            let dir = entry.unwrap().path();
            if dir.join("Cargo.toml").is_file() {
                roots.push((format!("{group}/{}", dir.file_name().unwrap().to_str().unwrap()), dir.join("src")));
            }
        }
    }
    roots.sort();
    roots
}
