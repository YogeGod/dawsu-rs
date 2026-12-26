//! Exports Keysounds piano-roll notes directly as singular audio files staged into the open
//! difficulty (`Pending` + `register_samples` + one-step Undo `Composer::add_batch_with_volumes`)
//! so they appear immediately as individual sample lanes and hits in the Hitsounds tab.

use crate::Application;
use crate::async_jobs::KeysoundsBounceWorkerDone;
use crate::bounce_plan::{BounceAudioFormat, BounceCancelToken, calculate_osz_budget, encode_vorbis_ogg, uniform_batch_normalize};
use crate::keysound_ops::note_loudness;
use crate::keysound_session::{
    KEYSOUND_RENDER_RATE, PreparedKeysoundRenderJob, candidate_stem_taken_elsewhere, encode_clip_wav, export_settings_from_payload, numbered_sample_name,
    prepare_keysound_render_job, render_manifest_clips, render_manifest_clips_standalone, resolve_apply_batch_norm, summary as keysounds_summary_json,
    warn_about_missing_samples,
};
use dawsu_audio::AudioClip;
use dawsu_audio_instruments::SampleInstrument;
use dawsu_editor_composer::{BatchHit, BatchOptions, Policy};
use dawsu_foundation::SampleIdentity;
use dawsu_foundation::digest::sha256_hex;
use dawsu_keysounding::SampleManifestEntry;
use dawsu_keysounding::generate::{GeneratePlan, SingularExportPlan, plan_export_singular_hitsounds};
use dawsu_osu_format::{check_map_path, find_case_insensitive, list_folder};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

pub(crate) fn is_hitsound_export_kind(kind: &str) -> bool {
    matches!(kind, "preview_singular_bounce" | "export_keysounds_to_hitsounds")
}

/// Computes preview metadata (per-sample size, duration, peak, silence, and `.osz` budget) for any
/// keysound bounce manifest.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_manifest_preview_value(
    manifest: &[SampleManifestEntry],
    source_notes: usize,
    unsynced_notes: usize,
    mut raw_clips: Vec<Vec<f32>>,
    base_bytes: u64,
    apply_batch_norm: bool,
    is_ogg: bool,
    cancel: &BounceCancelToken,
) -> Result<Value, String> {
    for clip in &mut raw_clips {
        dawsu_audio::hit_start::cut_leading_silence(clip, 2);
    }
    let target_dbfs = if is_ogg { BounceAudioFormat::OggVorbis.target_peak_dbfs() } else { BounceAudioFormat::Wav16.target_peak_dbfs() };
    let silent_indices = if apply_batch_norm {
        uniform_batch_normalize(&mut raw_clips, target_dbfs).silent_clip_indices
    } else {
        raw_clips
            .iter()
            .enumerate()
            .filter(|(_, c)| c.iter().fold(0.0f32, |a, &b| a.max(b.abs())) < crate::bounce_plan::SILENT_PEAK_THRESHOLD)
            .map(|(i, _)| i)
            .collect()
    };
    let mut bounced_bytes = 0u64;
    let mut samples_json = Vec::with_capacity(manifest.len());
    let exact_ogg_preview = is_ogg && manifest.len() <= 8;
    for (idx, entry) in manifest.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err("Render cancelled.".into());
        }
        let bytes = if exact_ogg_preview {
            encode_vorbis_ogg(&raw_clips[idx], KEYSOUND_RENDER_RATE).map(|b| b.len() as u64).unwrap_or(0)
        } else if is_ogg {
            let dur_sec = raw_clips[idx].len() as f64 / (2.0 * f64::from(KEYSOUND_RENDER_RATE));
            (dur_sec * 16_000.0).round().max(1_400.0) as u64
        } else {
            44 + (raw_clips[idx].len() as u64) * 2
        };
        bounced_bytes = bounced_bytes.saturating_add(bytes);
        let silent = silent_indices.contains(&idx);
        let peak = raw_clips[idx].iter().fold(0.0f32, |a, &b| a.max(b.abs()));
        let peak_dbfs = if peak > 1e-6 { 20.0 * peak.log10() } else { -99.0 };
        let dur_ms = ((raw_clips[idx].len() as f64 / (2.0 * f64::from(KEYSOUND_RENDER_RATE))) * 1000.0).round() as u32;
        samples_json.push(json!({
            "filename": entry.filename,
            "durationMs": dur_ms,
            "peakDbfs": peak_dbfs,
            "usageCount": entry.usage_count,
            "silent": silent,
            "bytes": bytes,
            "pitches": entry.chord_pitches,
        }));
    }
    let budget = calculate_osz_budget(base_bytes, bounced_bytes);
    Ok(json!({
        "sourceNotes": source_notes,
        "unsyncedNotes": unsynced_notes,
        "baseBytes": base_bytes,
        "bouncedBytes": bounced_bytes,
        "budget": budget,
        "samples": samples_json,
        "normalized": apply_batch_norm,
    }))
}

