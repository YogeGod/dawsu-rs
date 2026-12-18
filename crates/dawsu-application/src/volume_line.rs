//! In-editor continuous volume line mode (`Per-note` | `Line` toggle in the bottom Volume lane).
//!
//! Derives a faithful piecewise `VolumeEnvelope` (`Step` plateaus and `Linear` ramps) from the
//! open difficulty's current moment volumes, and applies edited envelopes back across moments in
//! one Undo step using uniform moment volumes (`Hitsounds::set_volume`) so sibling sounds at each
//! timestamp share one volume and never trigger `VolumesDiffer` WAV mixes.

use crate::Application;
use dawsu_hitsounding::volume_envelope::{CurveKind, MAX_ENVELOPE_VOLUME, MIN_ENVELOPE_VOLUME, VolumeEnvelope, VolumePoint};
use dawsu_hitsounding::{Hitsounds, MomentId};
use std::collections::HashMap;
use std::convert::Infallible;
use std::hash::{Hash, Hasher};

const MAX_DERIVED_POINTS: usize = 64;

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

/// Derives a simplified continuous `VolumeEnvelope` from all non-empty moments of `hits`.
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
    if deduped.len() == 1 {
        return VolumeEnvelope::new(vec![VolumePoint { time_ms: deduped[0].0, volume: deduped[0].1, curve: CurveKind::Step }]);
    }

    // Keep plateau corners (start and end of constant-volume runs) plus any varying points, then
    // simplify linearly within increasing tolerances until point count <= MAX_DERIVED_POINTS.
    let mut simplified = simplify_samples(&deduped, 1.5);
    let mut tol = 3.0;
    while simplified.len() > MAX_DERIVED_POINTS && tol <= 25.0 {
        simplified = simplify_samples(&deduped, tol);
        tol *= 1.6;
    }
    if simplified.len() > MAX_DERIVED_POINTS {
        let step = (simplified.len() / (MAX_DERIVED_POINTS - 1)).max(2);
        let mut capped: Vec<(i64, u32)> = simplified.iter().step_by(step).copied().collect();
        if let Some(&last) = simplified.last()
            && capped.last().copied() != Some(last)
        {
            capped.push(last);
        }
        simplified = capped;
    }

    let points: Vec<VolumePoint> = simplified
        .iter()
        .enumerate()
        .map(|(i, &(time_ms, volume))| {
            let curve = match simplified.get(i + 1) {
                Some(&(_, next_vol)) if next_vol == volume => CurveKind::Step,
                Some(_) => CurveKind::Linear,
                None => CurveKind::Step,
            };
            VolumePoint { time_ms, volume, curve }
        })
        .collect();
    VolumeEnvelope::new(points)
}

fn simplify_samples(samples: &[(i64, u32)], tol: f64) -> Vec<(i64, u32)> {
    // Preserve plateau corners before running Ramer-Douglas-Peucker so flat holds stay flat.
    let mut corners = vec![false; samples.len()];
    corners[0] = true;
    corners[samples.len() - 1] = true;
    for i in 1..(samples.len() - 1) {
        let prev = samples[i - 1].1;
        let cur = samples[i].1;
        let next = samples[i + 1].1;
        if (prev == cur && cur != next) || (prev != cur && cur == next) {
            corners[i] = true;
        }
    }
    let mut keep = corners;
    let mut start = 0usize;
    for i in 1..samples.len() {
        if keep[i] {
            if i > start + 1 {
                rdp_mark(&samples[start..=i], tol, &mut keep[start..=i]);
            }
            start = i;
        }
    }
    samples.iter().enumerate().filter_map(|(i, pt)| keep[i].then_some(*pt)).collect()
}

