//! Green-line clean-up (hitsound domain design doc Responsibility 21), after the old app's
//! `GreenLineCleanup` at c81774e: a green line goes when its values change nothing against the
//! values in force before it. The values are read as lazer reads them (`lazer::control_points`):
//! the sample bank (a missing set field takes `[General] SampleSet`), the custom index, the volume
//! (clamped to 0-100), the slider velocity (clamped to 0.1-10, with whether ticks are made) and
//! kiai. Only its own call runs it; compile never does (invariant 5).

use dawsu_osu_format::OsuFile;
use std::collections::{HashMap, HashSet};

/// A clean-up's plan: the cleaned copy (unedited when nothing goes) and how many lines go.
#[derive(Debug, Clone)]
pub struct Cleanup {
    pub file: OsuFile,
    pub removed: usize,
}

fn time_key(time: f64) -> u64 {
    if time == 0.0 { 0.0_f64.to_bits() } else { time.to_bits() }
}

/// Plans green-line clean-up. Lines are walked by time, then file order, so at one time the later
/// line is the one in force; a removed line never becomes the values in force. Earlier green lines
/// at the exact same timestamp superseded by a later green line at that timestamp are also
/// removed. Red lines and lines lazer cannot read are never removed.
pub fn clean_up_green_lines(file: &OsuFile) -> Cleanup {
    let default_bank = crate::lazer::control_points::default_sample_set(file);
    let default_volume = file.general("SampleVolume").and_then(|v| dawsu_osu_format::number::parse_int(&v).ok()).unwrap_or(100);
    let mut points = file.timing_points();
    // Red lines before green lines at the same timestamp (matching osu!lazer R7 & lazer::control_points).
    points.sort_by(|a, b| a.time().total_cmp(&b.time()).then_with(|| b.uninherited().cmp(&a.uninherited())));
    let mut in_force: Option<Values> = None;
    let mut redundant = Vec::new();
    for (idx, tp) in points.iter().enumerate() {
        let beat_length = tp.beat_length();
        let superseded = !tp.uninherited()
            && !beat_length.is_nan()
            && points[idx + 1..].iter().take_while(|later| later.time() == tp.time()).any(|later| !later.uninherited() && !later.beat_length().is_nan());
        if superseded {
            redundant.push(tp.line());
            continue;
        }
        let speed = if beat_length < 0.0 { 100.0 / -beat_length } else { 1.0 };
        let now = Values {
            bank: (crate::lazer::control_points::bank_name(tp.sample_set().unwrap_or(default_bank)), tp.sample_set() == Some(0)),
            index: tp.sample_index().unwrap_or(0),
            volume: tp.volume().unwrap_or(default_volume).clamp(0, 100),
            velocity: speed.clamp(0.1, 10.0),
            ticks: !beat_length.is_nan(),
            kiai: tp.effects().unwrap_or(0) & 1 != 0,
        };
        if !tp.uninherited() && in_force.as_ref() == Some(&now) {
            redundant.push(tp.line());
        } else {
            in_force = Some(now);
        }
    }
    let mut out = file.clone();
    for id in &redundant {
        // Never refused: each id is a green line of this file.
        let _ = out.remove_green_line(*id);
    }
    Cleanup { file: out, removed: redundant.len() }
}

/// Removes earlier green lines at the exact same timestamp that were superseded by a green line
/// added between `before` and `after`. Timestamps where no new green line was added stay
/// untouched, and red lines are never removed.
pub fn remove_superseded_same_time_green_lines(before: &OsuFile, after: &OsuFile) -> Cleanup {
    let mut before_counts: HashMap<u64, usize> = HashMap::new();
    for tp in before.timing_points() {
        if !tp.uninherited() {
            *before_counts.entry(time_key(tp.time())).or_insert(0) += 1;
        }
    }
    let after_points = after.timing_points();
    let mut after_counts: HashMap<u64, usize> = HashMap::new();
    for tp in &after_points {
        if !tp.uninherited() {
            *after_counts.entry(time_key(tp.time())).or_insert(0) += 1;
        }
    }
    let touched: HashSet<u64> = after_counts.into_iter().filter(|(k, count)| *count > before_counts.get(k).copied().unwrap_or(0)).map(|(k, _)| k).collect();
    if touched.is_empty() {
        return Cleanup { file: after.clone(), removed: 0 };
    }
    let mut by_time: HashMap<u64, Vec<(dawsu_osu_format::LineId, bool)>> = HashMap::new();
    for tp in &after_points {
        if !tp.uninherited() {
            let key = time_key(tp.time());
            if touched.contains(&key) {
                by_time.entry(key).or_default().push((tp.line(), !tp.beat_length().is_nan()));
            }
        }
    }
    let mut redundant = Vec::new();
    for group in by_time.into_values() {
        if group.len() < 2 {
            continue;
        }
        let Some(&(_, last_has_ticks)) = group.last() else { continue };
        if !last_has_ticks {
            continue;
        }
        for &(id, has_ticks) in &group[..group.len() - 1] {
            if has_ticks {
                redundant.push(id);
            }
        }
    }
    if redundant.is_empty() {
        return Cleanup { file: after.clone(), removed: 0 };
    }
    let mut out = after.clone();
    for id in &redundant {
        let _ = out.remove_green_line(*id);
    }
    Cleanup { file: out, removed: redundant.len() }
}

#[derive(Debug, PartialEq)]
struct Values {
    bank: (String, bool),
    index: i32,
    volume: i32,
    velocity: f64,
    ticks: bool,
    kiai: bool,
}