pub(crate) fn build_keysounds_preview_value(
    plan: &GeneratePlan,
    raw_clips: Vec<Vec<f32>>,
    base_bytes: u64,
    apply_batch_norm: bool,
    is_ogg: bool,
    cancel: &BounceCancelToken,
) -> Result<Value, String> {
    build_manifest_preview_value(&plan.manifest, plan.sync.synced.len(), plan.sync.unsynced.len(), raw_clips, base_bytes, apply_batch_norm, is_ogg, cancel)
}

/// Prepared singular export artifact waiting on the UI thread to stage into `doc.pending`
/// and commit into the open difficulty's `Composer` as one Undo step.
pub(crate) struct StagedHitsoundExport {
    pub(crate) doc_generation: u64,
    pub(crate) open_path: PathBuf,
    pub(crate) plan: SingularExportPlan,
    pub(crate) to_stage: Vec<(String, Vec<u8>)>,
    pub(crate) decoded_clips: Vec<(String, Arc<AudioClip>)>,
    pub(crate) newly_loaded_sf: Vec<(PathBuf, Arc<SampleInstrument>)>,
    /// The tracks whose files an SF2 or SFZ file played.
    pub(crate) soundfont_tracks: BTreeSet<u64>,
}

struct ExportPrep {
    generation: u64,
    open_path: PathBuf,
    folder: PathBuf,
    pending_hashes: BTreeMap<String, (String, String)>,
    pending_taken: BTreeSet<String>,
    plan: SingularExportPlan,
    render_job: PreparedKeysoundRenderJob,
    apply_batch_norm: bool,
    is_ogg: bool,
    base_bytes: u64,
}

fn prepare_singular_export(app: &mut Application, payload: &Value, preview_only: bool) -> Result<ExportPrep, String> {
    if !preview_only && (app.jobs.busy || app.is_stroke_open()) {
        return Err("Finish the current operation before exporting to Hitsounds.".into());
    }
    let mut settings = export_settings_from_payload(payload);
    settings.flatten_chords = false;
    let apply_batch_norm = resolve_apply_batch_norm(payload);
    let generation = app.doc_session.document_generation;
    let (open_path, folder, pending_taken, pending_hashes) = {
        let document = app.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let open_path = document.path.clone();
        let folder = document.path.parent().ok_or("Active beatmap has no parent folder.")?.to_path_buf();
        let pending_hashes: BTreeMap<String, (String, String)> =
            document.pending.files().map(|f| (f.name.to_ascii_lowercase(), (f.name.clone(), f.sha256.clone()))).collect();
        (open_path, folder, document.pending.taken_names(), pending_hashes)
    };
    let plan = plan_export_singular_hitsounds(&app.keysound.keysounds.document, &settings);
    if !preview_only && plan.placements.is_empty() {
        return Err("No audible notes to export on any Keysounds track.".into());
    }
    let is_ogg = settings.sample_extension.eq_ignore_ascii_case("ogg");
    let base_bytes = if preview_only { crate::osz_budget::mapset_osz_uncompressed_bytes(&folder) } else { 0 };
    let render_job = prepare_keysound_render_job(app, &plan.manifest)?;
    Ok(ExportPrep { generation, open_path, folder, pending_hashes, pending_taken, plan, render_job, apply_batch_norm, is_ogg, base_bytes })
}

