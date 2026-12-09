//! The hitsound library's "Sound sets" folder: reading set files, the index of what they hold,
//! the library list, where a picked set is copied, library file names and new set ids.

use crate::snapshot::SnapshotEntry;
use dawsu_foundation::{digest::sha256_hex, safe_write};
use dawsu_hitsounding::Hitsounds;
use dawsu_hitsounding::sound_sets::{SoundSet, SoundSetPlacement, read_dawsuset};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The folder in the hitsound library that holds sound set files.
pub const LIBRARY_FOLDER: &str = "Sound sets";
pub const MAX_SET_BYTES: u64 = 96 * 1024 * 1024;

/// Reads a `.dawsuset` file, checking its size before reading it.
pub fn read_set_file(path: &Path) -> Result<(Vec<u8>, SoundSet), String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let size = std::fs::metadata(path).map_err(|_| format!("Could not read {name}. Check that another program is not using it."))?.len();
    if size > MAX_SET_BYTES {
        return Err(format!("{name} is over 96 MB."));
    }
    let bytes = std::fs::read(path).map_err(|_| format!("Could not read {name}. Check that another program is not using it."))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| format!("{name} is not a sound set file."))?;
    let set = read_dawsuset(text).map_err(|e| format!("{name}: {e}"))?;
    Ok((bytes, set))
}

/// Where the picked set goes in the library, worked out without writing anything.
pub enum LibraryCopy {
    /// The set is already there, or was picked from there.
    There,
    /// A new file to create with these bytes.
    New(PathBuf, Vec<u8>),
}

impl LibraryCopy {
    /// Writes the new library file, if any, and returns it so a failed placement can take it back.
    pub fn write(&self) -> Result<Option<PathBuf>, String> {
        match self {
            LibraryCopy::There => Ok(None),
            LibraryCopy::New(target, bytes) => {
                let folder = target.parent().expect("a library file has a folder");
                std::fs::create_dir_all(folder).map_err(|e| format!("Creating the library's {LIBRARY_FOLDER} folder: {e}"))?;
                safe_write::create(target, bytes).map_err(|e| format!("Copying the set into the library: {e}"))?;
                index_written(target, bytes);
                Ok(Some(target.clone()))
            }
        }
    }
}

/// What the library list shows of a set file: its id, name and number of sounds.
#[derive(Clone, Debug, PartialEq)]
pub struct CachedSet {
    pub id: String,
    pub name: String,
    pub sounds: usize,
    /// The file's checksum, which names this version of the set.
    pub digest: String,
    /// The checksum of its sounds (`audio_checksum`): a new one needs new mapset files.
    pub audio: String,
}

/// A file's modified time and size: a cached read stays good while both are unchanged. A file
/// whose time can't be read is stamped without one and recorded as failed, so it isn't read
/// again on every list.
pub type Stamp = (Option<std::time::SystemTime>, u64);

/// What reading the library's set files found, by path (M10). Only sets that were read are kept;
/// a file that could not be read is noted with why and read again on the next list, since it may
/// only have been locked for a moment.
#[derive(Default)]
struct LibraryIndex {
    read: std::collections::HashMap<PathBuf, (Stamp, CachedSet)>,
    failed: std::collections::HashMap<PathBuf, (Stamp, String)>,
    /// Libraries whose files a background thread is reading now.
    reading: std::collections::HashSet<PathBuf>,
}
static LIBRARY_INDEX: std::sync::Mutex<Option<LibraryIndex>> = std::sync::Mutex::new(None);

fn with_index<T>(f: impl FnOnce(&mut LibraryIndex) -> T) -> T {
    let mut index = LIBRARY_INDEX.lock().unwrap_or_else(|e| e.into_inner());
    f(index.get_or_insert_with(Default::default))
}

/// True when the index holds a read set for `path` (a deleted file leaves it on the next list).
pub fn index_holds(path: &Path) -> bool {
    with_index(|index| index.read.contains_key(path))
}

fn stamp(metadata: &std::fs::Metadata) -> Option<Stamp> {
    stamp_of(metadata.modified(), metadata.len())
}

pub fn stamp_of(modified: std::io::Result<std::time::SystemTime>, len: u64) -> Option<Stamp> {
    Some((modified.ok(), len))
}