fn rdp_mark(slice: &[(i64, u32)], tol: f64, keep: &mut [bool]) {
    if slice.len() <= 2 {
        return;
    }
    let (t0, v0) = (slice[0].0 as f64, f64::from(slice[0].1));
    let (t1, v1) = (slice[slice.len() - 1].0 as f64, f64::from(slice[slice.len() - 1].1));
    let span = (t1 - t0).max(1.0);
    let mut max_err = 0.0f64;
    let mut max_idx = 0usize;
    for (i, &(t, v)) in slice.iter().enumerate().skip(1).take(slice.len() - 2) {
        let k = ((t as f64) - t0) / span;
        let interp = v0 + (v1 - v0) * k;
        let err = (f64::from(v) - interp).abs();
        if err > max_err {
            max_err = err;
            max_idx = i;
        }
    }
    if max_err > tol && max_idx > 0 && max_idx < slice.len() - 1 {
        keep[max_idx] = true;
        rdp_mark(&slice[..=max_idx], tol, &mut keep[..=max_idx]);
        rdp_mark(&slice[max_idx..], tol, &mut keep[max_idx..]);
    }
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
mod tests {
    use super::*;
    use crate::save_document;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    fn std(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
    }

    fn open_map(scratch: &Scratch, timings: &str, objects: &str) -> (Application, std::path::PathBuf) {
        let map = scratch.path("song/test.osu");
        std::fs::create_dir_all(map.parent().unwrap()).unwrap();
        let raw = format!(
            "osu file format v14\r\n[General]\r\nMode:0\r\n[Metadata]\r\nTitle:Line\r\nVersion:Hard\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n[TimingPoints]\r\n{timings}\r\n[HitObjects]\r\n{objects}"
        );
        std::fs::write(&map, raw).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        (app, map)
    }

    #[test]
    fn derive_volume_line_preserves_plateaus_and_ramps() {
        let scratch = Scratch::new("volume-line-derive");
        let (app, _) = open_map(
            &scratch,
            "0,500,4,1,0,100,1,0\r\n1000,-100,4,1,0,80,0,0\r\n2000,-100,4,1,0,80,0,0\r\n3000,-100,4,1,0,50,0,0\r\n4000,-100,4,1,0,20,0,0\r\n",
            "256,192,1000,1,0,0:0:0:0:\r\n256,192,1500,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n256,192,4000,1,0,0:0:0:0:\r\n",
        );
        let env = app.editor_volume_line();
        assert!((env.at(1000.0) - 80.0).abs() <= 1.0, "{env:?}");
        assert!((env.at(1500.0) - 80.0).abs() <= 1.0, "{env:?}");
        assert!((env.at(2000.0) - 80.0).abs() <= 1.0, "{env:?}");
        assert!((env.at(3000.0) - 50.0).abs() <= 1.0, "{env:?}");
        assert!((env.at(4000.0) - 20.0).abs() <= 1.0, "{env:?}");
        assert!(env.points.len() <= 4, "plateau should collapse redundant middle points: {env:?}");
    }

    #[test]
    fn apply_editor_volume_line_sets_uniform_volumes_in_one_undo_step_with_zero_wav_mixes() {
        let scratch = Scratch::new("volume-line-apply-undo-save");
        let (mut app, map) =
            open_map(&scratch, "0,500,4,1,1,80,1,0\r\n", "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n");
        // Add default claps and create a per-hit volume split on moment 0 (80 vs 40).
        {
            let doc = app.doc_session.document.as_mut().unwrap();
            let clap = std(SampleSet::Soft, Hitsound::Clap, 0);
            doc.composer.apply("Add split clap", |hits| {
                hits.add_hit_with_volume(MomentId(0), clap.clone(), 40);
                hits.add_hit_with_volume(MomentId(2), clap, 80);
            });
        }
        assert!(app.document().unwrap().composer.hitsounds().moment(MomentId(0)).has_hit_volume_overrides());

        // Apply a Linear envelope from 40% @ 1000ms to 100% @ 3000ms -> 40%, 70%, 100%, all uniform!
        let env = VolumeEnvelope::new(vec![
            VolumePoint { time_ms: 1000, volume: 40, curve: CurveKind::Linear },
            VolumePoint { time_ms: 3000, volume: 100, curve: CurveKind::Step },
        ]);
        assert!(app.apply_editor_volume_line(env.clone(), "Volume line"));
        assert_eq!(app.editor_volume_line(), env);

        let hits = app.document().unwrap().composer.hitsounds();
        assert!(!hits.moment(MomentId(0)).has_hit_volume_overrides(), "Line mode must unify per-hit volume overrides");
        assert_eq!(hits.moment(MomentId(0)).volume(), 40);
        assert_eq!(hits.moment(MomentId(1)).volume(), 70);
        assert_eq!(hits.moment(MomentId(2)).volume(), 100);

        // Save creates zero WAV files because every moment is uniform native skin hitsounds.
        save_document(app.document().unwrap(), scratch.path("backups")).unwrap();
        let folder_files: Vec<_> =
            std::fs::read_dir(map.parent().unwrap()).unwrap().filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(folder_files, ["test.osu"], "Volume line on default hitsounds must not export WAV mixes: {folder_files:?}");

        // 1-step Undo restores original split moment volumes cleanly.
        app.command("undo");
        let reverted = app.document().unwrap().composer.hitsounds();
        assert!(reverted.moment(MomentId(0)).has_hit_volume_overrides());
        assert_eq!(reverted.moment(MomentId(0)).volume(), 80);
        assert_eq!(reverted.moment(MomentId(0)).hit_volume(&std(SampleSet::Soft, Hitsound::Clap, 0)), 40);
    }

    #[test]
    fn snap_volume_line_ms_lands_on_unsnapped_object_near_grid_line() {
        let scratch = Scratch::new("volume-line-unsnapped-snap");
        // 120 BPM (500 ms beat -> grid lines at 1000 ms and 2000 ms).
        // Unsnapped slider at 998 ms (2 ms before the 1000 ms grid line), empty beat at 2000 ms.
        let (mut app, _) =
            open_map(&scratch, "0,500,4,1,0,80,1,0\r\n", "100,100,998,2,0,L|300:100,1,200,0|0,0:0|0:0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n");
        app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
        assert_eq!(app.snap_volume_line_ms(998.2, 0.3, false), 998, "zoomed-in click on unsnapped slider snaps to object");
        assert_eq!(app.snap_volume_line_ms(1001.0, 5.0, false), 998, "zoomed-out click near grid 1000 ms snaps to unsnapped slider at 998 ms");
        assert_eq!(app.snap_volume_line_ms(2002.0, 5.0, false), 2000, "empty grid beat still snaps to beat grid");
        assert_eq!(app.snap_volume_line_ms(1001.4, 5.0, true), 1001, "Ctrl/bypass_snap preserves exact raw ms");
    }

    #[test]
    fn apply_editor_volume_line_updates_unsnapped_slider_head_body_and_writes_green_line_on_object() {
        let scratch = Scratch::new("volume-line-unsnapped-slider-save");
        let (mut app, map) =
            open_map(&scratch, "0,500,4,1,0,80,1,0\r\n", "100,100,998,2,0,L|300:100,1,200,0|0,0:0|0:0,0:0:0:0:\r\n256,192,2000.6,1,0,0:0:0:0:\r\n");
        app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
        // Click near measure grid 1000 ms -> snaps to unsnapped slider at 998 ms.
        let snapped = app.snap_volume_line_ms(1000.5, 2.0, false);
        assert_eq!(snapped, 998);
        let env = VolumeEnvelope::new(vec![
            VolumePoint { time_ms: 0, volume: 80, curve: CurveKind::Step },
            VolumePoint { time_ms: snapped, volume: 40, curve: CurveKind::Step },
            VolumePoint { time_ms: 2001, volume: 55, curve: CurveKind::Step },
        ]);
        assert!(app.apply_editor_volume_line(env, "Volume line"));
        let hits = app.document().unwrap().composer.hitsounds();
        let head = hits.moments().iter().find(|m| (m.time().ms() - 998.0).abs() < 0.1).unwrap();
        assert_eq!(head.volume(), 40, "unsnapped slider head must receive volume 40");
        assert_eq!(hits.bodies()[0].volume(), 40, "unsnapped slider body must stay in lockstep at volume 40");
        let frac = hits.moments().iter().find(|m| (m.time().ms() - 2000.6).abs() < 0.2).unwrap();
        assert_eq!(frac.volume(), 55, "fractional-ms object at 2000.6 ms must receive Step point at 2001");

        save_document(app.document().unwrap(), scratch.path("backups")).unwrap();
        let saved = std::fs::read_to_string(&map).unwrap();
        assert!(saved.contains("\r\n998,-100,4,1,0,40,0,0\r\n"), "green line must sit on the unsnapped object at 998, not grid 1000:\n{saved}");
        assert!(!saved.contains("\r\n1000,-100,"), "must not place green line on grid line 1000:\n{saved}");
    }

    /// Fix round 1 item 1: in Default mode the line sets the skin hits; a kept index-2 hit keeps
    /// its own volume, and applying the same line again adds no undo step.
    #[test]
    fn default_mode_volume_line_keeps_the_kept_hit_volume() {
        let scratch = Scratch::new("volume-line-default-kept");
        let (mut app, _) = open_map(&scratch, "0,500,4,1,1,80,1,0\r\n", "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n");
        let kept = std(SampleSet::Normal, Hitsound::Normal, 2);
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.default_hitsound_mode = true;
        composer.apply("fixture", |hits| hits.add_hit_with_volume(MomentId(0), kept.clone(), 30));
        let env = VolumeEnvelope::new(vec![VolumePoint { time_ms: 0, volume: 50, curve: CurveKind::Step }]);
        assert!(app.apply_editor_volume_line(env.clone(), "Volume line"));
        let hits = app.document().unwrap().composer.hitsounds();
        let skin = hits.moment(MomentId(0)).hits().find(|lane| **lane != kept).unwrap().clone();
        let volumes = |app: &Application| {
            let hits = app.document().unwrap().composer.hitsounds();
            (hits.moment(MomentId(0)).hit_volume(&skin), hits.moment(MomentId(0)).hit_volume(&kept), hits.moment(MomentId(1)).volume())
        };
        assert_eq!(volumes(&app), (50, 30, 50), "the skin hits take the line; the kept hit keeps 30");
        let version = app.document().unwrap().composer.history.version();
        assert!(app.apply_editor_volume_line(env, "Volume line"));
        assert_eq!(app.document().unwrap().composer.history.version(), version, "the same line again adds no undo step");
        app.command("undo");
        assert_eq!(volumes(&app), (80, 30, 80));
    }

    #[test]
    fn editor_volume_line_survives_save_without_resurrecting_deleted_nodes() {
        let scratch = Scratch::new("volume-line-save-persistence");
        let (mut app, _) = open_map(
            &scratch,
            "0,500,4,1,0,80,1,0\r\n1000,-100,4,1,0,40,0,0\r\n2000,-100,4,1,0,80,0,0\r\n",
            "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n",
        );
        // Flatten to a single 80% point (deleting the 40% node) and save via the async save pipeline.
        let flattened = VolumeEnvelope::new(vec![VolumePoint { time_ms: 0, volume: 80, curve: CurveKind::Step }]);
        assert!(app.apply_editor_volume_line(flattened.clone(), "Delete volume node"));
        app.save();
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        assert_eq!(app.editor_volume_line().points, flattened.points, "deleted volume nodes must not reappear after Save");
    }

    #[test]
    fn volume_line_undo_and_redo_restore_exact_points_including_between_hits() {
        let scratch = Scratch::new("volume-line-undo-redo-points");
        let (mut app, _) = open_map(&scratch, "0,500,4,1,0,80,1,0\r\n", "256,192,1000,1,0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n");

        let base = app.editor_volume_line();
        assert_eq!(
            base.points,
            vec![VolumePoint { time_ms: 1000, volume: 80, curve: CurveKind::Step }, VolumePoint { time_ms: 3000, volume: 80, curve: CurveKind::Step },]
        );

        // 1. Add a Step point between hits at 2000ms (80% -> doesn't change hit volumes yet).
        let mut with_mid = base.clone();
        with_mid.upsert(VolumePoint { time_ms: 2000, volume: 80, curve: CurveKind::Step });
        assert!(app.apply_editor_volume_line(with_mid.clone(), "Volume line"));
        assert_eq!(app.editor_volume_line().points, with_mid.points);
        assert!(app.document().unwrap().composer.history.can_undo(), "adding a volume point must record an undo step even when hit volumes are unchanged");
        assert!(app.document().unwrap().composer.history.is_dirty(), "adding a volume point between hits must mark the document dirty for Save");

        // 2. Move the 3000ms point down to 40%.
        let mut with_drop = with_mid.clone();
        with_drop.upsert(VolumePoint { time_ms: 3000, volume: 40, curve: CurveKind::Step });
        assert!(app.apply_editor_volume_line(with_drop.clone(), "Volume line"));
        assert_eq!(app.editor_volume_line().points, with_drop.points);
        assert_eq!(app.document().unwrap().composer.hitsounds().moment(MomentId(1)).volume(), 40);

        // Undo step 2 -> exact intermediate envelope (including the 2000ms node) and 80% restored.
        app.command("undo");
        assert_eq!(app.editor_volume_line().points, with_mid.points);
        assert_eq!(app.document().unwrap().composer.hitsounds().moment(MomentId(1)).volume(), 80);

        // Undo step 1 -> back to base envelope (the 2000ms node is removed).
        app.command("undo");
        assert_eq!(app.editor_volume_line().points, base.points);

        // Redo step 1 -> 2000ms node reappears.
        app.command("redo");
        assert_eq!(app.editor_volume_line().points, with_mid.points);

        // Redo step 2 -> 3000ms 40% node and hit volume reappear.
        app.command("redo");
        assert_eq!(app.editor_volume_line().points, with_drop.points);
        assert_eq!(app.document().unwrap().composer.hitsounds().moment(MomentId(1)).volume(), 40);

        // Undo step 2, then make an unrelated per-note edit -> must not resurrect stale drop node.
        app.command("undo");
        app.doc_session.document.as_mut().unwrap().composer.apply("Per-note edit", |hits| {
            hits.set_volume(MomentId(1), 60);
        });
        let derived = app.editor_volume_line();
        assert_eq!(derived.at(3000.0).round() as i32, 60);
        assert!(derived.points.iter().all(|pt| pt.time_ms != 2000), "stale node must not resurface after unrelated edit: {derived:?}");
    }

    #[test]
    fn line_mode_writes_green_lines_and_per_note_writes_per_object_volume_in_osu() {
        let scratch = Scratch::new("volume-line-green-vs-per-note");
        let (mut app, map) =
            open_map(&scratch, "0,500,4,1,0,100,1,0\r\n", "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n");

        let save_and_wait = |app: &mut Application| {
            app.save();
            let deadline = Instant::now() + Duration::from_secs(10);
            while app.jobs.busy {
                app.poll();
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        };

        // 1. Line mode Step point at 2000ms (40%) -> green line at 2000ms, circles inherit green line.
        let env = VolumeEnvelope::new(vec![
            VolumePoint { time_ms: 0, volume: 100, curve: CurveKind::Step },
            VolumePoint { time_ms: 2000, volume: 40, curve: CurveKind::Step },
        ]);
        assert!(app.apply_editor_volume_line(env, "Volume line"));
        save_and_wait(&mut app);
        let saved = std::fs::read_to_string(&map).unwrap();
        assert!(saved.contains("\r\n2000,-100,4,1,0,40,0,0\r\n"), "Step point must emit a green line:\n{saved}");
        assert!(saved.contains("256,192,2000,1,0,1:0:0:0:") || saved.contains("256,192,2000,1,0,0:0:0:0:"), "circle at 2000ms inherits green line:\n{saved}");
        assert!(saved.contains("256,192,3000,1,0,1:0:0:0:") || saved.contains("256,192,3000,1,0,0:0:0:0:"), "circle at 3000ms inherits green line:\n{saved}");

        // 2. Per-note edit on circle at 3000ms (85%) -> per-object volume in [HitObjects], green line stays 40%.
        app.doc_session.document.as_mut().unwrap().composer.apply("Per-note volume", |hits| {
            hits.set_volume(MomentId(2), 85);
        });
        save_and_wait(&mut app);
        let saved2 = std::fs::read_to_string(&map).unwrap();
        assert!(saved2.contains("\r\n2000,-100,4,1,0,40,0,0\r\n"), "green line stays at 40%:\n{saved2}");
        assert!(
            saved2.contains("256,192,2000,1,0,1:0:0:0:") || saved2.contains("256,192,2000,1,0,0:0:0:0:"),
            "untouched circle still inherits green line:\n{saved2}"
        );
        assert!(
            saved2.contains("256,192,3000,1,0,1:0:0:85:") || saved2.contains("256,192,3000,1,0,0:0:0:85:"),
            "per-note edit writes object volume:\n{saved2}"
        );
    }
}
