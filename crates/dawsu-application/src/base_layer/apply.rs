use super::rules::{
    ObjectTimeIndex, apply_base_rules_for_apply, apply_moment_hits, apply_slider_body_rules, check_rule, plan_slider_body_rules, resolve_sample,
};
use super::scan::{MAX_SIBLING_OSU_BYTES, build_status};
use super::store::{read_mtime, save_base};
use super::{BaseRule, BestBaseMomentMatch, PlannedBaseMoment, SharedBaseApplyAllResult, SharedBaseApplyResult, SharedBaseLayer, clamp_leniency, diff_key};
use crate::{Application, sample_path};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::volume_envelope::apply_envelope_to_osu;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

pub(crate) struct SharedBaseApplyAllJobOutput {
    pub doc_generation: u64,
    pub base_path: PathBuf,
    pub started_base_revision: u64,
    pub updated_sibling_stamps: Vec<PathBuf>,
    pub pending_overrides_to_merge: BTreeMap<String, Vec<i64>>,
    pub outcome: Result<SharedBaseApplyAllResult, String>,
}

struct SiblingBatchOutcome {
    updated_diffs: usize,
    skipped_diffs: usize,
    total_applied_moments: usize,
    total_skipped_overrides: usize,
    failed_diffs: Vec<String>,
    updated_sibling_stamps: Vec<PathBuf>,
    pending_overrides_to_merge: BTreeMap<String, Vec<i64>>,
}

