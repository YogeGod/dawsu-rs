use super::*;
use crate::{export_manifest, pending};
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
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Inventory {
    maps: BTreeMap<String, String>,
    samples: BTreeMap<String, String>,
    records: [Option<String>; 2],
    pub(super) active: Option<String>,
}
fn copy(path: &Path, bytes: &[u8]) -> Result<String, String> {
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
        names = manifest.owned_samples;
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
thread_local! {static FAIL_AFTER:std::cell::Cell<Option<usize>>=const{std::cell::Cell::new(None)};}
type Change = (PathBuf, Option<Vec<u8>>, Option<Vec<u8>>);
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
            if FAIL_AFTER.get() == Some(done) {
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
    if result.is_err() {
        for (path, old, new) in changes[..done].iter().rev() {
            replace(path, new, old)?;
        }
    }
    fs::remove_file(marker).map_err(err)?;
    result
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
    pub fn run(self, plan: Vec<(String, Vec<u8>, Option<Vec<u8>>)>, remove: &[String]) -> Result<usize, String> {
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
                    if hash.is_some() && !plan.iter().any(|(n, _, _)| n == &name) {
                        extra_maps.push(name.clone());
                    }
                    if optional(&child(folder, &name)?)?.as_deref().map(sha256_hex) != hash {
                        return Err(format!("Difficulty changed outside dawsu!: {name}"));
                    }
                }
            }
            let mut inventory = Inventory { active, ..Default::default() };
            for (name, bytes) in current {
                inventory.maps.insert(name.clone(), copy(&backup.join(name), bytes)?);
            }
            if reverting {
                fs::create_dir(backup.join("samples")).map_err(err)?;
                for (name, hash) in owned {
                    if !Path::new(&name).extension().is_some_and(|ext| ["wav", "ogg", "mp3"].iter().any(|e| ext.eq_ignore_ascii_case(e))) {
                        return Err("Invalid owned sample extension".into());
                    }
                    let bytes = verified(&child(folder, &name)?, &hash)?;
                    inventory.samples.insert(name.clone(), copy(&child(&backup.join("samples"), &name)?, &bytes)?);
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
                        if saved.maps.get(name) != Some(&sha256_hex(b)) {
                            return Err(format!("Damaged map backup: {name}"));
                        }
                    }
                    let extra = owned.iter().filter(|(name, _)| !saved.samples.contains_key(*name)).collect::<Vec<_>>();
                    if !extra.is_empty() {
                        let (used, indexes) = crate::sweep::folder_uses(folder)?;
                        for (name, hash) in extra {
                            if !Path::new(name).extension().is_some_and(|ext| ["wav", "ogg", "mp3"].iter().any(|e| ext.eq_ignore_ascii_case(e))) {
                                return Err("Invalid owned sample extension".into());
                            }
                            if used.contains(name) || !indexes.is_empty() {
                                continue;
                            }
                            let path = child(folder, name)?;
                            if let Some(b) = optional(&path)? {
                                if sha256_hex(&b) != *hash {
                                    return Err(format!("External sample change: {name}"));
                                }
                                changes.push((path, Some(b), None));
                            }
                        }
                    }
                    for (name, hash) in saved.samples {
                        let dest = child(folder, &name)?;
                        let bytes = verified(&child(&source.join("samples"), &name)?, &hash)?;
                        let old = optional(&dest)?;
                        if let Some(b) = &old
                            && b != &bytes
                            && owned.get(&name) != Some(&sha256_hex(b))
                        {
                            return Err(format!("External sample change: {name}"));
                        }
                        changes.push((dest, old, Some(bytes)));
                    }
                    for (i, h) in saved.records.iter().enumerate() {
                        let new = h.as_ref().map(|hash| verified(&source.join(format!("ledger-{i}")), hash)).transpose()?;
                        changes.push((paths[i].clone(), records[i].clone(), new));
                    }
                }
            }
            let count = plan.len();
            for (name, b, old) in plan {
                state.maps.insert(name.clone(), Some(sha256_hex(&b)));
                changes.push((child(folder, &name)?, old, Some(b)));
            }
            for name in remove.iter().chain(&extra_maps) {
                let old = current.iter().find(|(n, _)| n == name).ok_or("Difficulty changed")?;
                state.maps.insert(name.clone(), None);
                changes.push((child(folder, name)?, Some(old.1.clone()), None));
            }
            if reverting {
                let meta = PreRevertMeta { mapset_key: canonical_mapset_key(folder), created_unix_ms: now_unix_ms() as u64, inventory: Some(inventory) };
                let metadata = serde_json::to_vec(&meta).map_err(err)?;
                state.metadata_hash = sha256_hex(&metadata);
                changes.push((history, prior, Some(serde_json::to_vec(&state).map_err(err)?)));
                changes.push((backup.join(PRE_REVERT_META_FILE), None, Some(metadata)));
            }
            apply(data, folder, backup, changes)?;
            Ok(count)
        })
    }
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
}
