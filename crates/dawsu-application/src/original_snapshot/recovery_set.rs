use super::*;
use crate::{export::last_export, export_manifest, pending};
use std::fs;

pub(super) fn directory(path: &Path) -> Result<(), String> {
    let m = fs::symlink_metadata(path).map_err(err)?;
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(&m) & 1024 != 0 {
        return Err(format!("Unsafe directory {}", path.display()));
    }
    if !m.is_dir() {
        return Err(format!("Not a directory {}", path.display()));
    }
    Ok(())
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Expected {
    backup: PathBuf,
    metadata_hash: String,
    records: [Option<String>; 2],
    pub(super) maps: BTreeMap<String, Option<String>>,
}
pub(super) fn regular(path: &Path) -> Result<(), String> {
    let m = fs::symlink_metadata(path).map_err(err)?;
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(&m) & 1024 != 0 {
        return Err(format!("Unsafe reparse point {}", path.display()));
    }
    if !m.is_file() {
        return Err(format!("Not a regular file: {}", path.display()));
    }
    Ok(())
}
pub(crate) fn optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err(e)),
        Ok(_) => {
            regular(path)?;
            fs::read(path).map(Some).map_err(err)
        }
    }
}
fn child(root: &Path, name: &str) -> Result<PathBuf, String> {
    if name.contains(['/', '\\', ':']) || name.ends_with(['.', ' ']) || name.is_empty() {
        return Err(format!("Unsafe backup name {name}"));
    }
    Ok(root.join(name))
}
/// A sound of dawsu! in the mapset. The records have its name in small letters, the folder may have `Kick.wav`.
fn sample(folder: &Path, name: &str) -> Result<PathBuf, String> {
    child(folder, name).map(|_| crate::path_on_disk(folder, name))
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Inventory {
    maps: BTreeMap<String, String>,
    samples: BTreeMap<String, String>,
    records: [Option<String>; 2],
    // Older inventories did not capture created.json. Distinguish those from
    // a known absent file so Undo can remove tracking first written after Revert.
    #[serde(default)]
    created: Option<Created>,
    /// The records of the last Export per difficulty, by file name. Revert takes them out of use: the
    /// original hits are no changes of the mapper.
    #[serde(default)]
    last_exports: BTreeMap<String, String>,
    pub(super) active: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Created {
    hash: Option<String>,
}
pub(super) fn copy(path: &Path, bytes: &[u8]) -> Result<String, String> {
    safe_write::create(path, bytes).map_err(err)?;
    if optional(path)?.as_deref() != Some(bytes) {
        return Err(format!("Failed to verify {}", path.display()));
    }
    Ok(sha256_hex(bytes))
}
fn verified(path: &Path, hash: &str) -> Result<Vec<u8>, String> {
    let bytes = optional(path)?.ok_or_else(|| format!("Missing {}", path.display()))?;
    if sha256_hex(&bytes) != hash {
        return Err(format!("Changed or damaged file {}", path.display()));
    }
    Ok(bytes)
}
fn claims(records: &[Option<Vec<u8>>; 2]) -> Result<BTreeMap<String, String>, String> {
    let mut names = BTreeMap::new();
    if let Some(bytes) = &records[0] {
        let manifest: export_manifest::ExportOwnershipManifest = serde_json::from_slice(bytes).map_err(err)?;
        for (name, hash) in manifest.owned_samples {
            if names.insert(name.to_ascii_lowercase(), hash.clone()).is_some_and(|old| old != hash) {
                return Err(format!("Conflicting ownership for {name}"));
            }
        }
    }
    if let Some(bytes) = &records[1] {
        for entry in pending::Ledger::decode(bytes)? {
            let key = entry.name.to_ascii_lowercase();
            if names.insert(key, entry.sha256.clone()).is_some_and(|h| h != entry.sha256) {
                return Err(format!("Conflicting ownership for {}", entry.name));
            }
        }
    }
    Ok(names)
}
#[cfg(test)]
thread_local! {pub(super) static FAIL_AFTER:std::cell::Cell<Option<usize>>=const{std::cell::Cell::new(None)};}
#[cfg(test)]
thread_local! {
    /// As a crash after this many files: nothing is put back, and the marker stays.
    pub(crate) static STOP_AFTER: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}
pub(crate) type Change = (PathBuf, Option<Vec<u8>>, Option<Vec<u8>>);
/// What a file has now, and what it gets.
type OldAndNew = (Option<Vec<u8>>, Option<Vec<u8>>);
fn replace(path: &Path, expected: &Option<Vec<u8>>, next: &Option<Vec<u8>>) -> Result<(), String> {
    if optional(path)? != *expected {
        return Err(format!("Changed during restore: {}", path.display()));
    }
    match next {
        Some(b) if expected.is_none() => safe_write::create(path, b).map_err(err)?,
        Some(b) => safe_write::write_new(path, b).map_err(err)?,
        None if expected.is_some() => fs::remove_file(path).map_err(err)?,
        None => (),
    }
    Ok(())
}
pub(super) fn apply(data: &Path, folder: &Path, backup: &Path, changes: Vec<Change>) -> Result<(), String> {
    let marker = data.join("mapset-locks").join(canonical_mapset_key(folder)).with_extension("journal");
    let mut staged = Vec::new();
    for (n, (path, old, new)) in changes.iter().enumerate() {
        if optional(path)? != *old {
            return Err(format!("Changed before restore: {}", path.display()));
        }
        let hash = old.as_ref().map(|b| copy(&backup.join(format!("prior-{n}")), b)).transpose()?;
        staged.push((path, hash, new.as_deref().map(sha256_hex)));
    }
    copy(&marker, &serde_json::to_vec(&(backup, staged)).map_err(err)?)?;
    let mut done = 0;
    let result = (|| {
        for (path, old, new) in &changes {
            #[cfg(test)]
            if FAIL_AFTER.get() == Some(done) || STOP_AFTER.get() == Some(done) {
                return Err("Injected replacement failure".into());
            }
            replace(path, old, new)?;
            done += 1;
        }
        for (path, _, new) in &changes {
            if optional(path)? != *new {
                return Err(format!("Verification failed: {}", path.display()));
            }
        }
        Ok(())
    })();
    #[cfg(test)]
    if STOP_AFTER.get().is_some() {
        return Err("Stopped".into());
    }
    if let Err(cause) = &result {
        for (path, old, new) in changes[..done].iter().rev() {
            replace(path, new, old)
                .map_err(|detail| format!("{cause}. Disk changes may remain ({detail}). Recovery required: {}", dawsu_foundation::display_path(&marker)))?;
        }
    }
    // The files are as they should be: a marker that another program holds waits for the next look.
    let _ = safe_write::remove_waiting(&marker);
    result
}
type MapChange = (String, Vec<u8>, Option<Vec<u8>>);

// Resolve references together so storyboard variables see the restored difficulties.
fn projected_uses(folder: &Path, plan: &[MapChange], removed: &[String], restored: &BTreeSet<String>) -> Result<(BTreeSet<String>, BTreeSet<u32>), String> {
    let mut files = pending::listing(folder, &pending::Pending::default())?;
    files.retain(|name| !plan.iter().any(|(n, _, _)| n.eq_ignore_ascii_case(name)) && !removed.iter().any(|n| n.eq_ignore_ascii_case(name)));
    let mut read = crate::layers::read_beatmap_files(folder, &files)?;
    read.extend(plan.iter().map(|(name, bytes, _)| (name.clone(), OsuFile::read(bytes.clone()))));
    let (_, mut used) = crate::layers::reservations_in(read.iter().map(|(name, file)| (name.as_str(), file)))?;
    let present: BTreeSet<_> = files.iter().map(|n| n.to_ascii_lowercase()).collect();
    files.extend(restored.difference(&present).cloned());
    let mut other_modes = Vec::new();
    for (name, file) in &read {
        if !Path::new(name).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu")) {
            continue;
        }
        let mode = file.file.general("Mode").and_then(|mode| mode.trim().parse::<i32>().ok()).unwrap_or(0);
        if matches!(mode, 0 | 2) {
            used.extend(pending::played_names(&file.file, &files).into_iter().map(|n| n.to_ascii_lowercase()));
        } else {
            other_modes.push((name.as_str(), file));
        }
    }
    let (indexes, _) = crate::layers::reservations_in(other_modes)?;
    Ok((used, indexes))
}

pub(super) struct Restore<'a> {
    pub data: &'a Path,
    pub folder: &'a Path,
    pub source: &'a Path,
    pub backup: &'a Path,
    pub current: &'a [(String, Vec<u8>)],
    pub reverting: bool,
    pub active: Option<String>,
}
impl Restore<'_> {
    pub fn run(self, plan: Vec<MapChange>, remove: &[String]) -> Result<usize, String> {
        let Self { data, folder, source, backup, current, reverting, active } = self;
        let canonical = folder.canonicalize().map_err(err)?;
        let ledger = pending::Pending::for_mapset(data, &canonical).ledger().unwrap();
        ledger.scoped(|pending_path| {
            let paths = [export_manifest::manifest_path(data, folder), pending_path.to_owned()];
            let records = [optional(&paths[0])?, optional(&paths[1])?];
            let owned = claims(&records)?;
            let mut changes = Vec::new();
            let history = snapshot_dir(data, folder).join("after-revert.json");
            let prior = optional(&history)?;
            let created = snapshot_dir(data, folder).join("created.json");
            let stamps = records.each_ref().map(|b| b.as_deref().map(sha256_hex));
            let mut state = Expected { backup: backup.to_owned(), records: stamps.clone(), ..Default::default() };
            let mut extra_maps = Vec::new();
            if !reverting && let Some(b) = &prior {
                let expected: Expected = serde_json::from_slice(b).map_err(err)?;
                if expected.backup != source || sha256_hex(&fs::read(source.join(PRE_REVERT_META_FILE)).map_err(err)?) != expected.metadata_hash {
                    return Err("Backup changed or is incomplete.".into());
                }
                if expected.records != stamps {
                    return Err("Ownership changed outside dawsu!. Check the backup before restoring.".into());
                }
                for (name, hash) in expected.maps {
                    if hash.is_some() && !plan.iter().any(|(n, _, _)| n.eq_ignore_ascii_case(&name)) {
                        extra_maps.push(name.clone());
                    }
                    let actual = find_matching_name(current.iter().map(|(n, _)| n.as_str()), &name).unwrap_or(&name);
                    if optional(&child(folder, actual)?)?.as_deref().map(sha256_hex) != hash {
                        return Err(format!("Difficulty changed outside dawsu!: {name}"));
                    }
                }
            }
            let mut inventory = Inventory { active, ..Default::default() };
            let mut last_exports: BTreeMap<PathBuf, OldAndNew> = BTreeMap::new();
            for path in last_export::all(data, folder)? {
                last_exports.insert(path.clone(), (optional(&path)?, None));
            }
            for (name, bytes) in current {
                inventory.maps.insert(name.clone(), copy(&backup.join(name), bytes)?);
            }
            if reverting {
                inventory.created = Some(Created { hash: optional(&created)?.map(|b| copy(&backup.join("created.json"), &b)).transpose()? });
                fs::create_dir(backup.join("samples")).map_err(err)?;
                for (name, hash) in owned {
                    if !Path::new(&name).extension().is_some_and(|ext| ["wav", "ogg", "mp3"].iter().any(|e| ext.eq_ignore_ascii_case(e))) {
                        return Err("Invalid owned sample extension".into());
                    }
                    let bytes = verified(&sample(folder, &name)?, &hash)?;
                    inventory.samples.insert(name.clone(), copy(&child(&backup.join("samples"), &name)?, &bytes)?);
                }
                fs::create_dir(backup.join("last-exports")).map_err(err)?;
                for (path, (bytes, _)) in &last_exports {
                    if let (Some(name), Some(bytes)) = (path.file_name().and_then(|name| name.to_str()), bytes) {
                        inventory.last_exports.insert(name.into(), copy(&backup.join("last-exports").join(name), bytes)?);
                    }
                }
                for (i, b) in records.iter().enumerate() {
                    if let Some(bytes) = b {
                        inventory.records[i] = Some(copy(&backup.join(format!("ledger-{i}")), bytes)?);
                    }
                }
            } else {
                let meta: PreRevertMeta = serde_json::from_slice(&fs::read(source.join(PRE_REVERT_META_FILE)).map_err(err)?).map_err(err)?;
                if let Some(saved) = meta.inventory {
                    if prior.is_none() {
                        return Err("Missing post-revert history.".into());
                    }
                    directory(&source.join("samples"))?;
                    if saved.maps.len() != plan.len() {
                        return Err("Incomplete map backup".into());
                    }
                    for (name, b, _) in &plan {
                        if find_entry(&saved.maps, name) != Some(&sha256_hex(b)) {
                            return Err(format!("Damaged map backup: {name}"));
                        }
                    }
                    if let Some(tracking) = saved.created {
                        let old = optional(&created)?;
                        let new = tracking.hash.map(|hash| verified(&source.join("created.json"), &hash)).transpose()?;
                        changes.push((created, old, new));
                    }
                    let saved_names: BTreeSet<_> = saved.samples.keys().map(|n| n.to_ascii_lowercase()).collect();
                    if saved_names.len() != saved.samples.len() {
                        return Err("Ambiguous sample names in backup".into());
                    }
                    let extra = owned.iter().filter(|(name, _)| !saved_names.contains(*name)).collect::<Vec<_>>();
                    if !extra.is_empty() {
                        let (used, indexes) = projected_uses(folder, &plan, &extra_maps, &saved_names)?;
                        for (name, hash) in extra {
                            if !Path::new(name).extension().is_some_and(|ext| ["wav", "ogg", "mp3"].iter().any(|e| ext.eq_ignore_ascii_case(e))) {
                                return Err("Invalid owned sample extension".into());
                            }
                            let indexed = matches!(dawsu_hitsounding::rules::read_sample_file_name(name),
                                Some(dawsu_foundation::SampleIdentity::Standard { index, .. }) if indexes.contains(&index.get()));
                            if used.contains(name) || indexed {
                                continue;
                            }
                            let path = sample(folder, name)?;
                            if let Some(b) = optional(&path)? {
                                if sha256_hex(&b) != *hash {
                                    return Err(format!("External sample change: {name}"));
                                }
                                changes.push((path, Some(b), None));
                            }
                        }
                    }
                    for (name, hash) in saved.samples {
                        let dest = sample(folder, &name)?;
                        let bytes = verified(&child(&source.join("samples"), &name)?, &hash)?;
                        let old = optional(&dest)?;
                        if let Some(b) = &old
                            && b != &bytes
                            && owned.get(&name.to_ascii_lowercase()) != Some(&sha256_hex(b))
                        {
                            return Err(format!("External sample change: {name}"));
                        }
                        changes.push((dest, old, Some(bytes)));
                    }
                    let exports = last_export::folder(data, folder);
                    if !saved.last_exports.is_empty() {
                        fs::create_dir_all(&exports).map_err(err)?;
                    }
                    for (name, hash) in saved.last_exports {
                        let bytes = verified(&child(&source.join("last-exports"), &name)?, &hash)?;
                        last_exports.entry(child(&exports, &name)?).or_default().1 = Some(bytes);
                    }
                    for (i, h) in saved.records.iter().enumerate() {
                        let new = h.as_ref().map(|hash| verified(&source.join(format!("ledger-{i}")), hash)).transpose()?;
                        changes.push((paths[i].clone(), records[i].clone(), new));
                    }
                }
            }
            changes.extend(last_exports.into_iter().map(|(path, (old, new))| (path, old, new)));
            let count = plan.len();
            let first = snapshot_dir(data, folder);
            let notes: Option<SnapshotMeta> = fs::read(first.join(META_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok());
            let copies = osu_entries(&first).unwrap_or_default();
            for (name, mut b, old) in plan {
                if let Some(current) = &old {
                    // The ids at the first opening: noted then, and in the copy made then.
                    let noted = notes.as_ref().and_then(|meta| find_entry(&meta.files, &name)).cloned();
                    let copy = || copies.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name)).and_then(|(_, path)| fs::read(path).ok());
                    let ids = noted.or_else(|| copy().map(|b| read_beatmap_ids(&b))).unwrap_or_default();
                    b = with_uploaded_ids(b, current, &ids)?;
                }
                state.maps.insert(name.clone(), Some(sha256_hex(&b)));
                changes.push((child(folder, &name)?, old, Some(b)));
            }
            for name in remove.iter().chain(&extra_maps) {
                let old = current.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).ok_or("Difficulty changed")?;
                state.maps.insert(name.clone(), None);
                changes.push((child(folder, &old.0)?, Some(old.1.clone()), None));
            }
            if reverting {
                let meta = PreRevertMeta { mapset_key: canonical_mapset_key(folder), created_unix_ms: now_unix_ms() as u64, inventory: Some(inventory) };
                let metadata = serde_json::to_vec(&meta).map_err(err)?;
                state.metadata_hash = sha256_hex(&metadata);
                changes.push((history, prior, Some(serde_json::to_vec(&state).map_err(err)?)));
                changes.push((backup.join(PRE_REVERT_META_FILE), None, Some(metadata)));
            } else {
                changes.push((history, prior, None));
                changes.push((source.join("undone"), None, Some(Vec::new())));
            }
            apply(data, folder, backup, changes)?;
            Ok(count)
        })
    }
}

