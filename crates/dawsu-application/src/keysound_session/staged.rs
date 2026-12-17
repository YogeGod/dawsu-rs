use super::*;
pub(crate) struct StagedKeysoundGenerate {
    pub(crate) doc_generation: u64,
    pub(crate) open_path: PathBuf,
    pub(crate) out_path: PathBuf,
    pub(crate) plan: GeneratePlan,
    pub(crate) written_names: Vec<String>,
    pub(crate) backed_up: bool,
    pub(crate) newly_loaded_sf: Vec<(PathBuf, Arc<SampleInstrument>)>,
}

pub(crate) fn commit_staged_keysounds(app: &mut Application, stage: StagedKeysoundGenerate) -> Result<Value, String> {
    let StagedKeysoundGenerate { doc_generation, open_path, out_path, plan, written_names, backed_up, newly_loaded_sf } = stage;
    for (path, inst) in newly_loaded_sf {
        app.keysound_history.soundfont_cache.entry(path).or_insert(inst);
    }
    let still_valid = app.document_generation == doc_generation && app.document.as_ref().is_some_and(|d| d.path == open_path);
    if !still_valid {
        return Err("Active difficulty changed while generating keysounds.".into());
    }
    if let Some(doc) = app.document.as_mut() {
        doc.add_difficulty(out_path.clone());
        if !written_names.is_empty() {
            doc.files.extend(written_names);
            doc.files.sort();
            doc.files.dedup();
        }
    }
    let synced_count = plan.sync.synced.len();
    let unsynced_count = plan.sync.unsynced.len();
    app.status = format!("Generated {} ({} synced notes, {} manifest samples).", plan.file_name, synced_count, plan.manifest.len());
    if !app.busy {
        app.start_sweep(false);
    }
    let mut out = summary(app);
    out["generated"] = json!({
        "fileName": plan.file_name,
        "path": out_path.to_string_lossy(),
        "syncedCount": synced_count,
        "unsyncedCount": unsynced_count,
        "manifestCount": plan.manifest.len(),
        "backedUp": backed_up,
    });
    app.bump_view_revision();
    Ok(out)
}

pub(crate) fn write_staged(data: &Path, out_path: &Path, plan: &GeneratePlan, guard: CreatedKeysoundsGuard, expected: Option<&[u8]>) -> Result<bool, String> {
    if crate::original_snapshot::recovery_set::optional(out_path)?.as_deref() != expected {
        return Err("Keysounds destination changed during rendering.".into());
    }
    let bytes = plan.file.to_bytes();
    let backed_up = if let Some(previous) = expected {
        let policy = BackupPolicy::new(data.join("backups"), 20);
        match replace(out_path, previous, &bytes, &policy).map_err(|e| e.to_string())? {
            dawsu_foundation::safe_write::WriteOutcome::Saved { .. } => true,
            dawsu_foundation::safe_write::WriteOutcome::ChangedOnDisk => {
                drop(guard);
                return Err(format!("{} changed on disk during write. Try again.", plan.file_name));
            }
        }
    } else {
        safe_write::create(out_path, &bytes).map_err(|e| e.to_string())?;
        false
    };
    if let Err(e) = crate::original_snapshot::record_map(data, out_path, !backed_up) {
        if crate::original_snapshot::recovery_set::optional(out_path)?.as_ref() != Some(&bytes) {
            guard.keep();
            return Err(format!("{e}. The new difficulty changed. Its samples were kept."));
        }
        let rollback = match expected {
            Some(old) => safe_write::write_new(out_path, old).map_err(|e| e.to_string()),
            None => std::fs::remove_file(out_path).map_err(|e| e.to_string()),
        };
        if let Err(reason) = rollback {
            guard.keep();
            return Err(format!("{e}. Could not roll back Keysounds: {reason}"));
        }
        return Err(e);
    }
    guard.keep();
    Ok(backed_up)
}
