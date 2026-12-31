//! Group editing of P3-05 volume curves (Levels): one edit on one difficulty's curve, applied to
//! the other difficulties' curves too.
//!
//! Pure math on the mapper's own curves in memory. Nothing here reads audio or writes a file.
//! Every volume this module writes is clamped to `LEVEL_MIN_VOLUME..=MAX_ENVELOPE_VOLUME`
//! (6..=100 %).

use std::collections::BTreeMap;

use crate::volume_envelope::{CurveKind, LEVEL_MIN_VOLUME, MAX_ENVELOPE_VOLUME, VolumeEnvelope, VolumePoint};

/// One edit on a volume curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveEdit {
    /// Add a point, or replace the point at `time_ms`.
    Add { time_ms: i64, volume: u32, curve: CurveKind },
    /// Move the point at `from_ms` to `to_ms` with a new volume; it keeps its curve kind.
    Move { from_ms: i64, to_ms: i64, volume: u32 },
    /// Remove the point at `time_ms`.
    Remove { time_ms: i64 },
    /// Switch the point at `time_ms` between ramp and step.
    Toggle { time_ms: i64 },
    /// Remove every point.
    Clear,
}

/// How a grouped edit reaches the other rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupMode {
    /// Every row gets the source row's whole curve.
    Absolute,
    /// Every row gets the same ratio (dB change) at the edited time.
    ///
    /// Relative keeps the dB offset between rows at the edited times only. Ramps between points
    /// that sit at different times on different rows are not kept.
    Relative,
}

/// Applies `edit` to the curve of row `source` and, with a group mode, to every other row in
/// `curves` (the map holds exactly the grouped rows, keyed by row).
///
/// - `None`: only `source` changes.
/// - [`GroupMode::Absolute`]: the edit applies to `source`, then `source`'s whole curve is copied
///   to every other row. A Move, Remove or Toggle with no source point at its time changes no
///   row; a Clear with no source row clears every row.
/// - [`GroupMode::Relative`]: `r = new / old` at the edited time, where `old` is the source's
///   value there before the edit (100 when the source has no points). Another row gets a point at
///   that time only when it has points and the time is inside its span; it is then
///   `clamp(round(row.at(t) * r), 6, 100)`. A Move moves a row's own point at `from` (even out of
///   its span); a row without one is treated as an Add at `to`. Remove and Toggle act only on rows
///   with a point at that time. Clear clears every row.
pub fn apply_group(edit: CurveEdit, source: &str, curves: &mut BTreeMap<String, VolumeEnvelope>, group: Option<GroupMode>) {
    match group {
        None => {
            if let Some(src) = source_curve(edit, source, curves) {
                apply_single(edit, src);
            }
        }
        Some(GroupMode::Absolute) => {
            let Some(src) = source_curve(edit, source, curves) else {
                // A missing source row is an empty curve: Clear clears every row. Any other edit
                // with nothing to act on leaves every row as it is.
                if edit == CurveEdit::Clear {
                    curves.values_mut().for_each(|env| env.points.clear());
                }
                return;
            };
            apply_single(edit, src);
            for p in &mut src.points {
                p.volume = clamp_level(f64::from(p.volume));
            }
            let copy = src.clone();
            for (row, env) in curves.iter_mut() {
                if row != source {
                    *env = copy.clone();
                }
            }
        }
        Some(GroupMode::Relative) => apply_relative(edit, source, curves),
    }
}

/// The source row's curve for an edit, or `None` when the edit has nothing to act on there.
/// Add creates a missing source row; Move, Remove and Toggle need the source's point at their
/// time, so Absolute never copies an unchanged source curve over the other rows.
fn source_curve<'a>(edit: CurveEdit, source: &str, curves: &'a mut BTreeMap<String, VolumeEnvelope>) -> Option<&'a mut VolumeEnvelope> {
    match edit {
        CurveEdit::Add { .. } => Some(curves.entry(source.to_owned()).or_default()),
        CurveEdit::Move { from_ms: time_ms, .. } | CurveEdit::Remove { time_ms } | CurveEdit::Toggle { time_ms } => {
            curves.get_mut(source).filter(|env| point_at(env, time_ms).is_some())
        }
        CurveEdit::Clear => curves.get_mut(source),
    }
}