fn file_label(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Reads one library set file, or takes it from the index when its time and size are unchanged.
fn library_entry(path: &Path, metadata: &std::fs::Metadata) -> Result<CachedSet, String> {
    let stamp = stamp(metadata).ok_or_else(|| format!("Could not read {}. Check that another program is not using it.", file_label(path)))?;
    if let Some(entry) = with_index(|index| index.read.get(path).filter(|(s, _)| *s == stamp).map(|(_, e)| e.clone())) {
        return Ok(entry);
    }
    let result =
        if stamp.0.is_none() { Err(format!("Could not read {}. Check that another program is not using it.", file_label(path))) } else { read_set_file(path) }
            .map(|(bytes, set)| CachedSet { digest: sha256_hex(&bytes), audio: audio_checksum(&set), id: set.id, name: set.name, sounds: set.members.len() });
    with_index(|index| match &result {
        Ok(entry) => {
            index.read.insert(path.to_path_buf(), (stamp, entry.clone()));
            index.failed.remove(path);
        }
        Err(why) => {
            index.read.remove(path);
            index.failed.insert(path.to_path_buf(), (stamp, why.clone()));
        }
    });
    result
}

/// Puts a set file dawsu! just wrote into the index, so the next list or placement needn't wait
/// for it to be read.
pub fn index_written(path: &Path, bytes: &[u8]) {
    let (Ok(metadata), Ok(text)) = (std::fs::metadata(path), std::str::from_utf8(bytes)) else { return };
    let (Some(stamp), Ok(set)) = (stamp(&metadata), read_dawsuset(text)) else { return };
    if stamp.0.is_some() {
        let entry = CachedSet { digest: sha256_hex(bytes), audio: audio_checksum(&set), id: set.id, name: set.name, sounds: set.members.len() };
        with_index(|index| index.read.insert(path.to_path_buf(), (stamp, entry)));
    }
}

#[cfg(test)]
fn library_id(path: &Path, metadata: &std::fs::Metadata) -> Option<String> {
    library_entry(path, metadata).ok().map(|entry| entry.id)
}

/// The `.dawsuset` files in the library's "Sound sets" folder (none when it doesn't exist yet).
/// The index forgets the files of that folder that are gone.
fn set_files(library: &Path) -> Vec<(PathBuf, std::fs::Metadata)> {
    let folder = library.join(LIBRARY_FOLDER);
    let files: Vec<_> = std::fs::read_dir(&folder)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| {
                    let path = entry.path();
                    if !entry.file_type().is_ok_and(|t| t.is_file()) {
                        return None;
                    }
                    let metadata = std::fs::metadata(&path).ok()?;
                    (metadata.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dawsuset"))).then_some((path, metadata))
                })
                .collect()
        })
        .unwrap_or_default();
    let listed: std::collections::HashSet<&PathBuf> = files.iter().map(|(p, _)| p).collect();
    with_index(|index| {
        let gone = |path: &PathBuf| path.parent() == Some(folder.as_path()) && !listed.contains(path);
        index.read.retain(|path, _| !gone(path));
        index.failed.retain(|path, _| !gone(path));
    });
    files
}

/// Every set file in the library, read now on this thread: the sets, and the names of files that
/// could not be read. Saving and placing use it.
pub fn library_sets(library: &Path) -> (Vec<(PathBuf, CachedSet)>, Vec<String>) {
    let mut sets = Vec::new();
    let mut unreadable = Vec::new();
    for (path, metadata) in set_files(library) {
        match library_entry(&path, &metadata) {
            Ok(entry) => sets.push((path, entry)),
            Err(_) => unreadable.push(file_label(&path)),
        }
    }
    (sets, unreadable)
}

