use super::*;
use crate::{
    original_snapshot::{self, recovery_set::optional},
    pending,
};
use dawsu_foundation::{digest::sha256_hex, safe_write};
use std::fs;

pub(crate) fn strict(data: &Path, folder: &Path) -> Result<crate::ExportOwnershipManifest, String> {
    match optional(&export_manifest::manifest_path(data, folder))? {
        Some(b) => serde_json::from_slice(&b).map_err(|e| format!("Invalid Direct ownership record: {e}")),
        None => Ok(Default::default()),
    }
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub(crate) fn fingerprint(data: &Path, folder: &Path) -> Result<String, String> {
    let mut files = BTreeMap::new();
    let ledger = pending::Pending::for_mapset(data, &folder.canonicalize().map_err(err)?).ledger().unwrap();
    ledger.scoped(|p| {
        if let Some(b) = optional(p)? {
            pending::Ledger::decode(&b)?;
            files.insert(p.to_owned(), sha256_hex(&b));
        }
        Ok(())
    })?;
    let manifest = export_manifest::manifest_path(data, folder);
    if let Some(b) = optional(&manifest)? {
        files.insert(manifest, sha256_hex(&b));
    }
    for dir in std::iter::once(folder.to_owned()).chain(original_snapshot::undo_source(data, folder)) {
        for entry in fs::read_dir(dir).map_err(err)? {
            let path = entry.map_err(err)?.path();
            if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu") || ext.eq_ignore_ascii_case("osb")) {
                files.insert(path.clone(), sha256_hex(&fs::read(path).map_err(err)?));
            }
        }
    }
    Ok(sha256_hex(&serde_json::to_vec(&files).map_err(err)?))
}
pub(super) fn commit(data_root: &Path, commit: PendingManifestCommit) -> Result<Option<export_manifest::CommitCleanup>, String> {
    let mut manifest = strict(data_root, &commit.mapset_root)?;
    for (name, digest) in commit.staged_manifest_entries {
        manifest.owned_samples.insert(name, digest);
    }
    for (diff_name, writes) in commit.tick_writes {
        manifest.slider_history.record_ticks(&diff_name, &writes);
    }
    // Saved now, so the write's entries survive a clean-up that never runs; it saves again.
    #[cfg(test)]
    if data_root.join("fail-manifest-commit").is_file() {
        return Err("Injected manifest persistence failure".into());
    }
    export_manifest::save_manifest(data_root, &commit.mapset_root, &manifest)?;
    original_snapshot::recovery_set::update_records(data_root, &commit.mapset_root)?;
    if !commit.auto_cleanup_stale {
        return Ok(None);
    }
    let stamp = fingerprint(data_root, &commit.mapset_root)?;
    Ok(Some(export_manifest::CommitCleanup {
        stamp,
        data_root: data_root.to_path_buf(),
        mapset_root: commit.mapset_root,
        backups: commit.backups,
        manifest,
        active: commit.active_sample_names,
        retained: commit.retained_names,
        take_over_samples: commit.take_over_samples,
        keep: commit.keep,
    }))
}

pub(crate) fn write(
    data: &Path,
    plan: &output::WritePlan,
    backups: &Path,
    cancel: &dyn Fn() -> bool,
    payload: Option<PendingManifestCommit>,
    stamp: Option<String>,
) -> Result<(usize, Option<export_manifest::CommitCleanup>), String> {
    let mut folders = BTreeSet::new();
    for path in std::iter::once(&plan.source).chain(plan.files.iter().map(|f| &f.path)) {
        folders.insert(path.parent().ok_or("No mapset folder")?.canonicalize().map_err(err)?);
    }
    let _locks = folders.iter().map(|p| original_snapshot::writer(data, p)).collect::<Result<Vec<_>, _>>()?;
    let Some(mut payload) = payload else {
        let n = plan.apply(backups, cancel)?;
        for f in &plan.files {
            original_snapshot::record_map(data, &f.path, f.expected.is_none())?;
        }
        return Ok((n, None));
    };
    let root = payload.mapset_root.clone();
    if stamp != Some(fingerprint(data, &root)?) {
        return Err("The mapset or its ownership changed since this review. Preview Export again.".into());
    }
    strict(data, &root)?;
    for mix in &plan.mixes {
        let name = mix.path.file_name().and_then(|n| n.to_str()).ok_or("Invalid mix filename")?.to_ascii_lowercase();
        payload.active_sample_names.insert(name.clone());
        payload.staged_manifest_entries.push((name, mix.digest()));
    }
    for pending in &plan.pending {
        let name = pending.path.file_name().and_then(|n| n.to_str()).ok_or("Invalid sample filename")?;
        payload.active_sample_names.insert(name.to_ascii_lowercase());
    }
    let dir = data.join("mapset-locks");
    let key = pending::mapset_key(&root.canonicalize().map_err(err)?);
    let marker = dir.join(key).with_extension("journal");
    let ledger = pending::Pending::for_mapset(data, &root).ledger().unwrap();
    let (ledger_path, prior) = ledger.scoped(|p| Ok((p.to_owned(), optional(p)?)))?;
    let manifest_path = export_manifest::manifest_path(data, &root);
    let before = optional(&manifest_path)?;
    let dir = original_snapshot::snapshot_dir(data, &root);
    let history = dir.join("after-revert.json");
    let created = dir.join("created.json");
    let records = [(&history, optional(&history)?), (&created, optional(&created)?)];
    let mut files = Vec::new();
    for f in &plan.files {
        files.push((f.path.clone(), f.expected.clone(), f.file.to_bytes()));
    }
    for f in plan.mixes.iter().chain(&plan.pending) {
        files.push((f.path.clone(), optional(&f.path)?, f.wav_bytes().to_vec()));
    }
    safe_write::create(&marker, &serde_json::to_vec(&(&files, &manifest_path, &before, &ledger_path, &prior, &records)).map_err(err)?).map_err(err)?;
    let n = match plan.apply(backups, cancel) {
        Ok(n) => n,
        Err(e) => {
            for (p, old, _) in &files {
                if optional(p)? != *old {
                    return Err(format!("{e}. Check {}", marker.display()));
                }
            }
            ledger.scoped(|p| restore(p, optional(p)?.as_ref(), &prior))?;
            fs::remove_file(marker).map_err(err)?;
            return Err(e);
        }
    };
    let result = (|| {
        for f in &plan.files {
            original_snapshot::record_map(data, &f.path, f.expected.is_none())?;
        }
        commit(data, payload)
    })();
    if result.is_err() {
        for (path, old, new) in files.iter().rev() {
            if optional(path)? != *old {
                restore(path, Some(new), old)?;
            }
        }
        ledger.scoped(|p| restore(p, optional(p)?.as_ref(), &prior))?;
        restore(&manifest_path, optional(&manifest_path)?.as_ref(), &before)?;
        for (path, before) in records {
            restore(path, optional(path)?.as_ref(), &before)?;
        }
    }
    fs::remove_file(marker).map_err(err)?;
    result.map(|job| (n, job))
}
fn restore(path: &Path, expected: Option<&Vec<u8>>, before: &Option<Vec<u8>>) -> Result<(), String> {
    let bytes = optional(path)?;
    if bytes == *before {
        return Ok(());
    }
    if bytes.as_ref() != expected {
        return Err(format!("External change. Recovery required for {}", path.display()));
    }
    if let Some(b) = before {
        safe_write::write_new(path, b).map_err(err)?
    } else {
        fs::remove_file(path).map_err(err)?
    }
    Ok(())
}
