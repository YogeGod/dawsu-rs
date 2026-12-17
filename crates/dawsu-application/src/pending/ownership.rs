//! Ownership changes under the mapset reservation. Interactive callers refuse
//! contention immediately, including contention on the inner ledger lock.
use super::*;
use crate::{
    export_manifest,
    original_snapshot::{recovery_set::optional, snapshot_dir},
};
use std::fs::File;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub(crate) fn try_exclusive(path: &Path) -> Result<File, String> {
    std::fs::create_dir_all(path.parent().ok_or("Missing lock directory")?).map_err(err)?;
    let file = File::options().create(true).truncate(false).read(true).write(true).open(path).map_err(err)?;
    file.try_lock().map_err(|e| format!("Sample files are busy. Try again. {e}"))?;
    Ok(file)
}

pub(crate) fn try_mapset(data: &Path, root: &Path) -> Result<File, String> {
    let path = data.join("mapset-locks").join(mapset_key(root));
    let file = try_exclusive(&path)?;
    if path.with_extension("journal").try_exists().map_err(err)? {
        return Err("Interrupted mapset change. Recover the mapset before writing.".into());
    }
    Ok(file)
}

pub(crate) struct Ownership {
    _guard: File,
    ledger: Ledger,
    pub entries: Vec<PendingSample>,
    pub manifest: crate::ExportOwnershipManifest,
    paths: [PathBuf; 2],
    history: PathBuf,
    before: [Option<Vec<u8>>; 2],
    expected: Option<Vec<u8>>,
}

impl Ownership {
    // Caller already holds the canonical mapset lock.
    pub(crate) fn read(data: &Path, root: &Path) -> Result<Self, String> {
        let ledger = Pending::for_mapset(data, &root.canonicalize().map_err(err)?).ledger().unwrap();
        let guard = try_exclusive(&ledger.path.with_extension("lock"))?;
        let paths = [export_manifest::manifest_path(data, root), ledger.path.clone()];
        let before = [optional(&paths[0])?, optional(&paths[1])?];
        let entries = before[1].as_deref().map(Ledger::decode).transpose()?.unwrap_or_default();
        let manifest: crate::ExportOwnershipManifest = before[0].as_deref().map(serde_json::from_slice).transpose().map_err(err)?.unwrap_or_default();
        let mut claims = BTreeMap::new();
        for (name, hash) in manifest.owned_samples.iter().chain(entries.iter().map(|e| (&e.name, &e.sha256))) {
            if claims.insert(name.to_ascii_lowercase(), hash).is_some_and(|prior| prior != hash) {
                return Err(format!("Conflicting ownership for {name}"));
            }
        }
        let history = snapshot_dir(data, root).join("after-revert.json");
        let expected = optional(&history)?;
        if let Some(bytes) = &expected {
            let state: serde_json::Value = serde_json::from_slice(bytes).map_err(err)?;
            if state["records"] != Self::stamps(&before) {
                return Err("Ownership changed outside dawsu!. Check the backup before restoring.".into());
            }
        }
        Ok(Self { _guard: guard, ledger, entries, manifest, paths, history, before, expected })
    }

    fn stamps(records: &[Option<Vec<u8>>; 2]) -> serde_json::Value {
        serde_json::json!(records.each_ref().map(|b| b.as_deref().map(sha256_hex)))
    }

    pub(crate) fn forget(&mut self, names: &[String]) {
        let names: BTreeSet<_> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
        self.entries.retain(|e| !names.contains(&e.name.to_ascii_lowercase()));
        self.manifest.owned_samples.retain(|n, _| !names.contains(&n.to_ascii_lowercase()));
    }

    pub(crate) fn save(self, data: &Path, root: &Path) -> Result<(), String> {
        let current = || Ok::<_, String>([optional(&self.paths[0])?, optional(&self.paths[1])?]);
        if current()? != self.before || optional(&self.history)? != self.expected {
            return Err("Ownership changed during cleanup.".into());
        }
        let old: crate::ExportOwnershipManifest = self.before[0].as_deref().map(serde_json::from_slice).transpose().map_err(err)?.unwrap_or_default();
        let changed = self.entries != self.before[1].as_deref().map(Ledger::decode).transpose()?.unwrap_or_default();
        if old == self.manifest && !changed {
            return Ok(());
        }
        // Direct cleanup has its own recovery marker. For other writers, block
        // subsequent mutations if a partial metadata commit needs recovery.
        let marker = data.join("mapset-locks").join(mapset_key(&root.canonicalize().map_err(err)?)).with_extension("journal");
        let own_marker = !marker.try_exists().map_err(err)?;
        if own_marker {
            let bytes = serde_json::to_vec(&("sample ownership", &self.paths, &self.before, &self.history, &self.expected)).map_err(err)?;
            safe_write::create(&marker, &bytes).map_err(err)?;
        }
        if old != self.manifest {
            export_manifest::save_manifest(data, root, &self.manifest)?;
        }
        if changed {
            self.ledger.write(self.entries)?;
        }
        if let Some(bytes) = self.expected {
            let mut state: serde_json::Value = serde_json::from_slice(&bytes).map_err(err)?;
            state["records"] = Self::stamps(&current()?);
            safe_write::write_new(&self.history, &serde_json::to_vec(&state).map_err(err)?).map_err(err)?;
        }
        if own_marker {
            std::fs::remove_file(marker).map_err(err)?;
        }
        Ok(())
    }
}
