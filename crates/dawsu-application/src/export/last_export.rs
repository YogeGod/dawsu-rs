//! What the last Export wrote into each difficulty, and which hits in it are the mapper's own, so the
//! next Export can tell what the mapper changed since ([`dawsu_hitsounding::copy::own_changes`]).
//!
//! One file per difficulty under `<data_root>/export-manifests/`: a line of JSON, then the exact bytes
//! of the difficulty. A record that is missing, damaged or from a newer version counts as "no Export
//! yet", never as an error.

use crate::ExportOptions;
use crate::original_snapshot::recovery_set::optional;
use crate::output::{SkippedTarget, difficulty_label};
use crate::project::path_digest;
use dawsu_foundation::{digest::sha256_hex, safe_write};
use dawsu_hitsounding::copy::own_changes::{OwnChanges, Parts, Since};
use dawsu_osu_format::OsuFile;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Header {
    version: u32,
    /// Of the bytes after this line.
    sha256: String,
    /// The mapper's own changes: object number, slider part, and which sounds.
    yours: Vec<(usize, usize, u8)>,
}

/// The records of one mapset.
pub(crate) fn folder(data: &Path, mapset: &Path) -> PathBuf {
    folder_as_is(data, &mapset.canonicalize().unwrap_or_else(|_| mapset.to_path_buf()))
}

/// [`folder`] of a mapset whose folder is canonical, or gone.
pub(crate) fn folder_as_is(data: &Path, mapset: &Path) -> PathBuf {
    data.join("export-manifests").join(format!("last-{}", path_digest(mapset)))
}

/// The record of one difficulty. Windows and osu! ignore case in file names, so it does too.
pub(crate) fn path(data: &Path, difficulty: &Path) -> Result<PathBuf, String> {
    Ok(folder(data, difficulty.parent().ok_or("Missing mapset folder")?).join(record_name(difficulty)?))
}

/// [`path`] of a difficulty whose folder is canonical, or gone.
pub(crate) fn path_as_is(data: &Path, difficulty: &Path) -> Result<PathBuf, String> {
    Ok(folder_as_is(data, difficulty.parent().ok_or("Missing mapset folder")?).join(record_name(difficulty)?))
}

fn record_name(difficulty: &Path) -> Result<String, String> {
    let name = difficulty.file_name().ok_or("Missing difficulty name")?.to_string_lossy().to_lowercase();
    Ok(format!("{}.last", &sha256_hex(name.as_bytes())[..32]))
}

/// Every record of a mapset.
pub(crate) fn all(data: &Path, mapset: &Path) -> Result<Vec<PathBuf>, String> {
    all_in(&folder(data, mapset))
}

pub(crate) fn all_in(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut records = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|extension| extension == "last") {
            records.push(path);
        }
    }
    records.sort();
    Ok(records)
}

pub(crate) fn encode(written: &[u8], own: &OwnChanges) -> Result<Vec<u8>, String> {
    let yours = own.entries().map(|((object, node), parts)| (object, node, parts.bits())).collect();
    let mut bytes = serde_json::to_vec(&Header { version: VERSION, sha256: sha256_hex(written), yours }).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    bytes.extend_from_slice(written);
    Ok(bytes)
}

fn split(record: &[u8]) -> Option<(Header, &[u8])> {
    let end = record.iter().position(|byte| *byte == b'\n')?;
    Some((serde_json::from_slice(&record[..end]).ok()?, &record[end + 1..]))
}

pub(crate) fn decode(record: &[u8]) -> Option<(OsuFile, OwnChanges)> {
    let (header, written) = split(record)?;
    if header.version != VERSION || header.sha256 != sha256_hex(written) {
        return None;
    }
    let yours = header.yours.into_iter().map(|(object, node, bits)| Some(((object, node), Parts::from_bits(bits)?)));
    Some((OsuFile::read(written.to_vec()).file, OwnChanges::from_entries(yours.collect::<Option<Vec<_>>>()?)))
}

/// The difficulty as Export wrote it.
pub(crate) fn written(record: &[u8]) -> Option<OsuFile> {
    decode(record).map(|(file, _)| file)
}

/// Reads a record from a project file and writes it out again, or says why it cannot be used.
pub(crate) fn checked(record: &[u8]) -> Result<Vec<u8>, String> {
    let (header, written) = split(record).ok_or("The record of the last Export is damaged.")?;
    if header.version > VERSION {
        return Err(format!("Unsupported version {}.", header.version));
    }
    let (_, own) = decode(record).ok_or("The record of the last Export is damaged.")?;
    encode(written, &own)
}

pub(crate) fn save(data: &Path, difficulty: &Path, record: &[u8]) -> Result<(), String> {
    let path = path(data, difficulty)?;
    fs::create_dir_all(path.parent().ok_or("Missing record folder")?).map_err(|e| format!("Could not create the folder for Export's records: {e}"))?;
    safe_write::write_new(&path, record).map_err(|e| format!("Could not save Export's record: {e}"))
}

/// Whether the record of `difficulty` already is `record`.
pub(crate) fn is_current(data: &Path, difficulty: &Path, record: &[u8]) -> bool {
    path(data, difficulty).and_then(|path| optional(&path)).is_ok_and(|saved| saved.as_deref() == Some(record))
}

