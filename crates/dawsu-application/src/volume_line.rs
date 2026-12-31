//! In-editor continuous volume line mode (`Per-note` | `Line` toggle in the bottom Volume lane).
//!
//! Derives a stepped `VolumeEnvelope` from the
//! open difficulty's current moment volumes, and applies edited envelopes back across moments in
//! one Undo step using uniform moment volumes (`Hitsounds::set_volume`) so sibling sounds at each
//! timestamp share one volume and never trigger `VolumesDiffer` WAV mixes.

use crate::Application;
use dawsu_hitsounding::volume_envelope::{CurveKind, MAX_ENVELOPE_VOLUME, MIN_ENVELOPE_VOLUME, VolumeEnvelope, VolumePoint};
use dawsu_hitsounding::{Hitsounds, MomentId};
use std::collections::HashMap;
use std::convert::Infallible;
use std::hash::{Hash, Hasher};

/// Tracks exact `VolumeEnvelope` control points across `EditHistory` Undo/Redo steps for the open
/// difficulty without losing user-placed nodes (including nodes between hits) or resurrecting
/// stale envelopes after unrelated edits.
#[derive(Default)]
pub(crate) struct EditorVolumeLineHistory {
    doc_generation: u64,
    envelopes: HashMap<u64, (VolumeEnvelope, u64, bool)>,
}

impl EditorVolumeLineHistory {
    pub(crate) fn on_save_generation_bump(&mut self, prev_gen: u64, next_gen: u64) {
        if self.doc_generation == prev_gen {
            self.doc_generation = next_gen;
        }
    }

    fn get(&self, doc_generation: u64, cursor: u64, fp: u64) -> Option<&VolumeEnvelope> {
        if self.doc_generation != doc_generation {
            return None;
        }
        self.envelopes.get(&cursor).and_then(|(env, saved_fp, _)| (*saved_fp == fp).then_some(env))
    }

    fn get_for_save(&self, doc_generation: u64, cursor: u64, fp: u64) -> Option<&VolumeEnvelope> {
        if self.doc_generation != doc_generation {
            return None;
        }
        self.envelopes.get(&cursor).and_then(|(env, saved_fp, edited)| (*edited && *saved_fp == fp).then_some(env))
    }

    fn record_step(&mut self, doc_generation: u64, before: (u64, VolumeEnvelope, u64), after: (u64, VolumeEnvelope, u64)) {
        let (before_cursor, before_env, before_fp) = before;
        let (after_cursor, after_env, after_fp) = after;
        if self.doc_generation != doc_generation {
            self.doc_generation = doc_generation;
            self.envelopes.clear();
        }
        self.envelopes.retain(|&k, _| k <= before_cursor);
        self.envelopes.entry(before_cursor).or_insert((before_env, before_fp, false));
        self.envelopes.insert(after_cursor, (after_env, after_fp, true));
    }
}

/// Returns the `.osu` compile base with any edited Volume Line applied as green lines in
/// `[TimingPoints]` (Step = green line at node; Ramp = green lines across ramp hits;
/// per-object volumes cleared to 0 so `compile()` writes per-object volumes only for Per-note edits).
pub(crate) fn compile_base_for_save(doc: &crate::Document) -> dawsu_osu_format::OsuFile {
    match &doc.volume_line_envelope {
        Some(env) if !env.is_empty() => dawsu_hitsounding::volume_envelope::apply_absolute_envelope_to_osu(&doc.compile_base, env).0,
        _ => doc.compile_base.clone(),
    }
}

fn volume_fingerprint(hits: &Hitsounds) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    hits.moments().len().hash(&mut h);
    for m in hits.moments() {
        if m.hits().next().is_some() {
            (m.time().ms().round() as i64).hash(&mut h);
            m.volume().hash(&mut h);
            m.reference_volume().hash(&mut h);
            m.has_hit_volume_overrides().hash(&mut h);
        }
    }
    hits.bodies().len().hash(&mut h);
    for b in hits.bodies() {
        (b.start().ms().round() as i64).hash(&mut h);
        b.volume().hash(&mut h);
    }
    h.finish()
}