#[allow(clippy::disallowed_methods, clippy::too_many_arguments)]
fn apply_siblings_batch(
    layer: &SharedBaseLayer,
    current_canon: &Path,
    siblings: &[PathBuf],
    folder_files: &[String],
    backups_folder: PathBuf,
    leniency: f64,
    overwrite_overrides: bool,
) -> SiblingBatchOutcome {
    let mut updated_diffs = 0usize;
    let mut skipped_diffs = 0usize;
    let mut total_applied_moments = 0usize;
    let mut total_skipped_overrides = 0usize;
    let mut failed_diffs = Vec::new();
    let mut updated_sibling_stamps = Vec::new();
    let mut pending_overrides_to_merge: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let policy = dawsu_foundation::safe_write::BackupPolicy::new(backups_folder, 20);

    for sibling_path in siblings {
        let sibling_canon = sibling_path.canonicalize().unwrap_or_else(|_| sibling_path.clone());
        let is_same_file =
            if cfg!(windows) { sibling_canon.to_string_lossy().eq_ignore_ascii_case(&current_canon.to_string_lossy()) } else { sibling_canon == current_canon };
        if is_same_file {
            continue;
        }
        let diff_name = sibling_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| sibling_path.display().to_string());
        let sibling_key = diff_name.to_ascii_lowercase();

        if let Ok(meta) = fs::metadata(sibling_path)
            && meta.len() > MAX_SIBLING_OSU_BYTES
        {
            failed_diffs.push(format!("{diff_name}: skipped (file exceeds 32 MiB limit)"));
            continue;
        }
        let original_bytes = match fs::read(sibling_path) {
            Ok(bytes) => bytes,
            Err(e) => {
                failed_diffs.push(format!("{diff_name}: could not read ({e})"));
                continue;
            }
        };
        if original_bytes.len() as u64 > MAX_SIBLING_OSU_BYTES {
            failed_diffs.push(format!("{diff_name}: skipped (file exceeds 32 MiB limit)"));
            continue;
        }
        let parsed = dawsu_osu_format::OsuFile::read(original_bytes.clone());
        if sibling_key.contains("[hitsounds]") || parsed.file.hit_objects().is_empty() {
            skipped_diffs += 1;
            continue;
        }
        let mut hits = match dawsu_hitsounding::decompile(&parsed.file, folder_files, &|| false, &mut |_, _| {}) {
            dawsu_hitsounding::Decompiled::Done(hits) => hits,
            dawsu_hitsounding::Decompiled::UnsupportedMode { .. } | dawsu_hitsounding::Decompiled::Cancelled => {
                skipped_diffs += 1;
                continue;
            }
        };

        let diff_overrides = layer.overrides_by_diff.get(&sibling_key);
        let sibling_rules = layer.rules_by_diff.get(&sibling_key).or_else(|| layer.rules_by_diff.get(&diff_name)).map(Vec::as_slice).unwrap_or(&[]);
        let effective_sibling_moments = apply_base_rules_for_apply(&layer.moments, sibling_rules);
        let planned_bodies = plan_slider_body_rules(&hits, sibling_rules, leniency);
        let index = ObjectTimeIndex::from_hitsounds(&hits);
        let mut best_by_moment: BTreeMap<usize, BestBaseMomentMatch> = BTreeMap::new();
        let mut skipped_moment_ids: BTreeSet<usize> = BTreeSet::new();
        let mut unresolved_moments = 0usize;

        for base_moment in &effective_sibling_moments {
            let Some((moment_id, matched_ms)) = index.find_nearest(base_moment.time_ms, leniency) else {
                continue;
            };
            let is_overridden = diff_overrides.is_some_and(|set| set.contains(&matched_ms) || set.contains(&base_moment.time_ms));
            if is_overridden && !overwrite_overrides {
                skipped_moment_ids.insert(moment_id.0);
                continue;
            }
            let mut resolved_hits = Vec::with_capacity(base_moment.hits.len());
            for hit in &base_moment.hits {
                if let Some(identity) = resolve_sample(&hit.sample) {
                    resolved_hits.push((identity, i32::from(hit.volume.min(100))));
                }
            }
            if !base_moment.hits.is_empty() && resolved_hits.is_empty() {
                unresolved_moments += 1;
                continue;
            }
            let dist = (hits.moment(moment_id).time().ms() - base_moment.time_ms as f64).abs();
            let replace = best_by_moment.get(&moment_id.0).is_none_or(|(_, prev_dist, _, _, _)| dist < *prev_dist);
            if replace {
                best_by_moment.insert(moment_id.0, (moment_id, dist, matched_ms, base_moment.time_ms, resolved_hits));
            }
        }

        if unresolved_moments > 0 {
            failed_diffs.push(format!("{diff_name}: skipped {unresolved_moments} moment(s) with unresolved sample names"));
        }
        total_skipped_overrides += skipped_moment_ids.len();
        if best_by_moment.is_empty() && planned_bodies.is_empty() {
            skipped_diffs += 1;
            continue;
        }

        let planned: Vec<PlannedBaseMoment> =
            best_by_moment.into_values().map(|(id, _, matched_ms, base_ms, new_hits)| (id, matched_ms, base_ms, new_hits)).collect();

        apply_slider_body_rules(&mut hits, sibling_rules, leniency);
        for (moment_id, _, _, new_hits) in &planned {
            apply_moment_hits(&mut hits, *moment_id, new_hits);
        }

        let (out_file, problems) = match dawsu_hitsounding::compile(&parsed.file, &hits, dawsu_hitsounding::Placement::GreenLines, &|| false, &mut |_, _| {}) {
            dawsu_hitsounding::Compiled::Done { file, problems } => (file, problems),
            dawsu_hitsounding::Compiled::Cancelled => {
                skipped_diffs += 1;
                continue;
            }
        };
        if !problems.is_empty() {
            failed_diffs.push(format!("{diff_name}: {} compile problem(s) (open this diff to review)", problems.len()));
            continue;
        }
        let compiled_bytes = out_file.to_bytes();
        if let Err(mismatch) = dawsu_hitsounding::verify_compiled_osu(&compiled_bytes, &hits, folder_files) {
            failed_diffs.push(format!("{diff_name}: verification failed ({mismatch})"));
            continue;
        }
        let effective_env = layer
            .volume_envelopes_by_diff
            .get(&sibling_key)
            .or_else(|| layer.volume_envelopes_by_diff.get(&diff_name))
            .filter(|e| !e.is_empty())
            .unwrap_or(&layer.volume_envelope);
        let (out_file, _) = apply_envelope_to_osu(&out_file, effective_env);
        let out_bytes = out_file.to_bytes();
        if dawsu_osu_format::OsuFile::read(out_bytes.clone()).file.format_version().is_none() {
            failed_diffs.push(format!("{diff_name}: volume envelope verification failed (missing osu file format header)"));
            continue;
        }

        let record_cleared = |pending: &mut BTreeMap<String, Vec<i64>>| {
            if !overwrite_overrides {
                return;
            }
            if let Some(set) = layer.overrides_by_diff.get(&sibling_key) {
                let mut to_remove = Vec::new();
                for (_, matched_ms, base_ms, _) in &planned {
                    if set.contains(matched_ms) {
                        to_remove.push(*matched_ms);
                    }
                    if set.contains(base_ms) {
                        to_remove.push(*base_ms);
                    }
                }
                if !to_remove.is_empty() {
                    pending.entry(sibling_key.clone()).or_default().extend(to_remove);
                }
            }
        };

        if out_bytes == original_bytes {
            record_cleared(&mut pending_overrides_to_merge);
            skipped_diffs += 1;
            continue;
        }
        match out_file.save_over_expected(sibling_path, &original_bytes, &policy) {
            Ok(dawsu_osu_format::SaveOutcome::Saved { .. }) => {
                updated_diffs += 1;
                total_applied_moments += planned.len();
                updated_sibling_stamps.push(sibling_path.clone());
                record_cleared(&mut pending_overrides_to_merge);
            }
            Ok(dawsu_osu_format::SaveOutcome::NothingToSave) => {
                record_cleared(&mut pending_overrides_to_merge);
                skipped_diffs += 1;
            }
            Ok(other) => failed_diffs.push(format!("{diff_name}: {}", crate::refusals::write(&other))),
            Err(e) => failed_diffs.push(format!("{diff_name}: {e}")),
        }
    }

    SiblingBatchOutcome {
        updated_diffs,
        skipped_diffs,
        total_applied_moments,
        total_skipped_overrides,
        failed_diffs,
        updated_sibling_stamps,
        pending_overrides_to_merge,
    }
}