/// The library list without reading any set file on this thread: sets already read come from the
/// index, and files that are new, changed or failed last time are read on a background thread.
/// `reading` is true while a file has not been tried at its current time and size.
pub fn library_listing(library: &Path) -> (Vec<(PathBuf, CachedSet)>, Vec<String>, bool) {
    let files = set_files(library);
    let mut sets = Vec::new();
    let mut unreadable = Vec::new();
    let mut to_read = Vec::new();
    let mut reading = false;
    with_index(|index| {
        for (path, metadata) in &files {
            let stamp = stamp(metadata);
            match index.read.get(path) {
                Some((s, entry)) if Some(*s) == stamp => sets.push((path.clone(), entry.clone())),
                _ => {
                    match index.failed.get(path) {
                        Some((s, _)) if Some(*s) == stamp => unreadable.push(file_label(path)),
                        _ => reading = true,
                    }
                    to_read.push(path.clone());
                }
            }
        }
        if !to_read.is_empty() && index.reading.insert(library.to_path_buf()) {
            let library = library.to_path_buf();
            std::thread::spawn(move || {
                for path in to_read {
                    if let Ok(metadata) = std::fs::metadata(&path) {
                        let _ = library_entry(&path, &metadata);
                    }
                }
                with_index(|index| index.reading.remove(&library));
            });
        }
    });
    (sets, unreadable, reading)
}

/// A set in the library list.
#[derive(Clone, Debug, PartialEq)]
pub struct LibrarySet {
    pub id: String,
    pub name: String,
    pub sounds: usize,
    /// The open difficulty has a placement of this set.
    pub in_map: bool,
    /// More than one library file holds this id, so it can't be placed (M10).
    pub duplicate: bool,
    /// The open difficulty has a placement of this set but no library file holds it: listed by
    /// its id, and it can't be placed.
    pub missing: bool,
}

/// The library list: this map's sets first, then the rest, each by name, and the files that could
/// not be read.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundSetLibrary {
    /// False when no hitsound library folder is chosen.
    pub configured: bool,
    pub sets: Vec<LibrarySet>,
    /// File names of set files that could not be read.
    pub unreadable: Vec<String>,
    /// Some files are still being read, so sets may be missing.
    pub reading: bool,
}

/// The library list from what `library_listing` found: this map's sets (`used`, the ids its live
/// placements play) first, then the rest, each by name. An id more than one file holds is listed
/// once and flagged.
pub fn library_list(found: Vec<(PathBuf, CachedSet)>, mut unreadable: Vec<String>, reading: bool, used: std::collections::HashSet<&str>) -> SoundSetLibrary {
    let mut sets: Vec<LibrarySet> = Vec::new();
    for (_, entry) in found {
        if let Some(listed) = sets.iter_mut().find(|s| s.id == entry.id) {
            listed.duplicate = true;
            continue;
        }
        sets.push(LibrarySet {
            in_map: used.contains(entry.id.as_str()),
            duplicate: false,
            missing: false,
            id: entry.id,
            name: entry.name,
            sounds: entry.sounds,
        });
    }
    // A set this map uses is called missing only when every library file was read.
    if !reading && unreadable.is_empty() {
        for id in used {
            if !sets.iter().any(|s| s.id == id) {
                sets.push(LibrarySet { id: id.to_string(), name: String::new(), sounds: 0, in_map: true, duplicate: false, missing: true });
            }
        }
    }
    sets.sort_by(|a, b| b.in_map.cmp(&a.in_map).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())).then_with(|| a.id.cmp(&b.id)));
    unreadable.sort_by_key(|name| name.to_lowercase());
    SoundSetLibrary { configured: true, sets, unreadable, reading }
}

/// The old app's library file name (`MainWindow.SoundSets.cs` 144-147): the set's name with the
/// characters no Windows file name can hold as `_` (`SafeFile.Name`, on every platform), at most
/// 80 characters, then `-<id>`. The id keeps names apart and away from Windows' reserved names.
pub fn set_file_name(name: &str, id: &str) -> String {
    let label: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).take(80).collect();
    format!("{label}-{id}.dawsuset")
}