pub(crate) type StagedSingularRender = (Vec<(String, Vec<u8>)>, Vec<(String, Arc<AudioClip>)>);

#[allow(clippy::disallowed_methods)]
pub(crate) fn stage_rendered_singular_samples(
    folder: &Path,
    plan: &mut SingularExportPlan,
    mut raw_clips: Vec<Vec<f32>>,
    pending_taken: &BTreeSet<String>,
    pending_hashes: &BTreeMap<String, (String, String)>,
    apply_batch_norm: bool,
) -> Result<StagedSingularRender, String> {
    let disk_files = list_folder(folder).map_err(|e| e.to_string())?;
    let mut reserved_names = pending_taken.clone();
    let mut renames: BTreeMap<String, String> = BTreeMap::new();
    let mut to_stage: Vec<(String, Vec<u8>)> = Vec::new();
    let mut decoded_clips: Vec<(String, Arc<AudioClip>)> = Vec::new();

    if apply_batch_norm && !raw_clips.is_empty() {
        let is_ogg_batch = plan.manifest.first().is_some_and(|e| e.filename.to_ascii_lowercase().ends_with(".ogg"));
        let target_dbfs = if is_ogg_batch { BounceAudioFormat::OggVorbis.target_peak_dbfs() } else { BounceAudioFormat::Wav16.target_peak_dbfs() };
        let _ = uniform_batch_normalize(&mut raw_clips, target_dbfs);
    }

    for clip in &mut raw_clips {
        dawsu_audio::hit_start::cut_leading_silence(clip, 2);
    }

    for (entry, samples) in plan.manifest.iter().zip(raw_clips) {
        let is_ogg = entry.filename.to_ascii_lowercase().ends_with(".ogg");
        let bytes = if is_ogg {
            encode_vorbis_ogg(&samples, KEYSOUND_RENDER_RATE)?
        } else {
            let clip = AudioClip { samples: samples.clone(), channels: 2, sample_rate: KEYSOUND_RENDER_RATE };
            encode_clip_wav(&clip)
        };
        let digest = sha256_hex(&bytes);
        let audio_clip = Arc::new(AudioClip { samples, channels: 2, sample_rate: KEYSOUND_RENDER_RATE });

        let chosen = (1u32..)
            .find_map(|suffix| {
                let candidate = numbered_sample_name(&entry.filename, suffix);
                if let Err(e) = check_map_path(&candidate) {
                    return Some(Err(crate::refusals::file_name(&e)));
                }
                let lower = candidate.to_ascii_lowercase();
                if let Some((pending_name, pending_sha)) = pending_hashes.get(&lower) {
                    if *pending_sha == digest {
                        return Some(Ok((pending_name.clone(), false)));
                    }
                    return None;
                }
                if reserved_names.contains(&lower) {
                    return None;
                }
                if let Some(existing_name) = find_case_insensitive(&disk_files, &candidate) {
                    let existing_path = folder.join(existing_name);
                    if let Ok(existing_bytes) = std::fs::read(&existing_path)
                        && sha256_hex(&existing_bytes) == digest
                    {
                        return Some(Ok((existing_name.to_string(), false)));
                    }
                    return None;
                }
                let direct_path = folder.join(&candidate);
                if direct_path.symlink_metadata().is_ok() {
                    if let Ok(existing_bytes) = std::fs::read(&direct_path)
                        && sha256_hex(&existing_bytes) == digest
                    {
                        return Some(Ok((candidate, false)));
                    }
                    return None;
                }
                if candidate_stem_taken_elsewhere(&candidate, &reserved_names, &disk_files) {
                    return None;
                }
                Some(Ok((candidate, true)))
            })
            .ok_or_else(|| format!("No free sample filename for {}", entry.filename))??;

        let (chosen_name, needs_stage) = chosen;
        reserved_names.insert(chosen_name.to_ascii_lowercase());
        if chosen_name != entry.filename {
            renames.insert(entry.filename.clone(), chosen_name.clone());
        }
        decoded_clips.push((chosen_name.clone(), audio_clip));
        if needs_stage {
            to_stage.push((chosen_name, bytes));
        }
    }

    plan.remap_sample_filenames(&renames);
    Ok((to_stage, decoded_clips))
}