fn apply_pending_overrides(layer: &mut SharedBaseLayer, pending: &BTreeMap<String, Vec<i64>>) -> bool {
    let mut dirty = false;
    for (diff_key, times) in pending {
        if let Some(set) = layer.overrides_by_diff.get_mut(diff_key) {
            let before = set.len();
            for t in times {
                set.remove(t);
            }
            if set.len() != before {
                dirty = true;
            }
            if set.is_empty() {
                layer.overrides_by_diff.remove(diff_key);
            }
        }
    }
    dirty
}

impl Application {
    pub fn shared_base_apply_to_current(&mut self, leniency_ms: f64, overwrite_overrides: bool) -> Result<SharedBaseApplyResult, String> {
        if self.is_busy() {
            return Err("Wait for the current job to finish first.".into());
        }
        self.record_shared_base_overrides_if_needed();
        let (mapset_root, path, existing) = self.load_base_for_write()?;
        let mut layer = existing.ok_or_else(|| "No Shared Base captured for this mapset yet.".to_string())?;
        let leniency = clamp_leniency(leniency_ms);

        let (key, planned, planned_bodies, skipped_overrides, unmatched_base_moments) = {
            let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
            let key = diff_key(document);
            let diff_overrides = layer.overrides_by_diff.get(&key);
            let diff_rules = layer.rules_by_diff.get(&key).or_else(|| layer.rules_by_diff.get(&key.to_ascii_lowercase())).map(Vec::as_slice).unwrap_or(&[]);
            if layer.moments.is_empty() && diff_rules.is_empty() {
                return Err("No Shared Base captured for this mapset yet.".into());
            }
            for rule in diff_rules {
                let _ = check_rule(rule);
            }
            let effective_moments = apply_base_rules_for_apply(&layer.moments, diff_rules);

            let mut best_by_moment: BTreeMap<usize, BestBaseMomentMatch> = BTreeMap::new();
            let mut skipped_moment_ids: BTreeSet<usize> = BTreeSet::new();
            let mut unmatched_base_moments = 0usize;
            let hitsounds = document.composer.hitsounds();
            let index = ObjectTimeIndex::from_hitsounds(hitsounds);

            for base_moment in &effective_moments {
                let Some((moment_id, matched_ms)) = index.find_nearest(base_moment.time_ms, leniency) else {
                    unmatched_base_moments += 1;
                    continue;
                };

                let is_overridden = diff_overrides.is_some_and(|set| set.contains(&matched_ms) || set.contains(&base_moment.time_ms));
                if is_overridden && !overwrite_overrides {
                    skipped_moment_ids.insert(moment_id.0);
                    continue;
                }

                let mut resolved_hits = Vec::with_capacity(base_moment.hits.len());
                for hit in &base_moment.hits {
                    if let Some(identity) = resolve_sample(&hit.sample) {
                        resolved_hits.push((identity, i32::from(hit.volume.min(100))));
                    }
                }
                if !base_moment.hits.is_empty() && resolved_hits.is_empty() {
                    continue;
                }
                let dist = (hitsounds.moment(moment_id).time().ms() - base_moment.time_ms as f64).abs();
                let replace = best_by_moment.get(&moment_id.0).is_none_or(|(_, prev_dist, _, _, _)| dist < *prev_dist);
                if replace {
                    best_by_moment.insert(moment_id.0, (moment_id, dist, matched_ms, base_moment.time_ms, resolved_hits));
                }
            }

            let planned: Vec<PlannedBaseMoment> =
                best_by_moment.into_values().map(|(id, _, matched_ms, base_ms, hits)| (id, matched_ms, base_ms, hits)).collect();
            let planned_bodies = plan_slider_body_rules(hitsounds, diff_rules, leniency);
            (key, planned, planned_bodies, skipped_moment_ids.len(), unmatched_base_moments)
        };

        let mut touched_lanes: BTreeSet<SampleIdentity> = BTreeSet::new();
        for (_, _, _, hits) in &planned {
            for (lane, _) in hits {
                touched_lanes.insert(lane.clone());
            }
        }

        let applied_moments = planned.len();
        let diff_rules: Vec<BaseRule> =
            layer.rules_by_diff.get(&key).or_else(|| layer.rules_by_diff.get(&key.to_ascii_lowercase())).cloned().unwrap_or_default();
        let mut touched_bodies = Vec::new();
        if !planned.is_empty() || !planned_bodies.is_empty() {
            let document = self.doc_session.document.as_mut().ok_or("Open a difficulty first.")?;
            document.composer.apply("Apply Shared Base", |h| {
                touched_bodies = apply_slider_body_rules(h, &diff_rules, leniency);
                for (moment_id, _, _, hits) in &planned {
                    if let Some(preserved_normal) = apply_moment_hits(h, *moment_id, hits) {
                        touched_lanes.insert(preserved_normal);
                    }
                }
            });
            for lane in &touched_lanes {
                if !document.composer.lanes.contains(lane) {
                    document.composer.lanes.push(lane.clone());
                }
            }
        }

        self.register_slider_body_lanes(&touched_bodies)?;

        if overwrite_overrides && !planned.is_empty() {
            if let Some(set) = layer.overrides_by_diff.get_mut(&key) {
                for (_, matched_ms, base_ms, _) in &planned {
                    set.remove(matched_ms);
                    set.remove(base_ms);
                }
                if set.is_empty() {
                    layer.overrides_by_diff.remove(&key);
                }
            }
            self.keep_base(mapset_root, path, layer.clone());
        }

        self.sync_shared_base_track_from_cache();
        self.sync_audio();
        self.refresh_recovery_edit();

        let status = self.doc_session.document.as_ref().map(|doc| build_status(doc, Some(&layer))).unwrap_or_default();
        self.shell.status = format!(
            "Applied Shared Base to {} {} ({} skipped, {} unmatched).",
            applied_moments,
            if applied_moments == 1 { "moment" } else { "moments" },
            skipped_overrides,
            unmatched_base_moments,
        );
        self.bump_view_revision();
        Ok(SharedBaseApplyResult { applied_moments, skipped_overrides, unmatched_base_moments, status })
    }

