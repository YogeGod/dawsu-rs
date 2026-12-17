//! Hold the destination reservation through WAV publication and the editor's generation check.
use super::*;
impl Application {
    pub fn spawn_keysounds_bounce(&mut self, payload: Value, preview_only: bool) -> Result<(), String> {
        self.async_jobs.refuse_second_bounce()?;
        if payload.get("kind").and_then(|v| v.as_str()).is_some_and(crate::keysound_export::is_hitsound_export_kind) {
            return crate::keysound_export::spawn_keysounds_hitsound_export(self, &payload, preview_only);
        }
        if !preview_only {
            if self.busy || self.is_stroke_open() {
                return Err("Finish the current operation before generating keysounds.".into());
            }
            self.poll_sweep(false);
            if self.sweep.is_some() {
                return Err("Wait for the current unused sample cleanup to finish before generating keysounds.".into());
            }
        }
        let settings = export_settings_from_payload_pub(&payload);
        let apply_batch_norm = resolve_apply_batch_norm_pub(&payload);
        let generation = self.document_generation;
        let (open_path, file_name, folder, pending_taken, ledger, plan) = {
            let document = self.document.as_ref().ok_or("Open a difficulty first.")?;
            let open_path = document.path.clone();
            let file_name = document.path.file_name().and_then(|n| n.to_str()).unwrap_or("map.osu").to_string();
            let folder = document.path.parent().ok_or("Active beatmap has no parent folder.")?.to_path_buf();
            let plan = plan_generate_keysounds(&self.keysounds.document, &document.file, &file_name, &settings);
            (open_path, file_name, folder, document.pending.taken_names(), document.pending.ledger(), plan)
        };
        let _ = file_name;
        let out_path = folder.join(&plan.file_name);
        if !preview_only && crate::keysound_ops::same_file_name(&out_path, &open_path) {
            return Err("Cannot overwrite the currently open difficulty with [Keysounds].".into());
        }
        let is_ogg = settings.sample_extension.eq_ignore_ascii_case("ogg");
        let data = self.data_root.clone();
        let backup_root = self.data_root.join("backups");
        let render_job = prepare_sound_manifest_job_safe(self, &plan)?;
        self.bounce_cancel.reset();
        let cancel = self.bounce_cancel.clone();
        let (send, recv) = mpsc::channel();
        self.async_jobs.keysounds_bounce = Some(recv);
        self.async_jobs.keysounds_bounce_result = None;
        self.bump_view_revision();

        std::thread::spawn(move || {
            let outcome = (|| -> Result<KeysoundsBounceWorkerDone, String> {
                let expected = if preview_only { None } else { crate::original_snapshot::recovery_set::optional(&out_path)? };
                let (raw_clips, newly_loaded_sf) = render_manifest_clips_standalone(&render_job, &cancel)?;
                if cancel.is_cancelled() {
                    return Err("Render cancelled.".into());
                }
                if preview_only {
                    let base_bytes = mapset_disk_bytes_pub(&folder);
                    let mut preview = build_keysounds_preview_value(&plan, raw_clips, base_bytes, apply_batch_norm, is_ogg, &cancel)?;
                    // The `[Keysounds]` file Commit writes and what is there (PL-FINDING-48).
                    preview["targetFile"] =
                        json!({ "name": plan.file_name, "exists": out_path.exists(), "isOpen": crate::keysound_ops::same_file_name(&out_path, &open_path) });
                    Ok(KeysoundsBounceWorkerDone::Preview { generation, preview, newly_loaded_sf })
                } else {
                    let _reservation = crate::original_snapshot::writer(&data, &folder)?;
                    if crate::original_snapshot::recovery_set::optional(&out_path)? != expected || cancel.is_cancelled() {
                        return Err("Cancelled or changed Keysounds destination.".into());
                    }
                    let mut plan = plan;
                    let (written_names, guard) =
                        prepare_and_write_wavs_pub(&folder, &backup_root, &mut plan, raw_clips, &pending_taken, ledger.as_ref(), apply_batch_norm)?;
                    if cancel.is_cancelled() {
                        drop(guard);
                        return Err("Render cancelled.".into());
                    }
                    let (permit, receive) = mpsc::channel();
                    send.send(Ok(KeysoundsBounceWorkerDone::Permit(generation, open_path.clone(), permit))).map_err(|_| "Session closed")?;
                    if !receive.recv().unwrap_or(false) || cancel.is_cancelled() {
                        return Err("Render cancelled or difficulty changed.".into());
                    }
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
        self.async_jobs.keysounds_bounce_result.take()
    }
}