/// Executes background worker for `preview_singular_bounce` or `export_keysounds_to_hitsounds`.
pub(crate) fn spawn_keysounds_hitsound_export(app: &mut Application, payload: &Value, preview_only: bool) -> Result<(), String> {
    let prep = prepare_singular_export(app, payload, preview_only)?;
    app.keysound.bounce_cancel.reset();
    let cancel = app.keysound.bounce_cancel.clone();
    let (send, recv) = mpsc::channel();
    app.jobs.async_jobs.keysounds_bounce = Some(recv);
    app.jobs.async_jobs.keysounds_bounce_result = None;
    app.bump_view_revision();

    std::thread::spawn(move || {
        let outcome = (|| -> Result<KeysoundsBounceWorkerDone, String> {
            let (raw_clips, newly_loaded_sf) = render_manifest_clips_standalone(&prep.render_job, &cancel)?;
            if cancel.is_cancelled() {
                return Err("Render cancelled.".into());
            }
            if preview_only {
                let mut preview = build_manifest_preview_value(
                    &prep.plan.manifest,
                    prep.plan.placements.len(),
                    0,
                    raw_clips,
                    prep.base_bytes,
                    prep.apply_batch_norm,
                    prep.is_ogg,
                    &cancel,
                )?;
                preview["targetFile"] = json!({
                    "mode": "hitsounds",
                    "name": "Hitsounds tab (singular audio files)",
                    "exists": false,
                    "isOpen": false,
                });
                Ok(KeysoundsBounceWorkerDone::Preview { generation: prep.generation, preview, newly_loaded_sf })
            } else {
                let mut plan = prep.plan;
                let (to_stage, decoded_clips) =
                    stage_rendered_singular_samples(&prep.folder, &mut plan, raw_clips, &prep.pending_taken, &prep.pending_hashes, prep.apply_batch_norm)?;
                if cancel.is_cancelled() {
                    return Err("Render cancelled.".into());
                }
                Ok(KeysoundsBounceWorkerDone::ExportedHitsounds(Box::new(StagedHitsoundExport {
                    doc_generation: prep.generation,
                    open_path: prep.open_path,
                    plan,
                    to_stage,
                    decoded_clips,
                    newly_loaded_sf,
                    soundfont_tracks: prep.render_job.soundfont_tracks(),
                })))
            }
        })();
        let _ = send.send(outcome);
    });
    Ok(())
}

