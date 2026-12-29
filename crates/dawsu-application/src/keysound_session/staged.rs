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
        app.keysound.keysound_history.soundfont_cache.entry(path).or_insert(inst);
    }
    let still_valid = app.doc_session.document_generation == doc_generation && app.doc_session.document.as_ref().is_some_and(|d| d.path == open_path);
    if !still_valid {
        return Err("Active difficulty changed while generating keysounds.".into());
    }
    if let Some(doc) = app.doc_session.document.as_mut() {
        doc.add_difficulty(out_path.clone());
        if !written_names.is_empty() {
            doc.files.extend(written_names);
            doc.files.sort();
            doc.files.dedup();
        }
    }
    let warnings = warn_about_missing_samples(app, &plan.manifest);
    let synced_count = plan.sync.synced.len();
    let unsynced_count = plan.sync.unsynced.len();
    app.shell.status = format!("Generated {} ({} synced notes, {} manifest samples).", plan.file_name, synced_count, plan.manifest.len());
    if !app.jobs.busy {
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
        "warnings": warnings,
    });
    app.bump_view_revision();
    Ok(out)
}

use crate::export::transaction::{self, Journal};

pub(crate) struct CreatedKeysoundsGuard {
    journal: Option<Journal>,
    written: BTreeSet<String>,
    remaining: usize,
}

impl CreatedKeysoundsGuard {
    pub(super) fn begin(data: &Path, folder: &Path, ledger: Option<&Ledger>, entries: &[PendingSample], plan: &GeneratePlan) -> Result<Self, String> {
        let mut journal = Journal::new(data)?;
        journal.folder(data, folder)?;
        if !entries.is_empty() {
            journal.ledger(ledger)?;
        }
        let mut written = BTreeSet::new();
        for entry in entries {
            written.insert(entry.name.to_ascii_lowercase());
            journal.track(&folder.join(&entry.name), Some(entry.sha256.clone()))?;
        }
        journal.track(&folder.join(&plan.file_name), Some(sha256_hex(&plan.file.to_bytes())))?;
        journal.arm()?;
        let guard = Self { journal: Some(journal), written, remaining: entries.len() + 1 };
        if let Some(ledger) = ledger {
            ledger.add(entries)?;
        }
        Ok(guard)
    }

    pub(super) fn published(&mut self) {
        self.remaining -= 1;
    }
}

impl Drop for CreatedKeysoundsGuard {
    fn drop(&mut self) {
        if let Some(mut journal) = self.journal.take() {
            // A cancellation or failed create must leave any external winner untouched.
            journal.skip_unwritten(self.remaining);
            let _ = journal.finish::<()>(Err("Keysounds publication interrupted".into()), None);
        }
    }
}

pub(crate) fn write_staged(
    data: &Path,
    out_path: &Path,
    plan: &GeneratePlan,
    mut guard: CreatedKeysoundsGuard,
    expected: Option<&[u8]>,
) -> Result<bool, String> {
    let folder = out_path.parent().ok_or("Missing mapset folder")?;
    if crate::original_snapshot::recovery_set::optional(out_path)?.as_deref() != expected {
        return Err("Keysounds destination changed during rendering.".into());
    }
    let bytes = plan.file.bytes_to_write();
    if let Some(previous) = expected {
        let policy = BackupPolicy::new(data.join("backups"), 20);
        if matches!(replace(out_path, previous, &bytes, &policy).map_err(|e| e.to_string())?, WriteOutcome::ChangedOnDisk) {
            return Err(format!("{} changed on disk during write. Try again.", plan.file_name));
        }
    } else {
        safe_write::create(out_path, &bytes).map_err(|e| e.to_string())?;
    }
    guard.published();
    let result = transaction::retire_direct(data, folder, &guard.written)
        .and_then(|()| crate::original_snapshot::created::Write::new(expected, &bytes).record(data, out_path));
    guard.journal.take().unwrap().finish(result, None)?;
    Ok(expected.is_some())
}