    fn register_slider_body_lanes(&mut self, body_indices: &[usize]) -> Result<(), String> {
        if body_indices.is_empty() {
            return Ok(());
        }
        let Some(doc) = self.doc_session.document.as_mut() else {
            return Ok(());
        };
        let hits = doc.composer.history.document();
        let folder = doc.path.parent().ok_or("Missing mapset folder")?.to_path_buf();
        let defaults = &self.shell.preferences.default_samples;
        let defaults_list = crate::pending::sample_folder(defaults);
        for &index in body_indices {
            let Some(body) = hits.bodies().get(index) else {
                continue;
            };
            let playable_lanes = body.playable_lanes();
            for lane in playable_lanes.filter_map(|id| hits.lane(&id)) {
                if !doc.composer.lanes.contains(&lane.identity) {
                    doc.composer.lanes.push(lane.identity.clone());
                }
                let source = lane.plays_as();
                if self.playback.samples.contains_key(&source) {
                    continue;
                }
                match sample_path(lane, &folder, &doc.pending, defaults, &defaults_list)
                    .and_then(|path| dawsu_audio::decode(&path).map_err(|err| err.to_string()))
                {
                    Ok(clip) => {
                        self.playback.samples.insert(source, clip);
                    }
                    Err(error) if !self.shell.warnings.contains(&error) => {
                        self.shell.warnings.push(error);
                        self.editor_view.view_revision = self.editor_view.view_revision.wrapping_add(1);
                    }
                    Err(_) => {}
                }
            }
        }
        Ok(())
    }