/// Commits staged singular sample bytes + `Composer` hits into the open document on the UI thread.
pub(crate) fn commit_staged_hitsound_export(app: &mut Application, stage: StagedHitsoundExport) -> Result<Value, String> {
    let StagedHitsoundExport { doc_generation, open_path, plan, to_stage, decoded_clips, newly_loaded_sf, soundfont_tracks } = stage;
    for (path, inst) in newly_loaded_sf {
        app.keysound.keysound_history.soundfont_cache.entry(path).or_insert(inst);
    }
    let still_valid = app.doc_session.document_generation == doc_generation && app.doc_session.document.as_ref().is_some_and(|d| d.path == open_path);
    if !still_valid {
        return Err("Active difficulty changed while exporting keysounds to Hitsounds.".into());
    }
    if app.jobs.busy || app.is_stroke_open() {
        return Err("Finish the current operation before committing exported hitsounds.".into());
    }

    let staged_count = to_stage.len();
    let mut added_names: Vec<String> = Vec::with_capacity(staged_count);
    {
        let doc = app.doc_session.document.as_mut().ok_or("Open a difficulty first.")?;
        for (name, bytes) in to_stage {
            if let Err(err) = doc.pending.add(&name, &bytes) {
                for added in &added_names {
                    doc.pending.release(added);
                }
                return Err(err);
            }
            added_names.push(name);
        }
    }

    let additions: Vec<(String, Arc<AudioClip>)> = {
        let doc = app.doc_session.document.as_ref().expect("open document");
        decoded_clips
            .into_iter()
            .filter(|(name, _)| {
                let id = SampleIdentity::File(name.clone());
                !app.playback.samples.contains_key(&id) || doc.composer.hitsounds().lane(&id).is_none()
            })
            .collect()
    };
    app.register_samples(additions, false);

    let batch_hits: Vec<BatchHit> = plan
        .placements
        .iter()
        .map(|p| BatchHit { time: p.time_ms.round().max(0.0), lane: SampleIdentity::File(p.filename.clone()), strength: f64::from(p.velocity), grid: None })
        .collect();
    // The file already sounds as loud as the velocity it was rendered at. The hit only makes up the difference.
    let rendered_at: BTreeMap<&str, u8> = plan.manifest.iter().map(|entry| (entry.filename.as_str(), entry.velocity)).collect();
    let volumes: Vec<Option<i32>> = plan
        .placements
        .iter()
        .map(|p| {
            let rendered = rendered_at.get(p.filename.as_str()).copied().unwrap_or(127);
            let loudness = |velocity| note_loudness(velocity, soundfont_tracks.contains(&p.track_id));
            Some((loudness(p.velocity) / loudness(rendered) * 100.0).round().clamp(1.0, 100.0) as i32)
        })
        .collect();
    let target_lanes: BTreeSet<SampleIdentity> = batch_hits.iter().map(|h| h.lane.clone()).collect();

    let added_hits = {
        let doc = app.doc_session.document.as_mut().expect("open document");
        let composer = &mut doc.composer;
        composer.history.update_external(|hits| {
            for lane in &target_lanes {
                if hits.is_lane_hidden(lane) {
                    hits.set_lane_hidden(lane, false);
                }
            }
        });
        for lane in &target_lanes {
            if !composer.lanes.contains(lane) {
                composer.lanes.push(lane.clone());
            }
        }
        let report = composer
            .add_batch_with_volumes(
                "Export keysounds to Hitsounds",
                &batch_hits,
                &BatchOptions {
                    object_ms: 2.0,
                    dedupe_ms: 0.5,
                    shift_ms: 0.0,
                    range: None,
                    policy: Policy::Classic { filter_grid: false, include_unmatched: true },
                },
                &volumes,
            )
            .map_err(|e| format!("Could not add exported keysounds to Hitsounds: {e:?}"))?;
        report.added.len()
    };

    app.refresh_recovery_edit();
    app.sync_audio();
    let warnings = warn_about_missing_samples(app, &plan.manifest);
    app.shell.status = format!(
        "Exported {} singular {} ({} {} added to Hitsounds).",
        plan.manifest.len(),
        if plan.manifest.len() == 1 { "file" } else { "files" },
        added_hits,
        if added_hits == 1 { "hit" } else { "hits" }
    );
    app.bump_view_revision();

    let file_names: Vec<String> = plan.manifest.iter().map(|e| e.filename.clone()).collect();
    let mut out = keysounds_summary_json(app);
    out["exportedHitsounds"] = json!({
        "fileCount": plan.manifest.len(),
        "stagedCount": staged_count,
        "hitCount": added_hits,
        "laneCount": target_lanes.len(),
        "fileNames": file_names,
        "warnings": warnings,
    });
    Ok(out)
}