/// A new GUID-shaped id (version 4 form). dawsu-sound-sets has no GUID crate and adding `uuid`
/// would be a new dependency, so the id is a SHA-256 of the time, a counter, a hash from std's
/// randomly seeded `RandomState` and `seed`.
pub fn new_id(seed: &str) -> String {
    use std::hash::{BuildHasher, Hasher};
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let count = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let random = std::collections::hash_map::RandomState::new().build_hasher().finish();
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_nanos());
    let hex: Vec<char> = sha256_hex(format!("{seed}|{time}|{count}|{random}").as_bytes()).chars().collect();
    let variant = ['8', '9', 'a', 'b'][hex[16].to_digit(16).unwrap_or(0) as usize % 4];
    let part = |range: std::ops::Range<usize>| hex[range].iter().collect::<String>();
    format!("{}-{}-4{}-{variant}{}-{}", part(0..8), part(8..12), part(13..16), part(17..20), part(20..32))
}

/// Where the picked set file goes in the library's "Sound sets" folder. A library file with the
/// same set id and the same bytes is reused; one with the same id and other bytes is never
/// overwritten, so placing is refused. A name already taken gets " (2)" and so on.
pub fn library_target(library: &Path, source: &Path, bytes: &[u8], set: &SoundSet) -> Result<LibraryCopy, String> {
    let folder = library.join(LIBRARY_FOLDER);
    if let Ok(canonical) = folder.canonicalize() {
        if source.canonicalize().is_ok_and(|s| s.parent() == Some(canonical.as_path())) {
            return Ok(LibraryCopy::There);
        }
        for entry in std::fs::read_dir(&canonical).map_err(|e| e.to_string())?.flatten() {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let Ok(metadata) = std::fs::metadata(&path) else { continue };
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dawsuset")) || !metadata.is_file() {
                continue;
            }
            let Ok(entry_set) = library_entry(&path, &metadata) else { continue };
            if entry_set.id == set.id {
                return if entry_set.digest == sha256_hex(bytes) {
                    Ok(LibraryCopy::There)
                } else {
                    Err(format!(
                        "The library already has another version of \"{}\" ({}). Place it from there, or remove one of them.",
                        set.name,
                        entry.file_name().to_string_lossy()
                    ))
                };
            }
        }
    }
    let stem = source.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    (1..1000)
        .map(|n| folder.join(if n == 1 { format!("{stem}.dawsuset") } else { format!("{stem} ({n}).dawsuset") }))
        .find(|target| !target.exists())
        .map(|target| LibraryCopy::New(target, bytes.to_vec()))
        .ok_or_else(|| "No free file name in the library's Sound sets folder.".into())
}

pub fn audio_checksum(set: &SoundSet) -> String {
    let mut bytes = Vec::new();
    for m in &set.members {
        for part in [m.id.as_bytes(), m.slot.as_bytes(), &(m.audio.len() as u64).to_le_bytes(), &m.audio] {
            bytes.extend_from_slice(part);
        }
    }
    sha256_hex(&bytes)
}

/// The refusal for a set id that more than one library file holds (M10).
pub fn duplicate_refusal(copies: usize, name: &str) -> String {
    if copies == 2 {
        format!("Two library files contain \"{name}\". Remove one to place it.")
    } else {
        format!("{copies} library files contain \"{name}\". Remove all but one to place it.")
    }
}

// ---------------------------------------------------------------- linked placements (step 3)

/// Where a placed set stands in the library index, for its placements.
#[derive(Clone, Debug, PartialEq)]
pub enum InLibrary {
    /// One library file holds the set: its path, name, version (the file's checksum) and the
    /// checksum of its sounds.
    Found { path: PathBuf, name: String, digest: String, audio: String },
    /// Every library file was read and none holds it: its placements are frozen.
    Missing,
    /// The set may still be there: no library is chosen, a file could not be read or is being
    /// read, or two files hold the id. Frozen too, with why.
    Unsure(String),
}

pub const READING: &str = "Still reading the sound set library.";
pub const READING_TRY_AGAIN: &str = "Still reading the sound set library. Try again.";

/// An open-time question: placements that use an older version of a library set (M9).
#[derive(Clone, Debug, PartialEq)]
pub struct SetUpdatePrompt {
    pub set_id: String,
    pub name: String,
    pub digest: String,
    pub placements: usize,
    /// Sounds edited by hand that stay on their old files, because Update copies the set to
    /// new files.
    pub edited_keep_files: usize,
}