    /// Applies the mapset's Shared Base to the currently open difficulty (in memory, 1 Undo step)
    /// and synchronously to every other sibling `.osu` difficulty in the mapset folder.
    #[allow(clippy::disallowed_methods)]
    pub fn shared_base_apply_to_all_diffs(&mut self, leniency_ms: f64, overwrite_overrides: bool) -> Result<SharedBaseApplyAllResult, String> {
        if self.is_busy() {
            return Err("Wait for the current job to finish first.".into());
        }
        let before_history = self.doc_session.document.as_ref().map(|d| d.composer.history.version());
        let current_result = self.shared_base_apply_to_current(leniency_ms, overwrite_overrides)?;
        let after_history = self.doc_session.document.as_ref().map(|d| d.composer.history.version());
        let current_updated = current_result.applied_moments > 0 || before_history != after_history;

        let (mapset_root, path, existing) = self.load_base_for_write()?;
        let mut layer = existing.ok_or_else(|| "No Shared Base captured for this mapset yet.".to_string())?;
        let leniency = clamp_leniency(leniency_ms);
        let (current_path, siblings) = {
            let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
            (document.path.clone(), document.difficulties.clone())
        };
        let current_canon = current_path.canonicalize().unwrap_or_else(|_| current_path.clone());
        let folder_files = current_path.parent().and_then(|p| dawsu_osu_format::list_folder(p).ok()).unwrap_or_default();

        let _guard = crate::original_snapshot::writer(&self.shell.data_root, &mapset_root)?;
        let batch = apply_siblings_batch(&layer, &current_canon, &siblings, &folder_files, self.backups_folder(), leniency, overwrite_overrides);
        for path in &batch.updated_sibling_stamps {
            crate::original_snapshot::record_map(&self.shell.data_root, path, false)?;
        }
        if apply_pending_overrides(&mut layer, &batch.pending_overrides_to_merge) {
            self.keep_base(mapset_root, path, layer.clone());
        }
        if !batch.updated_sibling_stamps.is_empty() {
            self.jobs.async_jobs.shared_base_scan.sibling_cache.invalidate_paths(&batch.updated_sibling_stamps);
            self.request_shared_base_scan(leniency);
        }

        let updated_diffs = usize::from(current_updated) + batch.updated_diffs;
        let skipped_diffs = usize::from(!current_updated) + batch.skipped_diffs;
        let total_applied_moments = current_result.applied_moments + batch.total_applied_moments;
        let total_skipped_overrides = current_result.skipped_overrides + batch.total_skipped_overrides;
        let failed_diffs = batch.failed_diffs;
        let status = self.doc_session.document.as_ref().map(|doc| build_status(doc, Some(&layer))).unwrap_or_default();
        self.shell.status = if failed_diffs.is_empty() {
            format!("Applied Shared Base across {updated_diffs} diff(s) ({total_applied_moments} moments, {total_skipped_overrides} overrides kept).")
        } else {
            format!("Applied Shared Base across {updated_diffs} diff(s) ({total_applied_moments} moments, {} issue(s)).", failed_diffs.len())
        };
        self.bump_view_revision();
        Ok(SharedBaseApplyAllResult { updated_diffs, skipped_diffs, total_applied_moments, total_skipped_overrides, failed_diffs, status })
    }