/// Synchronous handler for `preview_singular_bounce` and `export_keysounds_to_hitsounds` actions.
pub(crate) fn handle_export_action(app: &mut Application, kind: &str, payload: &Value) -> Result<Value, String> {
    let preview_only = kind == "preview_singular_bounce";
    let mut prep = prepare_singular_export(app, payload, preview_only)?;
    app.keysound.bounce_cancel.reset();
    let cancel = app.keysound.bounce_cancel.clone();
    let raw_clips = render_manifest_clips(app, &prep.plan.manifest, &cancel)?;
    if cancel.is_cancelled() {
        return Err("Render cancelled.".into());
    }
    if preview_only {
        let mut preview = build_manifest_preview_value(
            &prep.plan.manifest,
            prep.plan.placements.len(),
            0,
            raw_clips,
            prep.base_bytes,
            prep.apply_batch_norm,
            prep.is_ogg,
            &cancel,
        )?;
        preview["targetFile"] = json!({
            "mode": "hitsounds",
            "name": "Hitsounds tab (singular audio files)",
            "exists": false,
            "isOpen": false,
        });
        let mut out = keysounds_summary_json(app);
        out["bouncePreview"] = preview;
        return Ok(out);
    }

    let (to_stage, decoded_clips) =
        stage_rendered_singular_samples(&prep.folder, &mut prep.plan, raw_clips, &prep.pending_taken, &prep.pending_hashes, prep.apply_batch_norm)?;
    commit_staged_hitsound_export(
        app,
        StagedHitsoundExport {
            doc_generation: prep.generation,
            open_path: prep.open_path,
            plan: prep.plan,
            to_stage,
            decoded_clips,
            newly_loaded_sf: Vec::new(),
            soundfont_tracks: prep.render_job.soundfont_tracks(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_hitsounding::Decompiled;
    use dawsu_test_support::Scratch;
    use std::fs;
    use std::time::{Duration, Instant};

    fn poll_until_idle(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy && Instant::now() < deadline {
            app.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn export_keysounds_to_hitsounds_adds_singular_lanes_and_hits_in_one_undo_step_then_saves() {
        let scratch = Scratch::new("ks-export-hitsounds");
        let map_dir = scratch.path("mapset");
        fs::create_dir_all(&map_dir).unwrap();
        let map_path = map_dir.join("Artist - Song (Mapper) [Hard].osu");
        let osu = "osu file format v14\r\n[General]\r\nMode:0\r\n[Metadata]\r\nArtist:Artist\r\nTitle:Song\r\nCreator:Mapper\r\nVersion:Hard\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n256,192,2250,1,0,0:0:0:0:\r\n";
        fs::write(&map_path, osu.as_bytes()).unwrap();

        let mut app = Application::with_data_root(scratch.path("data"));
        app.request_open(map_path.clone());
        poll_until_idle(&mut app);

        let tid = app.keysounds_add_track("Lead", None);
        app.keysounds_action(&json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1250.0, "pitch": 60, "velocity": 100 })).unwrap();
        app.keysounds_action(&json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1250.0, "pitch": 64, "velocity": 100 })).unwrap();
        app.keysounds_action(&json!({ "kind": "add_note", "trackId": tid, "startMs": 2250.0, "endMs": 2500.0, "pitch": 67, "velocity": 80 })).unwrap();

        let out = handle_export_action(&mut app, "export_keysounds_to_hitsounds", &json!({ "format": "wav16" })).unwrap();
        let info = &out["exportedHitsounds"];
        assert_eq!(info["fileCount"], 3);
        assert_eq!(info["hitCount"], 3);
        assert_eq!(info["laneCount"], 3);

        // Files staged in `pending` (not dumped prematurely on disk), and Hitsounds lanes + hits exist immediately.
        let file_names: Vec<String> = info["fileNames"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        for name in &file_names {
            assert!(!map_dir.join(name).exists(), "staged file {name} must wait until Ctrl+S Save");
            let doc = app.document().unwrap();
            assert!(doc.pending.get(name).is_some(), "pending must hold {name}");
            let id = SampleIdentity::File(name.clone());
            assert!(doc.composer.hitsounds().lane(&id).is_some(), "Hitsounds tab must contain lane {name}");
            assert!(doc.composer.lanes.contains(&id));
        }

        // Single Undo removes all 3 hits together.
        app.command("undo");
        {
            let doc = app.document().unwrap();
            let hits_left: usize = file_names
                .iter()
                .map(|n| {
                    let id = SampleIdentity::File(n.clone());
                    doc.composer.hitsounds().moments().iter().filter(|m| m.has_hit(&id)).count()
                })
                .sum();
            assert_eq!(hits_left, 0, "1-step Undo must remove all exported keysound hits");
        }
        app.command("redo");

        // Saving writes compiled/mixed osu! sample files atomically into mapset folder cleanly.
        app.save();
        poll_until_idle(&mut app);
        assert_eq!(app.shell.status, "Saved with backup");
        assert!(!app.save_review_pending());
        let saved_osu = fs::read(&map_path).unwrap();
        let disk_files = list_folder(&map_dir).unwrap();
        let wav_count = disk_files.iter().filter(|n| n.ends_with(".wav")).count();
        assert_eq!(wav_count, 2, "Save must write 2 compiled WAVs (1000 ms chord + 2250 ms solo): disk={disk_files:?}");
        let parsed = dawsu_osu_format::OsuFile::read(saved_osu).file;
        let dec = dawsu_hitsounding::decompile(&parsed, &disk_files, &|| false, &mut |_, _| {});
        let Decompiled::Done(placed) = dec else {
            panic!("expected Decompiled::Done");
        };
        assert!(placed.moments().iter().any(|m| (m.time().ms() - 1000.0).abs() <= 1.0));
        assert!(placed.moments().iter().any(|m| (m.time().ms() - 2250.0).abs() <= 1.0));
    }

    #[test]
    fn a_quiet_note_is_as_quiet_in_the_hitsounds_as_in_the_roll() {
        // 64 is a step of its own with 16 buckets, the most that the export takes. With one bucket both notes share a file.
        for (buckets, files, volumes) in [(16, 2, [100, 100]), (1, 1, [100, 50])] {
            let scratch = Scratch::new("ks-export-quiet");
            let map_dir = scratch.path("mapset");
            fs::create_dir_all(&map_dir).unwrap();
            let map_path = map_dir.join("Map.osu");
            let osu = "osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n256,192,2250,1,0,0:0:0:0:\r\n";
            fs::write(&map_path, osu).unwrap();
            let mut app = Application::with_data_root(scratch.path("data"));
            app.request_open(map_path);
            poll_until_idle(&mut app);
            let tid = app.keysounds_add_track("Lead", None);
            for (start, velocity) in [(1000.0, 127), (2250.0, 64)] {
                let note = json!({ "kind": "add_note", "trackId": tid, "startMs": start, "endMs": start + 250.0, "pitch": 60, "velocity": velocity });
                app.keysounds_action(&note).unwrap();
            }

            let out = handle_export_action(&mut app, "export_keysounds_to_hitsounds", &json!({ "format": "wav16", "velocityBuckets": buckets })).unwrap();
            assert_eq!(out["exportedHitsounds"]["fileCount"], files);
            let moments = app.document().unwrap().composer.hitsounds().moments();
            let [loud, quiet] = [1000.0, 2250.0].map(|time: f64| {
                let mut hits = moments.iter().filter(|m| (m.time().ms() - time).abs() < 1.0).flat_map(|m| m.hits().map(move |lane| (m, lane)));
                let (moment, lane) = hits.find(|(_, lane)| matches!(lane, SampleIdentity::File(_))).expect("the exported hit");
                let peak = app.playback.samples[lane].samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
                (moment.hit_volume(lane), peak)
            });
            assert_eq!([loud.0, quiet.0], volumes, "volumes of the hits with {buckets} buckets");
            let heard = |(volume, peak): (i32, f32)| volume as f32 * peak;
            let ratio = heard(quiet) / heard(loud);
            assert!((ratio - 0.5).abs() < 0.02, "the quiet note plays at {ratio} of the loud one with {buckets} buckets");
        }
    }

    #[test]
    fn a_quiet_note_of_an_sfz_is_as_quiet_in_the_hitsounds_as_in_the_roll() {
        let peak = |clip: &AudioClip| clip.samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
        // Not velocity 8 with one bucket: osu! has no hits below 5 %.
        for (buckets, low) in [(16, 64), (1, 64), (16, 8)] {
            // What a key of a MIDI keyboard plays at this velocity.
            let on_a_key = (low as f32 / 127.0).powf(1.5);
            let scratch = Scratch::new("ks-export-quiet-sfz");
            let map_dir = scratch.path("mapset");
            fs::create_dir_all(&map_dir).unwrap();
            let map_path = map_dir.join("Map.osu");
            let osu = "osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n256,192,2250,1,0,0:0:0:0:\r\n";
            fs::write(&map_path, osu).unwrap();
            let tone: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.03).sin() * 0.7).collect();
            dawsu_audio_instruments::write_wav_i16(&scratch.path("tone.wav"), &tone, KEYSOUND_RENDER_RATE, None).unwrap();
            let sfz = scratch.path("Piano.sfz");
            fs::write(&sfz, "<region> key=60 sample=tone.wav\n").unwrap();
            let mut app = Application::with_data_root(scratch.path("data"));
            app.request_open(map_path);
            poll_until_idle(&mut app);
            app.set_keysounds_playback(true);
            let tid = app.keysounds_add_track("Piano", None);
            app.keysounds_action(&json!({ "kind": "load_soundfont", "trackId": tid, "path": sfz.to_string_lossy() })).unwrap();
            for (start, velocity) in [(1000.0, 127), (2250.0, low)] {
                let note = json!({ "kind": "add_note", "trackId": tid, "startMs": start, "endMs": start + 250.0, "pitch": 60, "velocity": velocity });
                app.keysounds_action(&note).unwrap();
            }

            crate::keysound_ops::settle_cue_clips(&app);
            let cues = crate::keysound_ops::scheduled_keysound_cues(&app);
            let [loud, quiet] = [1000.0, 2250.0].map(|time| {
                let cue = cues.iter().find(|cue| cue.at_ms == time).expect("the note in the roll");
                peak(&cue.clip) * cue.gain
            });
            let roll = quiet / loud;

            handle_export_action(&mut app, "export_keysounds_to_hitsounds", &json!({ "format": "wav16", "velocityBuckets": buckets })).unwrap();
            let moments = app.document().unwrap().composer.hitsounds().moments();
            let [loud, quiet] = [1000.0, 2250.0].map(|time: f64| {
                let mut hits = moments.iter().filter(|m| (m.time().ms() - time).abs() < 1.0).flat_map(|m| m.hits().map(move |lane| (m, lane)));
                let (moment, lane) = hits.find(|(_, lane)| matches!(lane, SampleIdentity::File(_))).expect("the exported hit");
                peak(&app.playback.samples[lane]) * moment.hit_volume(lane) as f32
            });
            let hitsounds = quiet / loud;
            assert!(
                (roll - on_a_key).abs() < 0.01 && (hitsounds - on_a_key).abs() < 0.01,
                "with {buckets} buckets a note of velocity {low} plays at {roll} of the loud one in the roll and at {hitsounds} in the hitsounds, on a key at {on_a_key}"
            );
        }
    }
}