/// The notes for Undo revert, `bytes`, once the difficulty `name` is deleted. `manifest` is the change
/// of the list of exported sounds that goes with it. A list that was not as noted before stays so.
pub(super) fn note_deleted(bytes: &[u8], name: &str, manifest: Option<&Change>) -> Result<Vec<u8>, String> {
    let mut state: Expected = serde_json::from_slice(bytes).map_err(err)?;
    state.maps.retain(|n, _| !n.eq_ignore_ascii_case(name));
    state.maps.insert(name.to_owned(), None);
    if let Some((_, before, after)) = manifest
        && state.records[0] == before.as_deref().map(sha256_hex)
    {
        state.records[0] = after.as_deref().map(sha256_hex);
    }
    serde_json::to_vec(&state).map_err(err)
}

pub(crate) fn update_records(data: &Path, folder: &Path) -> Result<(), String> {
    let history = snapshot_dir(data, folder).join("after-revert.json");
    let Some(b) = optional(&history)? else { return Ok(()) };
    let mut state: Expected = serde_json::from_slice(&b).map_err(err)?;
    let ledger = pending::Pending::for_mapset(data, &folder.canonicalize().map_err(err)?).ledger().unwrap();
    let direct = optional(&export_manifest::manifest_path(data, folder))?;
    state.records = [direct.as_deref().map(sha256_hex), ledger.scoped(|p| Ok(optional(p)?.as_deref().map(sha256_hex)))?];
    safe_write::write_new(&history, &serde_json::to_vec(&state).map_err(err)?).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    #[test]
    fn injected_failure_rolls_back_and_releases_the_transaction() {
        let scratch = Scratch::new("restore-interrupted");
        let folder = scratch.path("maps");
        let data = scratch.path("data");
        let backup = scratch.path("backup");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&backup).unwrap();
        let guard = lock(&data, &folder).unwrap();
        let map = folder.join("old.osu");
        fs::write(&map, b"old").unwrap();
        let changes = vec![(map.clone(), Some(b"old".to_vec()), Some(b"new".to_vec())), (folder.join("new.osu"), None, Some(vec![1]))];
        FAIL_AFTER.set(Some(1));
        assert!(apply(&data, &folder, &backup, changes).unwrap_err().contains("Injected"));
        FAIL_AFTER.set(None);
        assert_eq!(fs::read(map).unwrap(), b"old");
        assert!(!folder.join("new.osu").exists());
        drop(guard);
        assert!(lock(&data, &folder).is_ok());
    }

    #[test]
    fn undo_only_removes_unreferenced_owned_files() {
        let scratch = Scratch::new("undo-reservations");
        let data = scratch.path("data");
        let folder = scratch.path("maps");
        fs::create_dir_all(&folder).unwrap();
        let folder = folder.canonicalize().unwrap();
        let map = folder.join("main.osu");
        let event = |name: &str| format!("osu file format v14\n[Events]\nSample,1000,0,\"{name}\",80\n");
        fs::write(&map, event("gone.wav")).unwrap();
        capture_once(&data, &folder).unwrap();
        fs::write(&map, event("restored.wav")).unwrap();
        restore(&data, &folder).unwrap();
        fs::write(folder.join("sibling.osu"), b"osu file format v14\n[General]\nMode:1\n[TimingPoints]\n0,500,4,1,2,100,1,0\n").unwrap();
        fs::write(folder.join("story.osb"), event("story.wav")).unwrap();
        let extra = folder.join("created.osu");
        fs::write(&extra, event("extra.wav")).unwrap();
        record_map(&data, &extra, true).unwrap();
        let mut manifest = crate::ExportOwnershipManifest::default();
        for name in ["gone.wav", "extra.wav", "Kick.wav", "restored.wav", "story.wav", "normal-hitclap2.wav", "normal-hitclap3.wav"] {
            fs::write(folder.join(name), name).unwrap();
            manifest.owned_samples.insert(name.into(), sha256_hex(name.as_bytes()));
        }
        export_manifest::save_manifest(&data, &folder, &manifest).unwrap();
        update_records(&data, &folder).unwrap();
        fs::write(folder.join("broken.osu"), b"[TimingPoints]\nbad\n").unwrap();
        assert!(undo_revert(&data, &folder).is_err());
        assert!(extra.exists() && folder.join("gone.wav").exists());
        fs::remove_file(folder.join("broken.osu")).unwrap();
        undo_revert(&data, &folder).unwrap();
        assert!(!extra.exists());
        for name in ["restored.wav", "story.wav", "normal-hitclap2.wav"] {
            assert_eq!(fs::read(folder.join(name)).unwrap(), name.as_bytes());
        }
        for name in ["gone.wav", "extra.wav", "Kick.wav", "normal-hitclap3.wav"] {
            assert!(!folder.join(name).exists(), "{name}");
        }
        assert!(!snapshot_dir(&data, &folder).join("created.json").exists());
    }

    #[test]
    fn legacy_maps_only_undo_is_consumed_without_erasing_created_tracking() {
        let scratch = Scratch::new("undo-legacy");
        let data = scratch.path("data");
        let folder = scratch.path("maps");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("main.osu");
        fs::write(&path, b"original").unwrap();
        capture_once(&data, &folder).unwrap();
        let backup = data.join("backups/pre-revert-1");
        fs::create_dir_all(&backup).unwrap();
        fs::write(backup.join("main.osu"), b"edited").unwrap();
        let meta = serde_json::json!({"mapsetKey":canonical_mapset_key(&folder),"createdUnixMs":1});
        fs::write(backup.join(PRE_REVERT_META_FILE), meta.to_string()).unwrap();
        let extra = folder.join("created.osu");
        fs::write(&extra, b"created").unwrap();
        record_map(&data, &extra, true).unwrap();
        assert_eq!(undo_legacy(&data, &folder), Some(true));
        undo_revert(&data, &folder).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"edited");
        assert_eq!(preview(&data, &folder).unwrap().set_aside, ["created.osu"]);
        assert_eq!(undo_legacy(&data, &folder), None);
    }

    #[test]
    fn ownership_aliases_must_agree() {
        let mut manifest = crate::ExportOwnershipManifest::default();
        manifest.owned_samples.insert("mix.wav".into(), sha256_hex(b"one"));
        manifest.owned_samples.insert("MIX.WAV".into(), sha256_hex(b"two"));
        assert!(claims(&[Some(serde_json::to_vec(&manifest).unwrap()), None]).is_err());
    }
}