    #[allow(clippy::disallowed_methods)]
    pub fn spawn_shared_base_apply_all(&mut self, leniency_ms: f64, overwrite_overrides: bool) -> Result<(), String> {
        if self.is_busy() {
            return Err("Wait for the current job to finish first.".into());
        }
        if self.is_stroke_open() {
            return Err("Finish the current edit before applying Shared Base.".into());
        }
        let before_history = self.doc_session.document.as_ref().map(|d| d.composer.history.version());
        let current_result = self.shared_base_apply_to_current(leniency_ms, overwrite_overrides)?;
        let after_history = self.doc_session.document.as_ref().map(|d| d.composer.history.version());
        let current_updated = current_result.applied_moments > 0 || before_history != after_history;

        let (_, base_path, existing) = self.load_base_for_write()?;
        let layer = existing.ok_or_else(|| "No Shared Base captured for this mapset yet.".to_string())?;
        let started_base_revision = self.doc_session.base_layer.cache.layer_revision;
        let leniency = clamp_leniency(leniency_ms);
        let doc_generation = self.doc_session.document_generation;
        let (current_path, siblings) = {
            let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
            (document.path.clone(), document.difficulties.clone())
        };
        let backups_folder = self.backups_folder();

        let (send, recv) = mpsc::channel();
        self.jobs.async_jobs.shared_base_apply_all = Some(recv);
        self.jobs.async_jobs.shared_base_apply_all_result = None;
        self.shell.status = "Applying Shared Base across difficulties…".into();
        self.bump_view_revision();

        let data = self.shell.data_root.clone();
        std::thread::spawn(move || {
            let current_canon = current_path;
            let _guard =
                match current_canon.parent().ok_or_else(|| "Missing mapset folder".to_string()).and_then(|p| crate::original_snapshot::writer(&data, p)) {
                    Ok(g) => g,
                    Err(e) => {
                        let _ = send.send(SharedBaseApplyAllJobOutput {
                            doc_generation,
                            base_path,
                            started_base_revision,
                            updated_sibling_stamps: vec![],
                            pending_overrides_to_merge: Default::default(),
                            outcome: Err(e),
                        });
                        return;
                    }
                };
            let folder_files = current_canon.parent().and_then(|p| dawsu_osu_format::list_folder(p).ok()).unwrap_or_default();
            let batch = apply_siblings_batch(&layer, &current_canon, &siblings, &folder_files, backups_folder, leniency, overwrite_overrides);
            let recorded = batch.updated_sibling_stamps.iter().try_for_each(|p| crate::original_snapshot::record_map(&data, p, false));
            let result = SharedBaseApplyAllResult {
                updated_diffs: usize::from(current_updated) + batch.updated_diffs,
                skipped_diffs: usize::from(!current_updated) + batch.skipped_diffs,
                total_applied_moments: current_result.applied_moments + batch.total_applied_moments,
                total_skipped_overrides: current_result.skipped_overrides + batch.total_skipped_overrides,
                failed_diffs: batch.failed_diffs,
                status: current_result.status,
            };
            let _ = send.send(SharedBaseApplyAllJobOutput {
                doc_generation,
                base_path,
                started_base_revision,
                updated_sibling_stamps: batch.updated_sibling_stamps,
                pending_overrides_to_merge: batch.pending_overrides_to_merge,
                outcome: recorded.map(|()| result),
            });
        });
        Ok(())
    }

