//! The recovery copies of stopped sessions, found by mapset.

use super::*;

/// The stopped sessions' recovery copies of a difficulty in `mapset`. A copy that can't be read
/// could belong to any mapset: it is an error that names the copy.
pub(crate) fn mapset_copies(data_root: &Path, mapset: &Path) -> Result<Vec<RecoveryCopy>, String> {
    let mut copies = read_listed_copies(listed(data_root)?)?;
    copies.retain(|copy| in_mapset(copy, mapset));
    Ok(copies)
}

/// The files of all stopped sessions' recovery copies.
fn listed(data_root: &Path) -> Result<impl Iterator<Item = PathBuf>, String> {
    let entries = crate::sweep::entries(&data_root.join("recovery"))?;
    Ok(entries.into_iter().filter(|path| path.file_name().and_then(|n| n.to_str()).is_some_and(valid_id)))
}

fn in_mapset(copy: &RecoveryCopy, mapset: &Path) -> bool {
    let same = |folder: &Path| folder == mapset || folder.canonicalize().ok().zip(mapset.canonicalize().ok()).is_some_and(|(a, b)| a == b);
    copy.source().parent().is_some_and(same)
}

/// Puts the recovery copies of a mapset away, so the start screen does not offer work that the
/// mapper dropped. One that can't be read stays: it could be of any mapset.
pub(crate) fn archive_copies(data_root: &Path, mapset: &Path) {
    let Ok(paths) = listed(data_root) else { return };
    let copies: Vec<_> = paths.filter_map(|path| read_copy(&path).ok()).filter(|copy| in_mapset(copy, mapset)).collect();
    for copy in copies {
        let _ = archive(data_root, copy.id());
    }
}

pub(crate) struct Restorable {
    pub(crate) readable: Vec<RecoveryCopy>,
    /// A copy that can't be read. It could be of any mapset.
    pub(crate) unreadable: Option<PathBuf>,
}

/// The stopped sessions' recovery copies of a difficulty in `mapset` that still fit it on disk. A
/// Save can have written the edits of one that a crash then left behind.
pub(crate) fn restorable_copies(data_root: &Path, mapset: &Path) -> Restorable {
    let mut found = Restorable { readable: Vec::new(), unreadable: None };
    let Ok(paths) = listed(data_root) else {
        found.unreadable = Some(data_root.join("recovery"));
        return found;
    };
    for path in paths {
        match read_copy(&path) {
            Ok(copy) if in_mapset(&copy, mapset) && fs::read(copy.source()).is_ok_and(|bytes| copy.verify_source(copy.source(), &bytes).is_ok()) => {
                found.readable.push(copy)
            }
            Err(_) if !fs::symlink_metadata(&path).is_err_and(|e| e.kind() == ErrorKind::NotFound) => found.unreadable = Some(path),
            _ => {}
        }
    }
    found
}

/// The part of a copy that says which one it goes on from.
#[derive(Deserialize)]
struct Before {
    #[serde(default)]
    goes_on_from: Option<String>,
}

/// Archives a copy and the ones before it that it goes on from.
pub(crate) fn archive_line(data_root: &Path, id: &str) -> Result<(), String> {
    let before = read_record::<Before>(&pending_path(data_root, id)?).ok().and_then(|copy| copy.checkpoint.goes_on_from);
    archive(data_root, id)?;
    if let Some(before) = before {
        // The mapper can have put it away on the start screen.
        let _ = archive_line(data_root, &before);
    }
    Ok(())
}

/// The newest copy of exactly this difficulty that can be restored. `None` while another dawsu!
/// window has the mapset open: the copy can be of that one.
pub(crate) fn newest_of_map(data_root: &Path, map: &Path) -> Option<RecoveryCopy> {
    let map = map.canonicalize().ok()?;
    let mapset = map.parent()?;
    let mut copies = restorable_copies(data_root, mapset).readable;
    copies.retain(|copy| copy.source() == map);
    if copies.is_empty() || crate::project_file::moved::is_open_elsewhere(data_root, mapset) {
        return None;
    }
    let bytes = fs::read(&map).ok()?;
    let (file, sha256) = (dawsu_osu_format::OsuFile::read(bytes.clone()).file, sha256_hex(&bytes));
    let ledger = crate::pending::Pending::for_mapset(data_root, mapset).ledger();
    // What a restore checks before it changes anything: a copy that it refuses would keep the map shut.
    copies.retain(|copy| {
        copy.check_name(data_root, &map, &file, &sha256).is_ok()
            && copy.verified_overwrites(mapset).is_ok()
            && crate::pending::return_to_skin::check(&map, ledger.as_ref(), &copy.checkpoint.skin_returns).is_ok()
    });
    copies.into_iter().max_by_key(RecoveryCopy::created_ms)
}

