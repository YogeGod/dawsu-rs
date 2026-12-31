//! Text for a green line that dawsu! adds: the slider velocity, meter and effects already in force
//! at its time, and the osu! time format. Shared by compile and the volume-curve rasterizer.
//!
//! `time` is lazer time (raw file time plus `offset`, see `lazer::control_points::offset_for`).

use dawsu_osu_format::{OsuFile, TimingPoint};

/// The parsed timing points at the latest time at or before `time`, ordered red-before-green
/// (preserving file order within each kind, matching osu!lazer R7).
pub(crate) fn points_at_or_before(trial: &OsuFile, offset: f64, time: f64) -> Vec<TimingPoint> {
    let points = trial.timing_points();
    let latest = points.iter().map(|t| t.time() + offset).filter(|t| *t <= time).fold(f64::NEG_INFINITY, f64::max);
    let mut at_latest: Vec<_> = points.into_iter().filter(|t| t.time() + offset == latest).collect();
    at_latest.sort_by_key(|a| std::cmp::Reverse(a.uninherited()));
    at_latest
}

/// The beat length that keeps the slider velocity in force at `time`: the green line there,
/// or -100 (velocity 1) after a red line or before any line.
pub(crate) fn beat_length_text(trial: &OsuFile, offset: f64, time: f64) -> String {
    let at_latest = points_at_or_before(trial, offset, time);
    at_latest.iter().rev().find(|tp| !tp.uninherited()).map(|tp| time_text(tp.beat_length())).unwrap_or_else(|| "-100".to_string())
}

pub(crate) fn meter_and_effects(trial: &OsuFile, offset: f64, time: f64) -> (String, String) {
    let at_latest = points_at_or_before(trial, offset, time);
    let last = at_latest.last();
    let meter = last.and_then(|tp| tp.meter()).unwrap_or(4).to_string();
    let effects = last.and_then(|tp| tp.effects()).unwrap_or(0).to_string();
    (meter, effects)
}

pub(crate) fn time_text(ms: f64) -> String {
    if ms.fract() == 0.0 && ms.abs() < 1e15 { format!("{}", ms as i64) } else { format!("{ms}") }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/green_line_text.rs"]
mod tests;