/// Derives a stepped `VolumeEnvelope` from all non-empty moments of `hits`.
pub fn derive_volume_line(hits: &Hitsounds) -> VolumeEnvelope {
    let mut samples: Vec<(i64, u32)> = hits
        .moments()
        .iter()
        .filter(|m| m.hits().next().is_some())
        .map(|m| (m.time().ms().round() as i64, m.reference_volume().clamp(MIN_ENVELOPE_VOLUME as i32, MAX_ENVELOPE_VOLUME as i32) as u32))
        .collect();
    if samples.is_empty() {
        return VolumeEnvelope::default();
    }
    samples.sort_by_key(|(t, _)| *t);
    let mut deduped: Vec<(i64, u32)> = Vec::with_capacity(samples.len());
    for (t, v) in samples {
        if let Some(last) = deduped.last_mut()
            && last.0 == t
        {
            last.1 = v;
        } else {
            deduped.push((t, v));
        }
    }
    // Keep both ends of a plateau so a mapper can start a ramp at its last hit.
    // Dropping even a collinear volume change would extend the previous hold over it.
    let mut points = Vec::new();
    for (i, &(time_ms, volume)) in deduped.iter().enumerate() {
        if i > 0 && i + 1 < deduped.len() && deduped[i - 1].1 == volume && deduped[i + 1].1 == volume {
            continue;
        }
        points.push(VolumePoint { time_ms, volume, curve: CurveKind::Step });
    }
    VolumeEnvelope::new(points)
}

impl Application {
    /// Toggles the bottom volume controller panel between Per-note bars (`false`) and Line (`true`).
    pub fn set_volume_lane_line_mode(&mut self, line: bool) {
        if self.shell.preferences.volume_lane_line_mode == line {
            return;
        }
        self.shell.preferences.volume_lane_line_mode = line;
        self.save_preferences();
    }

    /// Current control-point envelope shown in the editor's Volume Line mode.
    /// Returns the recorded envelope when the open document, undo cursor, and moment volumes match,
    /// else derives a clean envelope directly from the open difficulty's current moment volumes.
    pub fn editor_volume_line(&self) -> VolumeEnvelope {
        let Some(doc) = self.doc_session.document.as_ref() else {
            return VolumeEnvelope::default();
        };
        let cursor = doc.composer.history.evicted() + doc.composer.history.position() as u64;
        let fp = volume_fingerprint(doc.composer.hitsounds());
        if let Some(env) = self.editor_view.editor_volume_line.get(self.doc_session.document_generation, cursor, fp) {
            return env.clone();
        }
        derive_volume_line(doc.composer.hitsounds())
    }