/// Reads listed copies. One removed since the listing, as a timed copy is after its successor is
/// written, is skipped; any other read failure is an error that names the copy.
pub(crate) fn read_listed_copies(paths: impl Iterator<Item = PathBuf>) -> Result<Vec<RecoveryCopy>, String> {
    let mut out = Vec::new();
    for path in paths {
        match read_copy(&path) {
            Ok(copy) => out.push(copy),
            Err(_) if fs::symlink_metadata(&path).is_err_and(|error| error.kind() == ErrorKind::NotFound) => {}
            Err(_) => return Err(format!("The recovery copy {} could not be read.", path.display())),
        }
    }
    Ok(out)
}

/// Every sample a stopped session's recovery copy of a difficulty in `mapset` plays or lists:
/// its hits, those of its last Save and its pending files. A sample file it names stays in the mapset, so restoring
/// the copy still plays it. A copy that can't be read is an error that names the copy.
pub(crate) fn copies_play(data_root: &Path, mapset: &Path) -> Result<Vec<SampleIdentity>, String> {
    Ok(mapset_copies(data_root, mapset)?.iter().flat_map(samples_of).collect())
}

fn samples_of(copy: &RecoveryCopy) -> Vec<SampleIdentity> {
    let data = &copy.checkpoint;
    let saved = data.last_save.iter().flat_map(|save| {
        save.hits
            .samples()
            .chain(save.projected.iter().flat_map(WorkingHits::samples))
            .chain(save.drawn.iter().flat_map(WorkingHits::samples))
            .chain(save.mixed.iter().flat_map(|m| m.hits.iter().map(|s| &s.0)))
    });
    let mut out: Vec<_> = data.working.hits.samples().chain(saved).cloned().collect();
    let saved_hits = data.last_save.iter().flat_map(|s| std::iter::once(&s.hits).chain(&s.drawn).chain(&s.projected));
    for hits in std::iter::once(&data.working.hits).chain(saved_hits) {
        if let Some(SavedRules(rules)) = &hits.choke_rules {
            out.extend(rules.keys().cloned().map(SampleIdentity::File));
            out.extend(rules.values().flat_map(|r| r.triggers.iter().cloned()));
        }
    }
    out.extend(data.pending.iter().map(|file| SampleIdentity::File(file.name.clone())));
    out
}

/// The difficulty and the samples of each recovery copy in `mapset`, leaving out the difficulties to
/// `skip`. A copy that can't be read is an error, unless it still says that it is of another mapset.
pub(crate) fn copies_of_others(data_root: &Path, mapset: &Path, skip: &dyn Fn(&Path) -> bool) -> Result<Vec<(String, Vec<SampleIdentity>)>, String> {
    let mut copies = Vec::new();
    for path in listed(data_root)? {
        match read_listed_copies(std::iter::once(path.clone())) {
            Ok(copy) => copies.extend(copy),
            Err(error) if !is_of_another(&path, mapset) => return Err(error),
            Err(_) => {}
        }
    }
    let others = copies.iter().filter(|copy| in_mapset(copy, mapset) && !skip(copy.source()));
    Ok(others.map(|copy| (copy.source().file_name().unwrap_or_default().to_string_lossy().into_owned(), samples_of(copy))).collect())
}

/// Whether a damaged copy is whole enough to name its difficulty, and that one is still there in
/// another folder. A difficulty that is gone can have moved into `mapset`.
fn is_of_another(path: &Path, mapset: &Path) -> bool {
    let Ok(record) = read_record::<SourceOnly>(path) else { return false };
    let source = record.checkpoint.source;
    let (Ok(file), Ok(mapset)) = (source.canonicalize(), mapset.canonicalize()) else { return false };
    source.is_absolute() && file.is_file() && file.parent().is_some_and(|folder| folder != mapset)
}