/// What the Sound set placement dialog shows of one placement.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacementView {
    pub id: u64,
    pub set_id: String,
    /// The set's name; None when the library index doesn't hold it.
    pub name: Option<String>,
    pub edited: usize,
    pub sounds: usize,
    pub gain: i32,
    /// Why the set's volume can't be set, if it can't.
    pub frozen: Option<String>,
    /// The library has a newer version than this placement plays.
    pub newer: bool,
}

/// The sets with these ids in the library index. Reads no set file on this thread: the index
/// reads new and changed files in the background (M10).
pub fn look_up(library: Option<&Path>, ids: &[String]) -> Vec<(String, InLibrary)> {
    let unsure = |why: String| ids.iter().map(|id| (id.clone(), InLibrary::Unsure(why.clone()))).collect();
    let Some(library) = library else { return unsure("Choose the hitsound library folder.".into()) };
    if !library.is_dir() {
        return unsure(format!("Hitsound library folder not found: {}", library.display()));
    }
    let (sets, unreadable, reading) = library_listing(library);
    ids.iter()
        .map(|id| {
            let found: Vec<_> = sets.iter().filter(|(_, s)| &s.id == id).collect();
            let state = match found.as_slice() {
                // Another copy may still be being read (M10 duplicates).
                _ if reading => InLibrary::Unsure(READING.into()),
                [] if unreadable.is_empty() => InLibrary::Missing,
                [] => InLibrary::Unsure(format!("Could not read {}.", unreadable.join(", "))),
                [(path, set)] => InLibrary::Found { path: path.clone(), name: set.name.clone(), digest: set.digest.clone(), audio: set.audio.clone() },
                [(_, set), ..] => InLibrary::Unsure(duplicate_refusal(found.len(), &set.name)),
            };
            (id.clone(), state)
        })
        .collect()
}

/// Resolves the one library `.dawsuset` file matching `id`, refusing while the library index is
/// still scanning, when missing, or when duplicate files hold the same id (M10).
pub fn resolve_library_set_path(library: &Path, id: &str) -> Result<PathBuf, String> {
    let (listed, _, reading) = library_listing(library);
    if reading {
        return Err(READING_TRY_AGAIN.into());
    }
    let found: Vec<_> = listed.into_iter().filter(|(_, set)| set.id == id).collect();
    match found.as_slice() {
        [] => Err("That sound set is no longer in the library.".into()),
        [(path, _)] => Ok(path.clone()),
        [(_, set), ..] => Err(duplicate_refusal(found.len(), &set.name)),
    }
}

/// Reads the current library version of `set_id` and its file SHA-256 digest, or returns why its
/// placements are frozen.
pub fn read_library_version(library: Option<&Path>, set_id: &str) -> Result<(SoundSet, String), String> {
    match look_up(library, &[set_id.to_string()]).pop().map(|(_, s)| s) {
        Some(InLibrary::Found { path, .. }) => {
            let (bytes, set) = read_set_file(&path)?;
            Ok((set, sha256_hex(&bytes)))
        }
        Some(InLibrary::Unsure(why)) => Err(why),
        _ => Err("Not in library".into()),
    }
}

/// Builds the Sound set placement dialog's view of one placement from the library index.
pub fn build_placement_view(library: Option<&Path>, placement: &SoundSetPlacement, edited: usize, sounds: usize) -> PlacementView {
    let state = look_up(library, std::slice::from_ref(&placement.set_id)).pop().map(|(_, s)| s);
    let (name, frozen, newer) = match state {
        Some(InLibrary::Found { name, digest, .. }) if digest == placement.set_digest => (Some(name), None, false),
        Some(InLibrary::Found { name, .. }) => (Some(name), Some("The library has another version of this set.".to_string()), true),
        Some(InLibrary::Unsure(why)) => (None, Some(why), false),
        _ => (None, Some("Not in library".to_string()), false),
    };
    PlacementView { id: placement.id, set_id: placement.set_id.clone(), name, edited, sounds, gain: placement.gain, frozen, newer }
}

/// Result of checking placed sound sets against the library index for open-time update prompts.
#[derive(Clone, Debug, PartialEq)]
pub enum PromptCheck {
    /// Library files are still being indexed in the background; retry on a later poll.
    StillReading,
    /// Check finished with zero or more update prompts to show.
    Ready(Vec<SetUpdatePrompt>),
}