    /// Snaps a Volume Line click or drag timestamp to a nearby hit object first (so unsnapped
    /// objects near a beat grid line receive the volume point directly instead of landing behind
    /// them on the grid line), falling back to the active editor snap when no object is nearby.
    pub fn snap_volume_line_ms(&self, raw_ms: f64, ms_per_px: f64, bypass_snap: bool) -> i64 {
        let duration = self.duration_ms();
        let clamped = if raw_ms.is_finite() { raw_ms.clamp(0.0, duration) } else { 0.0 };
        if bypass_snap {
            return (clamped.round() as i64).max(0);
        }
        let grid_ms = self.snap_playhead_ms(clamped, false);
        let Some(doc) = self.doc_session.document.as_ref() else {
            return (grid_ms.round() as i64).max(0);
        };
        let moments = doc.composer.hitsounds().moments();
        let raw_reach = (8.0 * ms_per_px.max(0.0)).clamp(5.0, 12.0);
        let grid_dist = (clamped - grid_ms).abs();
        if let Some(t) = moments
            .iter()
            .filter(|m| m.hits().next().is_some())
            .map(|m| (m.time().ms(), (m.time().ms() - clamped).abs()))
            .filter(|&(_, d)| d <= raw_reach && (d <= 5.0 || d < grid_dist))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(t, _)| t)
        {
            return (t.round() as i64).max(0);
        }
        if let Some(t) = moments
            .iter()
            .filter(|m| m.hits().next().is_some())
            .map(|m| (m.time().ms(), (m.time().ms() - grid_ms).abs(), (m.time().ms() - clamped).abs()))
            .filter(|&(_, dg, _)| dg <= 5.0)
            .min_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.total_cmp(&b.2)))
            .map(|(t, _, _)| t)
        {
            return (t.round() as i64).max(0);
        }
        (grid_ms.round() as i64).max(0)
    }

    /// Applies `envelope` across all non-empty moments of the open difficulty in a single Undo step,
    /// assigning uniform moment volumes (clearing per-hit overrides so default hitsounds never trigger
    /// `VolumesDiffer` WAV mixes) and keeping slider body volumes aligned with their heads.
    pub fn apply_editor_volume_line(&mut self, envelope: VolumeEnvelope, label: &str) -> bool {
        if self.jobs.busy || self.is_stroke_open() {
            return false;
        }
        let normalized = VolumeEnvelope::new(envelope.points);
        let before_env = self.editor_volume_line();
        let Some(doc) = self.doc_session.document.as_mut() else {
            return false;
        };
        let before_cursor = doc.composer.history.evicted() + doc.composer.history.position() as u64;
        let before_fp = volume_fingerprint(doc.composer.hitsounds());
        let floor = i32::from(MIN_ENVELOPE_VOLUME as u16);
        let eval = |ms: f64| if normalized.is_empty() { 100 } else { normalized.at(ms.round()).round().clamp(f64::from(floor), 100.0) as i32 };
        let body_targets: Vec<(usize, i32)> = doc.composer.hitsounds().bodies().iter().enumerate().map(|(idx, b)| (idx, eval(b.start().ms()))).collect();
        let targets: Vec<(usize, i32)> = doc
            .composer
            .hitsounds()
            .moments()
            .iter()
            .enumerate()
            .filter(|(_, m)| m.hits().next().is_some())
            .map(|(idx, m)| (idx, eval(m.time().ms())))
            .collect();
        // Default mode: the line sets the skin hits; a kept hit on another lane keeps its own volume.
        let default_mode = doc.composer.default_hitsound_mode;
        let needs_edit = targets.iter().any(|&(idx, target)| {
            let hits = doc.composer.hitsounds();
            let m = hits.moment(MomentId(idx));
            if default_mode {
                let skin = dawsu_editor_composer::default_mode::volume_targets(hits, MomentId(idx), None);
                return m.volume() != target || skin.iter().any(|lane| m.hit_volume(lane) != target);
            }
            m.has_hit_volume_overrides() || m.volume() != target
        }) || body_targets.iter().any(|&(idx, target)| doc.composer.hitsounds().bodies()[idx].volume() != target);
        if !needs_edit && normalized == before_env {
            return true;
        }
        let _ = doc.composer.history.apply(label, true, |hits| {
            if needs_edit {
                for &(idx, target) in &body_targets {
                    if hits.bodies()[idx].volume() != target {
                        hits.set_body_volume(idx, target);
                    }
                }
                for &(idx, target) in &targets {
                    if default_mode {
                        dawsu_editor_composer::default_mode::set_default_volume(hits, MomentId(idx), None, target);
                    } else {
                        hits.set_volume(MomentId(idx), target);
                    }
                }
            }
            Ok::<_, Infallible>(())
        });
        let after_cursor = doc.composer.history.evicted() + doc.composer.history.position() as u64;
        let after_fp = volume_fingerprint(doc.composer.hitsounds());
        doc.volume_line_envelope = Some(normalized.clone());
        if needs_edit {
            self.sync_audio();
            self.refresh_recovery_edit();
        }
        self.editor_view.editor_volume_line.record_step(
            self.doc_session.document_generation,
            (before_cursor, before_env, before_fp),
            (after_cursor, normalized, after_fp),
        );
        self.bump_view_revision();
        true
    }

    pub(crate) fn sync_document_volume_line(&mut self) {
        let Some(doc) = self.doc_session.document.as_mut() else { return };
        let cursor = doc.composer.history.evicted() + doc.composer.history.position() as u64;
        let fp = volume_fingerprint(doc.composer.hitsounds());
        doc.volume_line_envelope = self.editor_view.editor_volume_line.get_for_save(self.doc_session.document_generation, cursor, fp).cloned();
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/volume_line.rs"]
mod tests;
