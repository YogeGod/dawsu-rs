//! The empty folders of a mapset in a project file. A zip entry is always a file there, so the
//! folders are a list of names, checked here before any of them is made.

use crate::osz::safe_name;
use crate::project_archive::ArchiveRefusal;
use std::collections::{HashMap, HashSet};

/// The longest path, in bytes, that Linux takes; Windows and macOS take less.
const MAX_PATH_BYTES: usize = 4096;

/// The folders a path goes through, the outermost first, without the path itself.
fn parents(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(at, _)| &path[..at])
}

/// Refuses a list that could not be made next to `files` on every system: an unsafe name, a name
/// that is there already in any capitals, a folder that is not empty, or more than `room` folders
/// to make, counting those on the way.
pub(crate) fn check<'a>(files: impl Iterator<Item = &'a str>, folders: &'a [String], room: usize) -> Result<(), ArchiveRefusal> {
    if folders.is_empty() {
        return Ok(());
    }
    let refuse = |name: &str| Err(ArchiveRefusal::UnsafeName(name.chars().take(200).collect()));
    // Each folder has one spelling. Two would be one folder on Windows and two on Linux.
    let (mut taken, mut spelled) = (HashSet::new(), HashMap::new());
    for file in files {
        taken.insert(file.to_lowercase());
        for parent in parents(file) {
            spelled.entry(parent.to_lowercase()).or_insert(parent);
        }
    }
    // What has something in it: a file, or a folder that is on the list itself.
    let mut filled: HashSet<String> = spelled.keys().cloned().collect();
    let (mut empty, mut new) = (HashSet::new(), 0);
    for folder in folders {
        if folder.len() > MAX_PATH_BYTES || !safe_name(folder) {
            return refuse(folder);
        }
        for path in parents(folder).chain([folder.as_str()]) {
            let key = path.to_lowercase();
            if taken.contains(&key) {
                return refuse(folder);
            }
            if path.len() < folder.len() {
                filled.insert(key.clone());
            } else if !empty.insert(key.clone()) {
                return refuse(folder);
            }
            match spelled.get(&key) {
                Some(spelling) if *spelling != path => return refuse(folder),
                Some(_) => {}
                None => {
                    spelled.insert(key, path);
                    new += 1;
                    if new > room {
                        return Err(ArchiveRefusal::TooManyEntries);
                    }
                }
            }
        }
    }
    folders.iter().find(|folder| filled.contains(&folder.to_lowercase())).map_or(Ok(()), |folder| refuse(folder))
}