/// Evaluates open-time update prompts (M9) for `hits`. `load_entries` is invoked lazily only after
/// the library scan has finished and at least one placed set has an unaccepted newer version, so
/// 60 Hz polling never reads snapshot JSON from disk while the library is still scanning.
pub fn compute_update_prompts(
    library: Option<&Path>,
    hits: &Hitsounds,
    accepted: Option<&BTreeMap<String, String>>,
    load_entries: impl FnOnce() -> Vec<SnapshotEntry>,
) -> PromptCheck {
    let ids = crate::links::placed_set_ids(hits);
    if ids.is_empty() {
        return PromptCheck::Ready(Vec::new());
    }
    let found = look_up(library, &ids);
    if found.iter().any(|(_, state)| matches!(state, InLibrary::Unsure(why) if why == READING)) {
        return PromptCheck::StillReading;
    }
    let mut candidates = Vec::new();
    for (id, state) in found {
        let InLibrary::Found { name, digest, audio, .. } = state else { continue };
        if accepted.is_some_and(|a| a.get(&id) == Some(&digest)) {
            continue;
        }
        let placements: Vec<_> = hits
            .placements()
            .iter()
            .filter(|p| p.set_id == id && hits.is_placement_live(p) && p.set_digest != digest && p.accepted_digest.as_deref() != Some(digest.as_str()))
            .collect();
        if !placements.is_empty() {
            candidates.push((id, name, digest, audio, placements));
        }
    }
    if candidates.is_empty() {
        return PromptCheck::Ready(Vec::new());
    }
    let entries = load_entries();
    let prompts = candidates
        .into_iter()
        .map(|(id, name, digest, audio, placements)| {
            let new_files = !entries.iter().any(|e| e.done && e.set_id == id && e.audio == audio);
            let edited_keep_files =
                if new_files { placements.iter().map(|p| p.applied.iter().filter(|a| hits.is_member_edited(p, a)).count()).sum() } else { 0 };
            SetUpdatePrompt { set_id: id, name, digest, placements: placements.len(), edited_keep_files }
        })
        .collect();
    PromptCheck::Ready(prompts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_hitsounding::sound_sets::{Kept, SetLane, SetMember, SetSource, write_dawsuset};
    use dawsu_test_support::Scratch;

    pub(crate) const SET_ID: &str = "9e7b1d18-3186-4778-9a6a-b6baef95cbe7";

    pub(crate) fn wav(frame: i16) -> Vec<u8> {
        let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0".to_vec();
        wav.extend(frame.to_le_bytes());
        wav
    }

    pub(crate) fn set_text(name: &str, frames: &[(&str, i16)]) -> String {
        let members = frames
            .iter()
            .enumerate()
            .map(|(i, (lane, frame))| SetMember {
                id: format!("aaaaaaaa-0000-4000-8000-{i:012}"),
                original_key: format!("BeatmapFile|{lane}"),
                lane: SetLane { source: SetSource::File, name: lane.to_string(), missing: false, kept: Kept::default() },
                slot: lane.trim_end_matches(".wav").to_string(),
                volume: 60,
                audio: wav(*frame),
                kept: Kept::default(),
            })
            .collect();
        write_dawsuset(&SoundSet { id: SET_ID.into(), name: name.into(), members, library_id: None, kept: Kept::default() }).unwrap()
    }

    #[test]
    fn a_library_set_file_is_read_again_only_when_its_time_or_size_changes() {
        let scratch = Scratch::new("library-cache");
        let path = scratch.path("cached.dawsuset");
        let text = set_text("Kick", &[("drum-hitnormal.wav", 1)]);
        std::fs::write(&path, &text).unwrap();
        let metadata = std::fs::metadata(&path).unwrap();
        assert_eq!(library_id(&path, &metadata).as_deref(), Some(SET_ID));
        // Same size and time, other bytes: the cached id is used, the file is not read again.
        std::fs::write(&path, "x".repeat(text.len())).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(metadata.modified().unwrap()).unwrap();
        assert_eq!(library_id(&path, &std::fs::metadata(&path).unwrap()).as_deref(), Some(SET_ID));
        std::fs::write(&path, "x").unwrap();
        assert_eq!(library_id(&path, &std::fs::metadata(&path).unwrap()), None, "a changed size reads it again");
    }

    #[test]
    fn a_library_file_name_is_the_old_apps_label_and_id() {
        let id = "1c0ffee0-0000-4000-8000-000000000001";
        for (name, file) in
            [("CON", "CON-"), ("com1", "com1-"), ("COM\u{b9}", "COM\u{b9}-"), ("Kick.", "Kick.-"), ("Kick  ", "Kick  -"), ("a/b:c*d?", "a_b_c_d_-")]
        {
            assert_eq!(set_file_name(name, id), format!("{file}{id}.dawsuset"), "{name}");
        }
        let long_a = format!("{}a", "x".repeat(80));
        let long_b = format!("{}b", "x".repeat(80));
        let other = "1c0ffee0-0000-4000-8000-000000000002";
        assert_eq!(set_file_name(&long_a, id), format!("{}-{id}.dawsuset", "x".repeat(80)), "cut to 80 characters");
        assert_ne!(set_file_name(&long_a, id), set_file_name(&long_b, other), "two sets sharing the first 80 characters get their own files");
    }

    #[test]
    fn a_file_with_no_modified_time_has_a_stamp_so_it_is_not_read_again_and_again() {
        let error = || Err(std::io::Error::other("no time"));
        assert!(stamp_of(error(), 10).is_some(), "a stamp the index can match");
        assert_eq!(stamp_of(error(), 10), stamp_of(error(), 10));
        assert_ne!(stamp_of(error(), 10), stamp_of(Ok(std::time::UNIX_EPOCH), 10));
    }

    #[test]
    fn compute_update_prompts_skips_snapshot_load_while_scanning_or_up_to_date() {
        let scratch = Scratch::new("prompt-lazy-load");
        let library = scratch.path("lib");
        let folder = library.join(LIBRARY_FOLDER);
        std::fs::create_dir_all(&folder).unwrap();
        let text = set_text("Kick", &[("drum-hitnormal.wav", 100)]);
        let set_path = folder.join("Kick.dawsuset");
        std::fs::write(&set_path, &text).unwrap();
        let current_digest = sha256_hex(text.as_bytes());

        let osu = dawsu_osu_format::OsuFile::read(
            b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n".to_vec(),
        )
        .file;
        let dawsu_hitsounding::Decompiled::Done(mut hits) = dawsu_hitsounding::decompile(&osu, &[], &|| false, &mut |_, _| {}) else {
            panic!("decompile");
        };
        let lane = dawsu_foundation::SampleIdentity::Standard {
            set: dawsu_foundation::SampleSet::Drum,
            sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Normal),
            index: dawsu_foundation::CustomIndex::new(2),
        };
        hits.place_sound_set(dawsu_hitsounding::MomentId(0), SET_ID, "old-digest", 100, &[("m1".into(), lane.clone(), 60)]);

        // First call before background index finishes: returns StillReading without calling load_entries.
        let mut calls = 0usize;
        let check = compute_update_prompts(Some(&library), &hits, None, || {
            calls += 1;
            Vec::new()
        });
        assert_eq!(check, PromptCheck::StillReading);
        assert_eq!(calls, 0, "must not read snapshot record while library scan is in flight");

        // Index the file directly so the check completes.
        index_written(&set_path, text.as_bytes());
        let mut accepted = BTreeMap::new();
        accepted.insert(SET_ID.to_string(), current_digest.clone());
        let check = compute_update_prompts(Some(&library), &hits, Some(&accepted), || {
            calls += 1;
            Vec::new()
        });
        assert_eq!(check, PromptCheck::Ready(Vec::new()));
        assert_eq!(calls, 0, "must not read snapshot record when newer digest was already accepted");

        // Without acceptance, load_entries runs exactly once and yields one prompt.
        let check = compute_update_prompts(Some(&library), &hits, None, || {
            calls += 1;
            Vec::new()
        });
        assert_eq!(calls, 1);
        let PromptCheck::Ready(prompts) = check else { panic!("expected Ready") };
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0].set_id, SET_ID);
        assert_eq!(prompts[0].digest, current_digest);
    }
}
