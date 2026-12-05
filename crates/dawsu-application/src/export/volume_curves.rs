//! Export's volume step: the legacy Shared Base "Scale" volume envelopes (moved here from
//! `export.rs` unchanged).

use crate::output::WritePlan;
use crate::{Application, ExportOptions};
use dawsu_hitsounding::volume_envelope::{VolumeEnvelope, apply_envelope_to_osu};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

/// Pre-write verification errors per planned file, as `WritePlan::verify_and_finalize` takes them.
pub(super) type EnvelopeErrors = HashMap<PathBuf, (Option<f64>, String)>;

/// The Scale envelopes an Export reads on the UI thread.
pub(super) struct Envelopes {
    shared: VolumeEnvelope,
    by_diff: BTreeMap<String, VolumeEnvelope>,
}

impl Application {
    /// The shared and per-difficulty Scale envelopes, when "Apply volume envelope" is on.
    pub(super) fn export_envelopes(&self, options: &ExportOptions) -> Envelopes {
        let shared_envelope = if options.apply_volume_envelope {
            self.shared_base_volume_envelope(None)
        } else {
            VolumeEnvelope::default()
        };
        let diff_envelopes: BTreeMap<String, VolumeEnvelope> = if options.apply_volume_envelope {
            options
                .targets
                .iter()
                .filter_map(|t| {
                    let name = t.file_name()?.to_string_lossy().to_ascii_lowercase();
                    let env = self.shared_base_volume_envelope(Some(&name));
                    (!env.is_empty()).then_some((name, env))
                })
                .collect()
        } else {
            BTreeMap::new()
        };
        Envelopes { shared: shared_envelope, by_diff: diff_envelopes }
    }
}

/// Applies the Scale envelopes to every planned file (Export worker).
pub(super) fn apply(
    plan: &mut WritePlan,
    envelopes: &Envelopes,
    options: &ExportOptions,
    cancel: &dyn Fn() -> bool,
) -> Result<EnvelopeErrors, String> {
    let (shared_envelope, diff_envelopes) = (&envelopes.shared, &envelopes.by_diff);
    let mut pre_envelope_errors: EnvelopeErrors = HashMap::new();
    if options.apply_volume_envelope {
        let mut total_env_changes = 0usize;
        let folder_with_writes = plan.folder_listing_after_writes();
        for planned_file in &mut plan.files {
            let key = planned_file
                .path
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let env = diff_envelopes.get(&key).filter(|e| !e.is_empty()).unwrap_or(shared_envelope);
            if !env.is_empty() {
                let (patched, changed) = apply_envelope_to_osu(&planned_file.file, env);
                if changed > 0 {
                    let pre_bytes = planned_file.file.to_bytes();
                    let pre_expected = planned_file.expected_hitsounds().cloned();
                    if let Some(ref pre_exp) = pre_expected
                        && let Err(mismatch) =
                            dawsu_hitsounding::verify_compiled_osu(&pre_bytes, pre_exp, &folder_with_writes)
                    {
                        let msg = mismatch.time_ms.map_or_else(
                            || mismatch.detail.clone(),
                            |t| format!("Pre-curve mismatch at {t:.0} ms: {}", mismatch.detail),
                        );
                        pre_envelope_errors.insert(planned_file.path.clone(), (mismatch.time_ms, msg));
                    }
                    planned_file.replace_file(patched);
                    total_env_changes += changed;
                    let post_bytes = planned_file.file.to_bytes();
                    let post_read = dawsu_osu_format::OsuFile::read(post_bytes);
                    match dawsu_hitsounding::decompile(&post_read.file, &folder_with_writes, cancel, &mut |_, _| {}) {
                        dawsu_hitsounding::Decompiled::Done(post_hits) => {
                            if let Some(ref pre_exp) = pre_expected
                                && let Err(mismatch) = dawsu_hitsounding::verify_envelope_preserved(pre_exp, &post_hits)
                            {
                                let msg = mismatch.time_ms.map_or_else(
                                    || mismatch.detail.clone(),
                                    |t| format!("Volume curve mismatch at {t:.0} ms: {}", mismatch.detail),
                                );
                                pre_envelope_errors
                                    .entry(planned_file.path.clone())
                                    .or_insert((mismatch.time_ms, msg));
                            }
                            planned_file.set_verify_hitsounds(post_hits);
                        }
                        dawsu_hitsounding::Decompiled::UnsupportedMode { mode } => {
                            pre_envelope_errors.entry(planned_file.path.clone()).or_insert_with(|| {
                                (None, format!("Volume curve output parsed as unsupported game mode {mode}."))
                            });
                        }
                        dawsu_hitsounding::Decompiled::Cancelled => {
                            return Err("Export preview cancelled.".into());
                        }
                    }
                }
            }
        }
        if total_env_changes > 0 {
            plan.details.push(format!(
                "Applied master volume curve ({total_env_changes} green-line update(s), 0 extra sample mixes)."
            ));
        }
    }
    Ok(pre_envelope_errors)
}