    pub fn is_shared_base_applying_all(&self) -> bool {
        self.jobs.async_jobs.shared_base_apply_all.is_some()
    }

    pub fn take_shared_base_apply_all_result(&mut self) -> Option<Result<SharedBaseApplyAllResult, String>> {
        self.jobs.async_jobs.shared_base_apply_all_result.take()
    }

    pub(crate) fn poll_shared_base_apply_all(&mut self) {
        let Some(rx) = self.jobs.async_jobs.shared_base_apply_all.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(output) => {
                self.jobs.async_jobs.shared_base_apply_all = None;
                let mut outcome = output.outcome;
                if !output.pending_overrides_to_merge.is_empty() {
                    let same_cache = self.doc_session.base_layer.cache.base_path.as_ref() == Some(&output.base_path)
                        && self.doc_session.base_layer.cache.layer_revision == output.started_base_revision;
                    let loaded =
                        if same_cache { self.doc_session.base_layer.cache.cached_layer.clone() } else { self.read_layer(&output.base_path).ok().flatten() };
                    if let Some(mut layer) = loaded
                        && apply_pending_overrides(&mut layer, &output.pending_overrides_to_merge)
                    {
                        match save_base(&output.base_path, &layer) {
                            Ok(()) => {
                                self.doc_session.base_layer.unwritten.remove(&output.base_path);
                                if self.doc_session.base_layer.cache.base_path.as_ref() == Some(&output.base_path) {
                                    let mtime = read_mtime(&output.base_path).unwrap_or(None);
                                    let mapset_root = self
                                        .doc_session
                                        .base_layer
                                        .cache
                                        .mapset_root
                                        .clone()
                                        .unwrap_or_else(|| output.base_path.parent().unwrap_or(Path::new("")).to_path_buf());
                                    self.doc_session.base_layer.cache.record_saved(mapset_root, output.base_path.clone(), mtime, layer);
                                }
                            }
                            Err(err) => {
                                if let Ok(res) = &mut outcome {
                                    res.failed_diffs.push(format!("Shared Base metadata could not be saved: {err}"));
                                }
                            }
                        }
                    }
                }
                if !output.updated_sibling_stamps.is_empty() {
                    self.recheck_mapset_peeks();
                    self.jobs.async_jobs.shared_base_scan.sibling_cache.invalidate_paths(&output.updated_sibling_stamps);
                    if output.doc_generation == self.doc_session.document_generation {
                        let leniency = self.jobs.async_jobs.shared_base_scan.desired_leniency_ms;
                        self.request_shared_base_scan(leniency);
                    }
                }
                if let Ok(res) = &mut outcome {
                    if let Some(doc) = self.doc_session.document.as_ref() {
                        res.status = build_status(doc, self.doc_session.base_layer.cache.cached_layer.as_ref());
                    }
                    self.shell.status = if res.failed_diffs.is_empty() {
                        format!(
                            "Applied Shared Base across {} diff(s) ({} moments, {} overrides kept).",
                            res.updated_diffs, res.total_applied_moments, res.total_skipped_overrides
                        )
                    } else {
                        format!(
                            "Applied Shared Base across {} diff(s) ({} moments, {} issue(s)).",
                            res.updated_diffs,
                            res.total_applied_moments,
                            res.failed_diffs.len()
                        )
                    };
                } else if let Err(err) = &outcome {
                    self.shell.status = err.clone();
                }
                self.jobs.async_jobs.shared_base_apply_all_result = Some(outcome);
                self.bump_view_revision();
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.jobs.async_jobs.shared_base_apply_all = None;
                // It may have written some of the difficulties.
                self.recheck_mapset_peeks();
                self.shell.status = "Shared Base apply worker stopped unexpectedly.".into();
                self.jobs.async_jobs.shared_base_apply_all_result = Some(Err("Shared Base apply worker stopped unexpectedly.".into()));
                self.bump_view_revision();
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
}
