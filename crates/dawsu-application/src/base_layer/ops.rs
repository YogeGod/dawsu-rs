use super::rules::{capture_moments, check_rule};
use super::scan::{build_status, compute_diff_projections};
use super::{BaseRule, DiffProjectionTab, SHARED_BASE_VERSION, SharedBaseLayer, SharedBaseStatus, diff_key, diff_label};
use crate::Application;
use dawsu_hitsounding::volume_envelope::VolumeEnvelope;
use std::collections::BTreeMap;

impl Application {
    pub fn shared_base_enabled(&self) -> bool {
        self.doc_session.base_layer.track.is_some()
    }

    pub fn shared_base_status(&self) -> SharedBaseStatus {
        let Some(document) = self.doc_session.document.as_ref() else {
            return SharedBaseStatus::default();
        };
        build_status(document, self.doc_session.base_layer.cache.cached_layer.as_ref())
    }

    pub fn shared_base_set_enabled(&mut self, enabled: bool) -> Result<SharedBaseStatus, String> {
        if self.is_busy() {
            return Err("Wait for the current job to finish first.".into());
        }
        self.record_shared_base_overrides()?;
        let (mapset_root, path, existing) = self.load_base_for_write()?;
        let mut layer = existing.unwrap_or_default();
        layer.enabled = enabled;
        self.save_base_and_update_cache(mapset_root, path, layer.clone())?;
        self.sync_shared_base_track_from_cache();
        self.bump_view_revision();
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        Ok(build_status(document, Some(&layer)))
    }

    pub fn shared_base_capture_current(&mut self) -> Result<SharedBaseStatus, String> {
        if self.is_busy() {
            return Err("Wait for the current job to finish first.".into());
        }
        let (moments, label, key) = {
            let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
            (capture_moments(document.composer.hitsounds()), diff_label(document), diff_key(document))
        };
        let (mapset_root, path, existing) = self.load_base_for_write()?;
        let mut layer = existing.unwrap_or_default();
        layer.version = SHARED_BASE_VERSION;
        layer.enabled = true;
        layer.source_difficulty = Some(label.clone());
        layer.moments = moments;
        layer.overrides_by_diff.remove(&key);
        self.save_base_and_update_cache(mapset_root, path, layer.clone())?;
        self.sync_shared_base_track_from_cache();
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let status = build_status(document, Some(&layer));
        self.shell.status =
            format!("Captured {} Shared Base {} from {}.", status.base_moment_count, if status.base_moment_count == 1 { "moment" } else { "moments" }, label,);
        self.bump_view_revision();
        Ok(status)
    }

    pub fn shared_base_clear_current_overrides(&mut self) -> Result<SharedBaseStatus, String> {
        if self.is_busy() {
            return Err("Wait for the current job to finish first.".into());
        }
        let key = {
            let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
            diff_key(document)
        };
        let (mapset_root, path, Some(mut layer)) = self.load_base_for_write()? else {
            return Ok(SharedBaseStatus::default());
        };
        if layer.overrides_by_diff.remove(&key).is_some() {
            self.save_base_and_update_cache(mapset_root, path, layer.clone())?;
            self.bump_view_revision();
        }
        self.sync_shared_base_track_from_cache();
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        Ok(build_status(document, Some(&layer)))
    }

    pub fn shared_base_clear(&mut self) -> Result<SharedBaseStatus, String> {
        if self.is_busy() {
            return Err("Wait for the current job to finish first.".into());
        }
        let (mapset_root, path) = self.shared_base_location()?;
        self.delete_base_and_update_cache(mapset_root, path)?;
        self.doc_session.base_layer.track = None;
        self.shell.status = "Cleared Shared Base for this mapset.".into();
        self.bump_view_revision();
        Ok(SharedBaseStatus::default())
    }

    /// Returns the non-destructive per-difficulty Shared Base rules for the open difficulty (or
    /// `diff_file` if specified).
    pub fn shared_base_rules(&self, diff_file: Option<&str>) -> Vec<BaseRule> {
        let Some(document) = self.doc_session.document.as_ref() else {
            return Vec::new();
        };
        let Some(layer) = self.doc_session.base_layer.cache.cached_layer.as_ref() else {
            return Vec::new();
        };
        let key = diff_file.map(str::to_ascii_lowercase).unwrap_or_else(|| diff_key(document).to_ascii_lowercase());
        layer.rules_by_diff.get(&key).or_else(|| diff_file.and_then(|d| layer.rules_by_diff.get(d))).cloned().unwrap_or_default()
    }

    /// Appends a non-destructive per-difficulty rule (`MuteLane`, `ReplaceLane`, `AddHit`,
    /// `RemoveHit`, or `SliderBody`) to the open difficulty (or named `diff_file`).
    pub fn shared_base_add_rule(&mut self, diff_file: Option<&str>, rule: BaseRule) -> Result<Vec<BaseRule>, String> {
        if self.is_busy() {
            return Err("Wait for the current job to finish first.".into());
        }
        check_rule(&rule)?;
        let key = {
            let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
            diff_file.map(str::to_ascii_lowercase).unwrap_or_else(|| diff_key(document).to_ascii_lowercase())
        };
        let (mapset_root, path, existing) = self.load_base_for_write()?;
        let mut layer = existing.unwrap_or_default();
        layer.version = SHARED_BASE_VERSION;
        let rules = layer.rules_by_diff.entry(key).or_default();
        if !rules.contains(&rule) {
            rules.push(rule);
        }
        let result = rules.clone();
        self.save_base_and_update_cache(mapset_root, path, layer)?;
        self.shell.status = format!("Added per-difficulty lane rule ({} total).", result.len());
        self.bump_view_revision();
        Ok(result)
    }

