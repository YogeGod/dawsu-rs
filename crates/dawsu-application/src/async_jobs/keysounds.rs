//! Reserve the session before dispatch. The writer never waits for a UI response.
use super::*;
use crate::export::transaction::settle;
impl Application {
    pub(crate) fn cancel_stale_keysound_write(&self) {
        if let Some(owner) = &self.jobs.async_jobs.keysound_write
            && (self.doc_session.document_generation != owner.0 || self.doc_session.document.as_ref().is_none_or(|d| d.path != owner.1))
        {
            self.keysound.bounce_cancel.cancel();
        }
    }

    pub(crate) fn check_keysound_bounce(&mut self, preview_only: bool) -> Result<(), String> {
        self.jobs.async_jobs.refuse_second_bounce()?;
        if !preview_only {
            self.poll_sweep(false);
            if self.is_mapset_busy()
                || self.has_disk_write_in_flight()
                || self.jobs.jobs.is_some()
                || self.save_export.export.has_active_work()
                || self.is_stroke_open()
                || self.jobs.sweep.is_some()
            {
                return Err("Finish the current operation before generating keysounds.".into());
            }
        }
        Ok(())
    }

    pub fn spawn_keysounds_bounce(&mut self, payload: Value, preview_only: bool) -> Result<(), String> {
        self.check_keysound_bounce(preview_only)?;
        if payload.get("kind").and_then(|v| v.as_str()).is_some_and(crate::keysound_export::is_hitsound_export_kind) {
            return crate::keysound_export::spawn_keysounds_hitsound_export(self, &payload, preview_only);
        }
        let selected = self
            .keysound
            .keysounds
            .document
            .reference
            .as_ref()
            .map(|r| crate::keysound_session::reference::sibling(self, &r.name).map(|path| (path, r.clone())))
            .transpose()?;
        let settings = export_settings_from_payload(&payload);
        let apply_batch_norm = resolve_apply_batch_norm(&payload);
        let generation = self.doc_session.document_generation;
        let (open_path, file_name, folder, pending_taken, ledger, plan) = {
            let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
            let open_path = document.path.clone();
            let file_name = selected.as_ref().map_or(&document.path, |(path, _)| path).file_name().and_then(|n| n.to_str()).unwrap_or("map.osu").to_string();
            let folder = document.path.parent().ok_or("Active beatmap has no parent folder.")?.to_path_buf();
            let reference = crate::keysound_session::reference::file(self)?;
            self.keysound.keysounds.document.validate_performance(reference)?;
            let plan = plan_generate_keysounds(&self.keysound.keysounds.document, reference, &file_name, &settings);
            (open_path, file_name, folder, document.pending.taken_names(), document.pending.ledger(), plan)
        };
        let _ = file_name;
        let out_path = folder.join(&plan.file_name);
        if !preview_only
            && (crate::keysound_ops::same_file_name(&out_path, &open_path)
                || selected.as_ref().is_some_and(|(path, _)| crate::keysound_ops::same_file_name(&out_path, path)))
        {
            return Err("Cannot overwrite the currently open difficulty with [Keysounds].".into());
        }
        let is_ogg = settings.sample_extension.eq_ignore_ascii_case("ogg");
        let data = self.shell.data_root.clone();
        let backup_root = self.shell.data_root.join("backups");
        let render_job = prepare_sound_manifest_job_safe(self, &plan)?;
        self.keysound.bounce_cancel.reset();
        let cancel = self.keysound.bounce_cancel.clone();
        let (send, recv) = mpsc::channel();
        // A weak permit also expires if the session is dropped without another poll.
        let permit = if preview_only {
            std::sync::Weak::new()
        } else {
            self.jobs.busy = true;
            Arc::downgrade(self.jobs.async_jobs.keysound_write.insert(Arc::new((generation, open_path.clone()))))
        };
        self.jobs.async_jobs.bounce_revision = self.keysound.keysound_history.revision;
        self.jobs.async_jobs.keysounds_bounce = Some(recv);
        self.jobs.async_jobs.keysounds_bounce_result = None;
        self.bump_view_revision();

        std::thread::spawn(move || {
            let outcome = (|| -> Result<KeysoundsBounceWorkerDone, String> {
                let recheck = || -> Result<(), String> {
                    if let Some((path, want)) = &selected
                        && crate::keysound_session::reference::read(path)?.0 != *want
                    {
                        return Err("Mania reference changed. Select it again.".into());
                    }
                    Ok(())
                };
                recheck()?;
                let expected = if preview_only { None } else { crate::original_snapshot::recovery_set::optional(&out_path)? };
                let (raw_clips, newly_loaded_sf) = render_manifest_clips_standalone(&render_job, &cancel)?;
                if cancel.is_cancelled() {
                    return Err("Render cancelled.".into());
                }
                if preview_only {
                    let base_bytes = crate::osz_budget::mapset_osz_uncompressed_bytes(&folder);
                    let mut preview = build_keysounds_preview_value(&plan, raw_clips, base_bytes, apply_batch_norm, is_ogg, &cancel)?;
                    // The `[Keysounds]` file Commit writes and what is there (PL-FINDING-48).
                    preview["targetFile"] =
                        json!({ "name": plan.file_name, "exists": out_path.exists(), "isOpen": crate::keysound_ops::same_file_name(&out_path, &open_path) });
                    Ok(KeysoundsBounceWorkerDone::Preview { generation, preview, newly_loaded_sf })
                } else {
                    let permitted = || permit.upgrade().is_some() && !cancel.is_cancelled();
                    if !permitted() {
                        return Err("Render cancelled.".into());
                    }
                    settle::look(&data, &folder, settle::Clear::All)?;
                    let _reservation = crate::original_snapshot::writer(&data, &folder)?;
                    if crate::original_snapshot::recovery_set::optional(&out_path)? != expected || !permitted() {
                        return Err("Cancelled or changed Keysounds destination.".into());
                    }
                    // Each manifest sample is written before [Keysounds].osu, so no dangling sample
                    // references are ever emitted.
                    let mut plan = plan;
                    let (written_names, guard) =
                        prepare_and_write_wavs(&folder, &backup_root, &mut plan, raw_clips, &pending_taken, ledger.as_ref(), apply_batch_norm)?;
                    if !permitted() {
                        return Err("Render cancelled or difficulty changed.".into());
                    }
                    recheck()?;
                    let backed_up = crate::keysound_session::write_staged(&data, &out_path, &plan, guard, expected.as_deref())?;
                    Ok(KeysoundsBounceWorkerDone::Generated(Box::new(StagedKeysoundGenerate {
                        doc_generation: generation,
                        open_path,
                        out_path,
                        plan,
                        written_names,
                        backed_up,
                        newly_loaded_sf,
                    })))
                }
            })();
            let _ = send.send(outcome);
        });
        Ok(())
    }

    pub fn take_keysounds_bounce_result(&mut self) -> Option<Result<Value, String>> {
        self.jobs.async_jobs.keysounds_bounce_result.take()
    }
}
