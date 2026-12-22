//! Keysound bounce preview, export payload parsing, WAV/OGG encoding, and collision-safe writing.

use super::render::render_manifest_clips;
use super::staged::CreatedKeysoundsGuard;
use super::{KEYSOUND_RENDER_RATE, summary};
use crate::Application;
use crate::bounce_plan::{BounceAudioFormat, encode_vorbis_ogg, uniform_batch_normalize};
use crate::pending::{Ledger, PendingSample};
use dawsu_audio::AudioClip;
use dawsu_foundation::digest::sha256_hex;
use dawsu_foundation::safe_write::{self, BackupPolicy, replace};
use dawsu_keysounding::generate::{GeneratePlan, plan_generate_keysounds};
use dawsu_keysounding::model::ExportSettings;
use dawsu_osu_format::{check_map_path, find_case_insensitive, list_folder};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) fn preview_bounce(app: &mut Application, payload: &Value) -> Result<Value, String> {
    app.keysound.bounce_cancel.reset();
    let cancel = app.keysound.bounce_cancel.clone();
    let (plan, base_bytes, is_ogg) = {
        let document = app.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let settings = export_settings_from_payload(payload);
        let file_name = document.path.file_name().and_then(|n| n.to_str()).unwrap_or("map.osu");
        let plan = plan_generate_keysounds(&app.keysound.keysounds.document, &document.file, file_name, &settings);
        let base_bytes = document.path.parent().map(mapset_disk_bytes).unwrap_or(0);
        let is_ogg = settings.sample_extension.eq_ignore_ascii_case("ogg");
        (plan, base_bytes, is_ogg)
    };
    let apply_batch_norm = resolve_apply_batch_norm(payload);
    let raw_clips = render_manifest_clips(app, &plan.manifest, &cancel)?;
    let preview = crate::keysound_export::build_keysounds_preview_value(&plan, raw_clips, base_bytes, apply_batch_norm, is_ogg, &cancel)?;
    let mut out = summary(app);
    out["bouncePreview"] = preview;
    Ok(out)
}

pub(crate) fn export_settings_from_payload_pub(payload: &Value) -> ExportSettings {
    export_settings_from_payload(payload)
}

pub(crate) fn resolve_apply_batch_norm_pub(payload: &Value) -> bool {
    resolve_apply_batch_norm(payload)
}

pub(crate) fn mapset_disk_bytes_pub(folder: &Path) -> u64 {
    mapset_disk_bytes(folder)
}

pub(crate) fn prepare_and_write_wavs_pub(
    folder: &Path,
    backup_root: &Path,
    plan: &mut GeneratePlan,
    raw_clips: Vec<Vec<f32>>,
    pending_taken: &BTreeSet<String>,
    ledger: Option<&Ledger>,
    apply_batch_norm: bool,
) -> Result<(Vec<String>, CreatedKeysoundsGuard), String> {
    prepare_and_write_wavs(folder, backup_root, plan, raw_clips, pending_taken, ledger, apply_batch_norm)
}

pub(super) fn resolve_apply_batch_norm(payload: &Value) -> bool {
    payload.get("normalize").and_then(|v| v.as_bool()).unwrap_or(true)
}

pub(super) fn export_settings_from_payload(payload: &Value) -> ExportSettings {
    let mut settings = ExportSettings::default();
    if let Some(v) = payload.get("velocityBuckets").and_then(|v| v.as_u64()) {
        settings.velocity_buckets = v.clamp(1, 16) as u8;
    }
    if let Some(d) = payload.get("durationBucketMs").and_then(|v| v.as_f64())
        && d.is_finite()
        && d >= 10.0
    {
        settings.duration_bucket_ms = d.clamp(10.0, 2000.0);
    }
    if let Some(fc) = payload.get("flattenChords").and_then(|v| v.as_bool()) {
        settings.flatten_chords = fc;
    }
    if let Some(fmt) = payload.get("format").and_then(|v| v.as_str()) {
        settings.sample_extension = if fmt == "ogg_vorbis" || fmt == "ogg" { "ogg".to_string() } else { "wav".to_string() };
    }
    settings
}

fn mapset_disk_bytes(folder: &Path) -> u64 {
    crate::osz_budget::mapset_osz_uncompressed_bytes(folder)
}

pub(crate) fn encode_clip_wav(clip: &AudioClip) -> Vec<u8> {
    let channels = clip.channels.max(1) as u16;
    let sample_rate = clip.sample_rate.max(1);
    let data_bytes = (clip.samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    let byte_rate = sample_rate * u32::from(channels) * 2;
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    let block_align = channels * 2;
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for &sample in &clip.samples {
        let clamped = sample.clamp(-1.0, 1.0);
        let pcm = (clamped * 32767.0).round() as i16;
        wav.extend_from_slice(&pcm.to_le_bytes());
    }
    wav
}

pub(crate) fn numbered_sample_name(filename: &str, suffix: u32) -> String {
    if suffix <= 1 {
        return filename.to_string();
    }
    match filename.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}_{suffix}.{ext}"),
        None => format!("{filename}_{suffix}"),
    }
}

pub(crate) fn candidate_stem_taken_elsewhere(candidate: &str, reserved_names: &BTreeSet<String>, disk_files: &[String]) -> bool {
    let lower = candidate.to_ascii_lowercase();
    let (stem, current_ext) = lower.rsplit_once('.').unwrap_or((lower.as_str(), ""));
    ["wav", "ogg", "mp3"].iter().any(|ext| {
        let probe = format!("{stem}.{ext}");
        reserved_names.contains(&probe) || (*ext != current_ext && find_case_insensitive(disk_files, &probe).is_some())
    })
}

