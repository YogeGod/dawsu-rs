use super::*;
use crate::{
    export_manifest,
    original_snapshot::{self, recovery_set::optional},
    output, pending,
};
use dawsu_foundation::{digest::sha256_hex, safe_write};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
mod journal;
pub(crate) use journal::{Journal, put_back, settle};
use settle::{Clear, Look};

// Pending owns fresh writes. Retire old Direct claims only after publication
// succeeds, while the journal can still restore the exact previous manifest.
pub(crate) fn retire_direct(data: &Path, folder: &Path, names: &BTreeSet<String>) -> Result<(), String> {
    if names.is_empty() {
        return Ok(());
    }
    let mut manifest = strict(data, folder)?;
    let before = manifest.owned_samples.len();
    manifest.owned_samples.retain(|name, _| !names.contains(&name.to_ascii_lowercase()));
    if manifest.owned_samples.len() != before {
        export_manifest::save_manifest(data, folder, &manifest)?;
    }
    Ok(())
}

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
    for record in std::iter::once(manifest).chain(last_export::all(data, folder)?) {
        if let Some(b) = optional(&record)? {
            files.insert(record, sha256_hex(&b));
        }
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
    let claims: BTreeMap<_, _> = commit.staged_manifest_entries.into_iter().map(|(name, hash)| (name.to_ascii_lowercase(), hash)).collect();
    manifest.owned_samples.retain(|name, _| !claims.contains_key(&name.to_ascii_lowercase()));
    manifest.owned_samples.extend(claims);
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
    mut direct: Option<(PendingManifestCommit, String)>,
) -> Result<(usize, Option<export_manifest::CommitCleanup>), String> {
    let mut folders = BTreeSet::new();
    for path in std::iter::once(&plan.source).chain(plan.files.iter().map(|f| &f.path)) {
        folders.insert(path.parent().ok_or("No mapset folder")?.canonicalize().map_err(err)?);
    }
    // What an earlier write left behind goes first, where that is certain.
    for folder in &folders {
        settle::look(data, folder, Clear::All)?;
    }
    let _locks = folders.iter().map(|p| original_snapshot::writer(data, p)).collect::<Result<Vec<_>, _>>()?;
    if let Some((payload, stamp)) = &mut direct {
        let root = &payload.mapset_root;
        if !folders.contains(&root.canonicalize().map_err(err)?) || *stamp != fingerprint(data, root)? {
            return Err("The mapset folder changed in the meantime. Try again.".into());
        }
        strict(data, root)?;
        for mix in plan.export_samples() {
            let name = mix.path.file_name().and_then(|n| n.to_str()).ok_or("Invalid mix filename")?.to_ascii_lowercase();
            payload.active_sample_names.insert(name.clone());
            // Reuse keeps a file active but does not transfer ownership from the mapper.
            if !mix.is_reused() {
                payload.staged_manifest_entries.push((name, mix.digest()));
            }
        }
        for pending in &plan.pending {
            let name = pending.path.file_name().and_then(|n| n.to_str()).ok_or("Invalid sample filename")?;
            payload.active_sample_names.insert(name.to_ascii_lowercase());
        }
    }

    let mut journal = Journal::new(data)?;
    for folder in &folders {
        journal.folder(data, folder)?;
    }
    let records = if direct.is_some() { plan.records()? } else { Vec::new() };
    for (difficulty, _) in &records {
        journal.track(&last_export::path(data, difficulty)?, None)?;
    }
    let written = journal.samples(plan.ledger.as_ref(), plan.mixes.iter().chain(&plan.pending))?;
    let mut maps = Vec::with_capacity(plan.files.len());
    for f in &plan.files {
        let write = original_snapshot::created::Write::new(f.expected.as_deref(), &f.file.to_bytes());
        journal.track(&f.path, Some(write.after.clone()))?;
        maps.push((&f.path, write));
    }
    journal.arm()?;
    let n = journal.applied(plan.apply(backups, cancel))?;
    let result = (|| {
        let folder = plan.source.parent().ok_or("Missing mapset folder")?;
        retire_direct(data, folder, &written)?;
        for (path, write) in maps {
            write.record(data, path)?;
        }
        if let Some((root, settings)) = &plan.starter {
            let path = plan.files[0].path.canonicalize().map_err(err)?;
            let mut session = crate::project::Project::load(root, None, &path)?;
            if session.has_saved_file {
                return Err("A project already uses this name. Choose a different difficulty name.".into());
            }
            if cancel() {
                return Err("Creation cancelled.".into());
            }
            session.save((**settings).clone())?;
        }
        // Before the clean-up takes its stamp of the folder.
        for (difficulty, record) in &records {
            last_export::save(data, difficulty, record)?;
        }
        match direct {
            Some((payload, _)) => commit(data, payload),
            None => Ok(None),
        }
    })();
    journal.finish(result, None).map(|job| (n, job))
}

pub(crate) fn save(
    data: &Path,
    plan: crate::PreparedSave,
    project: &mut Option<crate::project::Project>,
    cancel: &dyn Fn() -> bool,
) -> Result<crate::SaveReport, String> {
    let path = plan.path.clone();
    let folder = path.parent().ok_or("Missing mapset folder")?;
    // A Save that changes no difficulty can be the very one that was cut off, and then finishes it.
    let look = settle::look(data, folder, if plan.map_changed { Clear::All } else { Clear::SameMap })?;
    if plan.map_changed && matches!(look, Look::Ask(_)) {
        return Err(original_snapshot::interrupted(folder));
    }
    let (_guard, marker) = original_snapshot::acquire_for_save(data, folder)?;
    let interrupted = optional(&marker)?;
    if interrupted.is_none() {
        original_snapshot::capture_locked(data, folder)?;
    }
    let mut journal = Journal::new(data)?;
    journal.folder(data, folder)?;
    if let Some(current) = project.as_ref() {
        current.check_current()?;
        journal.track(current.path(), None)?;
    }
    let mut written = journal.samples(plan.ledger.as_ref(), plan.mix_files.staged.iter().chain(&plan.pending_writes))?;
    for sample in &plan.skin_returns {
        pending::bare_name(&sample.name)?;
        journal.track(&folder.join(&sample.name), None)?;
        written.insert(sample.name.to_ascii_lowercase());
    }
    let ledger = plan.ledger.clone();
    let write = original_snapshot::created::Write::new(Some(&plan.expected), &plan.out.to_bytes());
    journal.track(&path, Some(write.after.clone()))?;
    if interrupted.is_some() {
        plan.check_current(project.as_ref(), cancel)?;
    }
    let retry = journal.arm_save(&plan, interrupted.as_deref())?;
    let previous = project.clone();
    let applied = plan.apply_with_checkpoint(project.as_mut(), cancel, &|current, published| {
        if let Some(retry) = &retry {
            retry.checkpoint(current, published);
        }
    });
    let saved = journal.applied(applied)?;
    let metadata = (|| {
        if !saved.skin_returns.is_empty()
            && let Some(ledger) = ledger
        {
            ledger.update(|entries| entries.retain(|entry| !saved.skin_returns.contains(entry)))?;
        }
        retire_direct(data, folder, &written)?;
        write.record(data, &path)
    })();
    let result = journal.finish(metadata, project.as_ref());
    if result.is_err() && previous.as_ref().is_some_and(|p| p.check_current().is_ok()) {
        *project = previous;
    }
    result.map(|()| saved)
}