/// The mapper's own hitsounds in the targets of an Export.
pub(super) struct Own {
    /// In the order of the targets.
    pub(super) changes: Vec<OwnChanges>,
    /// The targets no Export is known for, and how many of their objects have hitsounds of their own.
    pub(super) unknown: Vec<(PathBuf, usize)>,
    /// The targets that `options.own.skip_unknown` took out.
    pub(super) skipped: Vec<SkippedTarget>,
    /// Export of a cycle range: what the record of each target says about the rest of the song.
    pub(super) outside: Vec<(PathBuf, Outside)>,
}

/// The mapper's own hitsounds outside the cycle range that Export writes.
pub(super) enum Outside {
    /// They stay in the record.
    Known(OwnChanges),
    /// No Export is known for the rest of the song, so this one writes no record that says there is.
    Unknown,
}

/// Reads what the mapper changed in each target since the last Export into it, and applies the
/// choices in `options.own`.
pub(super) fn read(data: &Path, options: &mut ExportOptions, folder_files: &[String], cancel: &dyn Fn() -> bool) -> Result<Own, String> {
    let mut own = Own { changes: Vec::new(), unknown: Vec::new(), skipped: Vec::new(), outside: Vec::new() };
    let mut targets = Vec::new();
    for target in std::mem::take(&mut options.targets) {
        if cancel() {
            return Err("Export preview cancelled.".into());
        }
        // Copy refuses a target it cannot read and says why.
        let Ok(bytes) = fs::read(&target) else {
            targets.push(target);
            own.changes.push(OwnChanges::default());
            continue;
        };
        let now = OsuFile::read(bytes).file;
        let path = target.canonicalize().unwrap_or_else(|_| target.clone());
        let since = match optional(&self::path(data, &path)?)?.as_deref().and_then(decode) {
            Some((last, carried)) => OwnChanges::since(&last, &carried, &now, folder_files, cancel),
            // Without a record it is as if every object were another one.
            None => Since::OtherObjects,
        };
        // The choices and the counts are about the hits this Export can write.
        let in_range = |changes: OwnChanges| match options.copy.range {
            Some(range) => changes.split_range(&now, range),
            None => (changes, OwnChanges::default()),
        };
        let mut outside = Outside::Unknown;
        let mut changes = match since {
            Since::Changes(changes) => {
                let (inside, rest) = in_range(changes);
                outside = Outside::Known(rest);
                inside
            }
            Since::NotRead => OwnChanges::default(),
            Since::OtherObjects => {
                let (all, _) = in_range(OwnChanges::all_hitsounds(&now, folder_files, cancel));
                if !all.is_empty() && options.own.skip_unknown {
                    let reason = "It has hitsounds of its own.".into();
                    own.skipped.push(SkippedTarget { name: difficulty_label(&now, &path), path, reason, unknown: true });
                    continue;
                }
                if !all.is_empty() {
                    own.unknown.push((path.clone(), all.objects()));
                }
                if options.own.keep_all.contains(&target) { all } else { OwnChanges::default() }
            }
        };
        if options.own.drop_all.contains(&target) {
            changes = OwnChanges::default();
        }
        if let Some(keys) = options.own.drop.get(&target) {
            changes.forget(&now, keys);
        }
        if options.copy.range.is_some() {
            own.outside.push((path, outside));
        }
        targets.push(target);
        own.changes.push(changes);
    }
    options.targets = targets;
    // From here on it says whether a difficulty was left out.
    options.own.skip_unknown = !own.skipped.is_empty();
    Ok(own)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WRITTEN: &[u8] = b"osu file format v14\r\n[HitObjects]\r\n1,2,3,1,8,0:0:0:0:\r\n";

    fn own() -> OwnChanges {
        OwnChanges::from_entries([((12, 0), Parts::CLAP), ((40, 1), Parts::VOLUME)])
    }

    #[test]
    fn a_record_reads_back_as_it_was_written() {
        let record = encode(WRITTEN, &own()).unwrap();
        let (file, changes) = decode(&record).unwrap();
        assert_eq!(file.to_bytes(), WRITTEN);
        assert_eq!(changes, own());
        assert_eq!(checked(&record).unwrap(), record);
    }

    #[test]
    fn a_damaged_or_newer_record_counts_as_none() {
        let record = encode(WRITTEN, &own()).unwrap();
        for at in [record.len() - 5, 12] {
            let mut damaged = record.clone();
            damaged[at] ^= 1;
            assert!(decode(&damaged).is_none(), "byte {at}");
        }
        assert!(decode(&record[..record.len() - 1]).is_none(), "cut off");
        assert!(decode(b"").is_none());
        let text = String::from_utf8(record).unwrap();
        assert!(decode(text.replacen("\"version\":1", "\"version\":2", 1).as_bytes()).is_none(), "newer");
        assert!(checked(text.replacen("\"version\":1", "\"version\":2", 1).as_bytes()).unwrap_err().contains("Unsupported version"));
        assert!(decode(text.replacen("[12,0,8]", "[12,0,128]", 1).as_bytes()).is_none(), "a part this version does not know");
    }

    #[test]
    fn records_belong_to_a_mapset_and_a_name_without_case() {
        let (data, a, b) = (Path::new("data"), Path::new("maps/a"), Path::new("maps/b"));
        let record = |mapset: &Path, name: &str| path(data, &mapset.join(name)).unwrap();
        assert_eq!(record(a, "X [Hard].osu"), record(a, "x [hard].OSU"));
        assert_ne!(record(a, "X [Hard].osu"), record(a, "X [Easy].osu"));
        assert_ne!(record(a, "X [Hard].osu"), record(b, "X [Hard].osu"));
    }
}