#[allow(clippy::disallowed_methods)]
pub(super) fn prepare_and_write_wavs(
    folder: &Path,
    backup_root: &Path,
    plan: &mut GeneratePlan,
    mut raw_clips: Vec<Vec<f32>>,
    pending_taken: &BTreeSet<String>,
    ledger: Option<&Ledger>,
    apply_batch_norm: bool,
) -> Result<(Vec<String>, CreatedKeysoundsGuard), String> {
    let disk_files = list_folder(folder).map_err(|e| e.to_string())?;
    let ledger_hashes: BTreeMap<String, String> =
        ledger.map(Ledger::strict_entries).transpose()?.unwrap_or_default().into_iter().map(|entry| (entry.name.to_ascii_lowercase(), entry.sha256)).collect();
    let mut reserved_names = pending_taken.clone();
    let mut renames: BTreeMap<String, String> = BTreeMap::new();
    type PendingKeysoundWrite = (String, Vec<u8>, String, Option<Vec<u8>>);
    let mut to_write: Vec<PendingKeysoundWrite> = Vec::new();

    if apply_batch_norm {
        let is_ogg_batch = plan.manifest.first().is_some_and(|e| e.filename.to_ascii_lowercase().ends_with(".ogg"));
        let target_dbfs = if is_ogg_batch { BounceAudioFormat::OggVorbis.target_peak_dbfs() } else { BounceAudioFormat::Wav16.target_peak_dbfs() };
        let _ = uniform_batch_normalize(&mut raw_clips, target_dbfs);
    }

    for clip in &mut raw_clips {
        dawsu_audio::hit_start::cut_leading_silence(clip, 2);
    }

    for (entry, samples) in plan.manifest.iter().zip(raw_clips) {
        let is_ogg = entry.filename.to_ascii_lowercase().ends_with(".ogg");
        let wav_bytes = if is_ogg {
            encode_vorbis_ogg(&samples, KEYSOUND_RENDER_RATE)?
        } else {
            let clip = AudioClip { samples, channels: 2, sample_rate: KEYSOUND_RENDER_RATE };
            encode_clip_wav(&clip)
        };
        let digest = sha256_hex(&wav_bytes);

        let chosen = (1u32..)
            .find_map(|suffix| {
                let candidate = numbered_sample_name(&entry.filename, suffix);
                if let Err(e) = check_map_path(&candidate) {
                    return Some(Err(crate::refusals::file_name(&e)));
                }
                let lower = candidate.to_ascii_lowercase();
                if reserved_names.contains(&lower) {
                    return None;
                }
                if let Some(existing_name) = find_case_insensitive(&disk_files, &candidate) {
                    let existing_path = folder.join(existing_name);
                    if let Ok(existing_bytes) = std::fs::read(&existing_path) {
                        let existing_sha = sha256_hex(&existing_bytes);
                        if existing_sha == digest {
                            return Some(Ok((existing_name.to_string(), None)));
                        }
                        if ledger_hashes.get(&existing_name.to_ascii_lowercase()).is_some_and(|recorded| recorded == &existing_sha) {
                            return Some(Ok((existing_name.to_string(), Some((wav_bytes.clone(), digest.clone(), Some(existing_bytes))))));
                        }
                    }
                    return None;
                }
                let direct_path = folder.join(&candidate);
                if direct_path.symlink_metadata().is_ok() {
                    if let Ok(existing_bytes) = std::fs::read(&direct_path) {
                        let existing_sha = sha256_hex(&existing_bytes);
                        if existing_sha == digest {
                            return Some(Ok((candidate, None)));
                        }
                        if ledger_hashes.get(&lower).is_some_and(|recorded| recorded == &existing_sha) {
                            return Some(Ok((candidate, Some((wav_bytes.clone(), digest.clone(), Some(existing_bytes))))));
                        }
                    }
                    return None;
                }
                if candidate_stem_taken_elsewhere(&candidate, &reserved_names, &disk_files) {
                    return None;
                }
                Some(Ok((candidate, Some((wav_bytes.clone(), digest.clone(), None)))))
            })
            .ok_or_else(|| format!("No free sample filename for {}", entry.filename))??;

        let (chosen_name, write_payload) = chosen;
        reserved_names.insert(chosen_name.to_ascii_lowercase());
        if chosen_name != entry.filename {
            renames.insert(entry.filename.clone(), chosen_name.clone());
        }
        if let Some((bytes, sha256, prior)) = write_payload {
            to_write.push((chosen_name, bytes, sha256, prior));
        }
    }

    let ledger_entries: Vec<PendingSample> = to_write.iter().map(|(name, _, sha256, _)| PendingSample { name: name.clone(), sha256: sha256.clone() }).collect();
    plan.remap_sample_filenames(&renames);
    let data = backup_root.parent().ok_or("Missing Keysounds data folder")?;
    let mut guard = CreatedKeysoundsGuard::begin(data, folder, ledger, &ledger_entries, plan)?;
    let mut written_names = Vec::with_capacity(to_write.len());
    let policy = BackupPolicy::new(backup_root.to_path_buf(), 20);
    for (name, bytes, _, prior) in to_write {
        let wav_path = folder.join(&name);
        if let Some(ref old_bytes) = prior {
            match replace(&wav_path, old_bytes, &bytes, &policy).map_err(|e| format!("Updating {name}: {e}"))? {
                dawsu_foundation::safe_write::WriteOutcome::Saved { .. } => {}
                dawsu_foundation::safe_write::WriteOutcome::ChangedOnDisk => {
                    return Err(format!("{name} changed on disk during write. Try again."));
                }
            }
        } else {
            safe_write::create(&wav_path, &bytes).map_err(|e| format!("Writing {name}: {e}"))?;
        }
        guard.published();
        written_names.push(name);
    }

    Ok((written_names, guard))
}