    /// Removes the per-difficulty rule at `index` for the open difficulty (or named `diff_file`).
    pub fn shared_base_remove_rule(&mut self, diff_file: Option<&str>, index: usize) -> Result<Vec<BaseRule>, String> {
        if self.is_busy() {
            return Err("Wait for the current job to finish first.".into());
        }
        let key = {
            let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
            diff_file.map(str::to_ascii_lowercase).unwrap_or_else(|| diff_key(document).to_ascii_lowercase())
        };
        let (mapset_root, path, Some(mut layer)) = self.load_base_for_write()? else {
            return Ok(Vec::new());
        };
        let remaining = if let Some(rules) = layer.rules_by_diff.get_mut(&key) {
            if index < rules.len() {
                rules.remove(index);
            }
            let out = rules.clone();
            if rules.is_empty() {
                layer.rules_by_diff.remove(&key);
            }
            out
        } else {
            Vec::new()
        };
        self.save_base_and_update_cache(mapset_root, path, layer)?;
        self.bump_view_revision();
        Ok(remaining)
    }

    /// Reads the shared or per-difficulty green-line-only master volume envelope.
    pub fn shared_base_volume_envelope(&self, diff_file: Option<&str>) -> VolumeEnvelope {
        if self.doc_session.document.is_none() {
            return VolumeEnvelope::default();
        }
        let Some(layer) = self.doc_session.base_layer.cache.cached_layer.as_ref() else {
            return VolumeEnvelope::default();
        };
        if let Some(diff) = diff_file {
            let key = diff.to_ascii_lowercase();
            if let Some(env) = layer.volume_envelopes_by_diff.get(&key).or_else(|| layer.volume_envelopes_by_diff.get(diff)) {
                return env.clone();
            }
        }
        layer.volume_envelope.clone()
    }

    /// The volume curve for all difficulties, and those of single ones by their lower-case file names.
    pub(crate) fn shared_base_volume_envelopes(&self) -> (VolumeEnvelope, BTreeMap<String, VolumeEnvelope>) {
        let layer = self.doc_session.base_layer.cache.cached_layer.as_ref().filter(|_| self.doc_session.document.is_some());
        layer.map(|layer| (layer.volume_envelope.clone(), layer.volume_envelopes_by_diff.clone())).unwrap_or_default()
    }

    /// Whether the difficulty has a volume curve of its own, also a cleared one.
    pub fn shared_base_has_own_volume_envelope(&self, diff_file: &str) -> bool {
        let layer = self.doc_session.base_layer.cache.cached_layer.as_ref();
        layer.is_some_and(|layer| layer.volume_envelopes_by_diff.contains_key(&diff_file.to_ascii_lowercase()))
    }

    /// Saves a green-line-only master volume envelope (shared when `diff_file` is `None`, or
    /// per-difficulty when `diff_file` is `Some`). An empty one of a difficulty is kept while the
    /// shared one has points, so that it wins over them.
    pub fn shared_base_set_volume_envelope(&mut self, diff_file: Option<&str>, envelope: VolumeEnvelope) -> Result<VolumeEnvelope, String> {
        if self.is_busy() {
            return Err("Wait for the current job to finish first.".into());
        }
        let (mapset_root, path, existing) = self.load_base_for_write()?;
        let mut layer = existing.unwrap_or_default();
        layer.version = SHARED_BASE_VERSION;
        let normalized = VolumeEnvelope::new(envelope.points);
        if let Some(diff) = diff_file {
            let key = diff.to_ascii_lowercase();
            if normalized.is_empty() && layer.volume_envelope.is_empty() {
                layer.volume_envelopes_by_diff.remove(&key);
            } else {
                layer.volume_envelopes_by_diff.insert(key, normalized.clone());
            }
        } else {
            layer.volume_envelope = normalized.clone();
            if normalized.is_empty() {
                layer.volume_envelopes_by_diff.retain(|_, own| !own.is_empty());
            }
        }
        self.save_base_and_update_cache(mapset_root, path, layer)?;
        self.record_output_save(if normalized.is_empty() {
            "Cleared master volume curve.".into()
        } else {
            format!("Saved master volume curve ({} point(s)).", normalized.points.len())
        });
        Ok(normalized)
    }

    /// Projects the Shared Base (or open difficulty's hits when no base exists yet) live across
    /// every `.osu` difficulty in the mapset from memory (`BaseLayerCache` + `SiblingObjectCache`).
    pub fn shared_base_diff_projections(&self, leniency_ms: f64) -> Vec<DiffProjectionTab> {
        let Some(document) = self.doc_session.document.as_ref() else {
            return Vec::new();
        };
        let default_layer = SharedBaseLayer::default();
        let layer = self.doc_session.base_layer.cache.cached_layer.as_ref().unwrap_or(&default_layer);
        compute_diff_projections(document, layer, &self.jobs.async_jobs.shared_base_scan.sibling_cache, leniency_ms)
    }
}