/// Applies `edit` to one curve, clamping the written volume to 6..=100.
fn apply_single(edit: CurveEdit, env: &mut VolumeEnvelope) {
    match edit {
        CurveEdit::Add { time_ms, volume, curve } => set_point(env, time_ms, clamp_level(f64::from(volume)), curve),
        CurveEdit::Move { from_ms, to_ms, volume } => {
            if let Some(point) = point_at(env, from_ms) {
                env.remove_at(from_ms);
                set_point(env, to_ms, clamp_level(f64::from(volume)), point.curve);
            }
        }
        CurveEdit::Remove { time_ms } => {
            env.remove_at(time_ms);
        }
        CurveEdit::Toggle { time_ms } => {
            env.toggle_curve_at(time_ms);
        }
        CurveEdit::Clear => env.points.clear(),
    }
}

fn apply_relative(edit: CurveEdit, source: &str, curves: &mut BTreeMap<String, VolumeEnvelope>) {
    match edit {
        CurveEdit::Add { time_ms, volume, curve } => {
            let old = curves.get(source).map_or(f64::from(MAX_ENVELOPE_VOLUME), |env| env.at(time_ms as f64));
            let new = clamp_level(f64::from(volume));
            let r = f64::from(new) / old;
            for (row, env) in curves.iter_mut() {
                if row != source {
                    relative_add(env, time_ms, r, curve);
                }
            }
            if let Some(src) = source_curve(edit, source, curves) {
                apply_single(edit, src);
            }
        }
        CurveEdit::Move { from_ms, to_ms, volume } => {
            let Some(src) = curves.get(source) else {
                return;
            };
            let Some(moved) = point_at(src, from_ms) else {
                return;
            };
            let r = f64::from(clamp_level(f64::from(volume))) / src.at(to_ms as f64);
            for (row, env) in curves.iter_mut() {
                if row == source {
                    apply_single(edit, env);
                } else if let Some(own) = point_at(env, from_ms) {
                    let target = clamp_level(env.at(to_ms as f64) * r);
                    env.remove_at(from_ms);
                    set_point(env, to_ms, target, own.curve);
                } else {
                    relative_add(env, to_ms, r, moved.curve);
                }
            }
        }
        CurveEdit::Remove { .. } | CurveEdit::Toggle { .. } | CurveEdit::Clear => {
            for env in curves.values_mut() {
                apply_single(edit, env);
            }
        }
    }
}

/// Relative rule 2: a point at `time_ms` with `row.at(t) * r`, only inside the row's span. A
/// point already there keeps its kind; a new point takes `curve`.
fn relative_add(env: &mut VolumeEnvelope, time_ms: i64, r: f64, curve: CurveKind) {
    let Some(level) = env.level_at(time_ms as f64) else {
        return;
    };
    let kind = point_at(env, time_ms).map_or(curve, |p| p.curve);
    set_point(env, time_ms, clamp_level(level * r), kind);
}

fn point_at(env: &VolumeEnvelope, time_ms: i64) -> Option<VolumePoint> {
    env.points.iter().find(|p| p.time_ms == time_ms).copied()
}

fn set_point(env: &mut VolumeEnvelope, time_ms: i64, volume: u32, curve: CurveKind) {
    env.upsert(VolumePoint { time_ms, volume, curve });
}

/// Rounds and clamps a volume to 6..=100 (`NaN` gives 6).
fn clamp_level(volume: f64) -> u32 {
    let (lo, hi) = (f64::from(LEVEL_MIN_VOLUME), f64::from(MAX_ENVELOPE_VOLUME));
    if volume.is_nan() {
        return LEVEL_MIN_VOLUME;
    }
    volume.round().clamp(lo, hi) as u32
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/volume_group.rs"]
mod tests;
