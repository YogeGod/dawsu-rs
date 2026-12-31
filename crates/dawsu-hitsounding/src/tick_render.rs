// `TickPolicy`, `TICK_REVERT_MS` and the record of written ticks (`SliderEditHistory`) are adapted from hitsounds-rs
// (https://github.com/SEApodEErman/hitsounds-rs) at 5dc0850d3480b1e04f636806f78c5d7b850aee2b:
//   crates/hs-core/src/diff.rs, crates/hs-export/src/slider.rs
// Copyright (c) 2026 hitsounds-rs contributors. Licensed under the MIT Licence; see THIRD-PARTY-NOTICES.md.

//! Native `.osu` green-line slider tick hitsound rendering (`TickPolicy::Render`) and rollback history.
//!
//! Writes a short green line at each matched slider tick timestamp pointing at a custom
//! `slidertick` sample index (`body_sample_first_index`, default 100+) and reverts to the
//! prior green-line state `+5 ms` later. Records every written tick index and slider-body edit
//! in [`SliderEditHistory`] so repeat exports undo only dawsu!'s previous writes while keeping
//! manual edits made in osu!.

use crate::lazer::control_points::{ControlPoints, offset_for};
use dawsu_foundation::SampleSet;
use dawsu_osu_format::{OsuFile, TimingPoint};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Default first custom sample index reserved for generated `slidertick` / `sliderslide` files.
pub const DEFAULT_BODY_SAMPLE_FIRST_INDEX: u32 = 100;
/// Delay in milliseconds after a tick green line before restoring the prior timing-point state.
pub const TICK_REVERT_MS: f64 = 5.0;

/// What to do when hitsound events land on a slider tick instead of a clickable edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TickPolicy {
    /// Leave slider ticks untouched (default).
    #[default]
    Ignore,
    /// Write a short green line + custom `slidertick` index at each matched tick, reverting at `+5 ms`.
    Render,
}

/// One slider tick sound to render into a difficulty via a short green line.
#[derive(Debug, Clone, PartialEq)]
pub struct TickWrite {
    /// Song timestamp of the slider tick in ms.
    pub time_ms: f64,
    /// Sample set for `<set>-slidertick<index>`.
    pub sample_set: SampleSet,
    /// Custom sample index (>= 1, typically >= 100).
    pub custom_index: u32,
    /// Green-line volume clamped to `5..=100`.
    pub volume: i32,
}

/// History of tick indices and slider-body edits previously written by dawsu! so repeat direct
/// exports can cleanly restore only dawsu!'s own edits without clobbering mapper changes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SliderEditHistory {
    #[serde(default)]
    pub tick_indices: BTreeSet<u32>,
    /// Map of `<difficulty filename>` -> list of previously injected tick green-line timestamps (ms).
    #[serde(default)]
    pub tick_times_by_diff: BTreeMap<String, Vec<i64>>,
}

impl SliderEditHistory {
    /// Project only the exporter-owned tick edits onto the original read-back expectation.
    /// Stable keeps the slider's bank. The new index and volume come from the render plan,
    /// never from reading back the patched file.
    pub fn expect_ticks(&self, diff: &str, expected: &mut crate::Hitsounds, restored: &crate::Hitsounds, writes: &[TickWrite]) {
        use dawsu_foundation::{CustomIndex, SampleIdentity};

        let by_time: BTreeMap<_, _> = writes.iter().map(|w| (w.time_ms.to_bits(), w)).collect();
        let previous = self.tick_times_by_diff.get(diff);
        for (body, base) in expected.bodies.iter_mut().zip(restored.bodies()) {
            for ((time, sample), original) in body.ticks.iter().zip(&mut body.tick_samples).zip(&base.tick_samples) {
                let (SampleIdentity::Standard { index, .. }, owner) = sample else { continue };
                if let Some(write) = by_time.get(&time.ms().to_bits()) {
                    *index = CustomIndex::new(write.custom_index);
                    *owner = crate::model::TickOwner::Timing(write.volume);
                } else if self.tick_indices.contains(&index.get())
                    && previous.is_none_or(|times| times.is_empty() || times.contains(&(time.ms().round() as i64)))
                {
                    *sample = original.clone();
                }
            }
        }
    }

    /// Removes green lines injected by a previous dawsu! tick-render pass on `diff_file`,
    /// preserving every timing point edited or added manually in osu!.
    pub fn restore_ticks(&self, diff_file: &str, file: &OsuFile) -> (OsuFile, usize) {
        if self.tick_indices.is_empty() {
            return (file.clone(), 0);
        }
        let known_times: BTreeSet<i64> = self.tick_times_by_diff.get(diff_file).into_iter().flatten().copied().collect();
        let mut out = file.clone();
        let offset = offset_for(file.format_version());
        let tps: Vec<TimingPoint> = out.timing_points();
        let beat_length_text = |tp: &TimingPoint| file.line_text(tp.line()).and_then(|text| text.split(',').nth(1).map(str::to_owned));
        let mut to_remove = Vec::new();
        for (i, tp) in tps.iter().enumerate() {
            if tp.uninherited() {
                continue;
            }
            let idx = tp.sample_index().unwrap_or(0).max(0) as u32;
            let t_ms = (tp.time() + offset).round() as i64;
            if self.tick_indices.contains(&idx) && (known_times.is_empty() || known_times.contains(&t_ms)) {
                to_remove.push(tp.line());
                // The restore line sits 5 ms later (6 by rounding) with the tick line's effects and the
                // same beat length text: a mapper's `-100` is not dawsu!'s `-100.000000`, and osu! saves
                // both lines alike. Its volume says nothing: the one before the tick may have changed.
                if let Some(next) = tps.get(i + 1)
                    && !next.uninherited()
                    && [TICK_REVERT_MS, TICK_REVERT_MS + 1.0].contains(&(next.time() - tp.time()))
                    && beat_length_text(next) == beat_length_text(tp)
                    && next.effects().unwrap_or(0) == tp.effects().unwrap_or(0)
                    && !self.tick_indices.contains(&(next.sample_index().unwrap_or(0).max(0) as u32))
                {
                    to_remove.push(next.line());
                }
            }
        }
        let removed = to_remove.len();
        for line in to_remove {
            let _ = out.remove_green_line(line);
        }
        (out, removed)
    }

    pub fn record_ticks(&mut self, diff_file: &str, writes: &[TickWrite]) {
        let mut times = Vec::with_capacity(writes.len());
        for w in writes {
            if w.custom_index > 0 {
                self.tick_indices.insert(w.custom_index);
                times.push(w.time_ms.round() as i64);
            }
        }
        times.sort_unstable();
        times.dedup();
        if times.is_empty() {
            self.tick_times_by_diff.remove(diff_file);
        } else {
            self.tick_times_by_diff.insert(diff_file.to_owned(), times);
        }
    }
}

/// Applies `writes` to `file` by inserting a green line at each tick timestamp with its custom
/// `slidertick` sample set, index, and volume, followed by a revert green line `+5 ms` later
/// restoring the prior sample set, index, and volume (unless another timing point already sits
/// inside that 5 ms window).
///
/// Returns `(patched_file, applied_tick_count)`.
pub fn apply_tick_greenlines(file: &OsuFile, writes: &[TickWrite]) -> (OsuFile, usize) {
    if writes.is_empty() {
        return (file.clone(), 0);
    }
    let mut out = file.clone();
    let offset = offset_for(file.format_version());
    let cp = ControlPoints::from_file(file);
    let existing_tps: Vec<TimingPoint> = out.timing_points();
    let existing_times: Vec<f64> = existing_tps.iter().map(|tp| tp.time() + offset).collect();

    let mut ordered = writes.to_vec();
    ordered.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));

    let mut applied = 0usize;
    for (idx, tick) in ordered.iter().enumerate() {
        if tick.custom_index == 0 {
            continue;
        }
        let raw_time = (tick.time_ms - offset).round();
        // The line sits at the rounded ms, after any line already there: it keeps the SV and the
        // sample in force at that ms, so a mapper's line on the ms a tick rounds up to stays in force.
        let line_ms = raw_time + offset;
        let dp = cp.difficulty_point_at(line_ms);
        let beat_length = if dp.slider_velocity > 0.0 { -100.0 / dp.slider_velocity } else { -100.0 };
        let effects = existing_tps.iter().rev().find(|tp| tp.time() <= raw_time).and_then(TimingPoint::effects).unwrap_or(0);
        let set_code = sample_set_to_osu(tick.sample_set);
        let vol = tick.volume.clamp(5, 100);

        let tick_line = format!("{raw_time:.0},{beat_length:.6},4,{set_code},{},{vol},0,{effects}", tick.custom_index);
        out.insert_green_line(&tick_line);
        applied += 1;

        // Only emit a revert line at +5 ms if neither an existing timing point nor the next tick
        // already resets state before then.
        let revert_song_ms = tick.time_ms + TICK_REVERT_MS;
        // Any line after the tick line's own ms resets state before the revert would.
        let blocked_by_existing = existing_times.iter().any(|&t| t > line_ms && t <= revert_song_ms + 0.5);
        let blocked_by_next_tick = ordered.get(idx + 1).is_some_and(|next| next.time_ms <= revert_song_ms + 0.5);
        if !blocked_by_existing && !blocked_by_next_tick {
            let prior = cp.sample_point_at(line_ms);
            let prior_set = prior.map_or(1, |sp| bank_str_to_osu(&sp.bank));
            let prior_idx = prior.map_or(0, |sp| sp.custom_sample_bank.max(0));
            let prior_vol = prior.map_or(100, |sp| sp.volume.clamp(5, 100));
            let revert_raw = (revert_song_ms - offset).round();
            let revert_line = format!("{revert_raw:.0},{beat_length:.6},4,{prior_set},{prior_idx},{prior_vol},0,{effects}");
            out.insert_green_line(&revert_line);
        }
    }

    (out, applied)
}

/// A custom slider-tick sound held by a green line: `<set>-slidertick<index>` at `volume`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickSound {
    pub sample_set: SampleSet,
    pub custom_index: u32,
    pub volume: i32,
}

/// The green lines [`apply_tick_greenlines`] wrote for one tick: the tick line and, when the writer
/// had room for it, its revert line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickPair {
    pub tick: dawsu_osu_format::LineId,
    pub revert: Option<dawsu_osu_format::LineId>,
    pub sound: TickSound,
}

/// Index the restore lines once for decompile. Calling find_tick_pair per tick would
/// clone and reparse the whole map for every rendered tick.
pub(crate) fn body_restores(file: &OsuFile, points: &ControlPoints) -> BTreeMap<u64, (f64, f64)> {
    let offset = offset_for(file.format_version());
    let mut restores = BTreeMap::new();
    for window in file.timing_points().windows(3) {
        let [before, tick, after] = window else { unreachable!() };
        if tick.uninherited()
            || after.uninherited()
            || tick.sample_index().unwrap_or(0) < 2
            || (after.time() - tick.time() - TICK_REVERT_MS).abs() > 1.5
            || !same_velocity(if before.uninherited() { -100.0 } else { before.beat_length() }, tick.beat_length())
            || !same_velocity(tick.beat_length(), after.beat_length())
            || before.effects().unwrap_or(0) != tick.effects().unwrap_or(0)
            || tick.effects().unwrap_or(0) != after.effects().unwrap_or(0)
        {
            continue;
        }
        // A mapper line underneath the render remains in effect when Save removes the tick.
        if before.time() == tick.time() {
            continue;
        }
        let Some(prior) = points.sample_point_at(before.time() + offset) else { continue };
        if after.sample_set() == Some(bank_str_to_osu(&prior.bank))
            && after.sample_index() == Some(prior.custom_sample_bank.max(0))
            && after.volume() == Some(prior.volume.clamp(5, 100))
        {
            restores.insert((tick.time() + offset).to_bits(), (prior.time, after.time() + offset));
        }
    }
    restores
}

/// Finds the tick sound dawsu! wrote at `time_ms`, the inverse of [`apply_tick_greenlines`]: a green
/// line within 1 ms with custom index `>= 2` that keeps the slider velocity and effects (kiai) in
/// force just before it, so it changes nothing but the sample. Its revert line is the green line
/// `TICK_REVERT_MS` later (±1.5 ms) with the same velocity and effects that puts back the sample in
/// force before the tick, as [`apply_tick_greenlines`] writes it. A tick line without its revert is
/// dawsu!'s only when another line sits within `TICK_REVERT_MS` after it, which is when the writer
/// leaves the revert out. A mapper's line that changes SV or kiai is never a pair, and a mapper's
/// line after the tick that sets another sample or volume is never its revert, so clearing a tick
/// sound never touches either.
pub fn find_tick_pair(file: &OsuFile, time_ms: f64) -> Option<TickPair> {
    let offset = offset_for(file.format_version());
    let tps = file.timing_points();
    let effects = |tp: &TimingPoint| tp.effects().unwrap_or(0);
    let sample_only = |i: usize| {
        let (tp, prev) = (&tps[i], i.checked_sub(1).map(|p| &tps[p]));
        let Some(prev) = prev else { return false };
        let prior_beat_length = if prev.uninherited() { -100.0 } else { prev.beat_length() };
        !tp.uninherited()
            && ((tp.time() + offset) - time_ms).abs() <= 1.0
            && tp.sample_index().unwrap_or(0) >= 2
            && same_velocity(tp.beat_length(), prior_beat_length)
            && effects(tp) == effects(prev)
    };
    let matches: Vec<usize> = (0..tps.len()).filter(|&i| sample_only(i)).collect();
    // dawsu! writes its tick line at the rounded time, after any line already there (such as a
    // mapper's SV line, which is never a match): the last match at that time, else the first.
    let raw_time = (time_ms - offset).round();
    let i = matches.iter().rev().find(|&&i| tps[i].time() == raw_time).or(matches.first()).copied()?;
    let tick = &tps[i];
    let restores = |next: &TimingPoint| {
        let mut without = file.clone();
        let _ = without.remove_green_line(tick.line());
        let cp = ControlPoints::from_file(&without);
        let prior = cp.sample_point_at(tick.time() + offset);
        let set = prior.map_or(1, |sp| bank_str_to_osu(&sp.bank));
        let index = prior.map_or(0, |sp| sp.custom_sample_bank.max(0));
        let volume = prior.map_or(100, |sp| sp.volume.clamp(5, 100));
        next.sample_set() == Some(set) && next.sample_index() == Some(index) && next.volume() == Some(volume)
    };
    let revert = tps
        .get(i + 1)
        .filter(|next| {
            !next.uninherited()
                && (next.time() - tick.time() - TICK_REVERT_MS).abs() <= 1.5
                && same_velocity(next.beat_length(), tick.beat_length())
                && effects(next) == effects(tick)
                && restores(next)
        })
        .map(TimingPoint::line);
    // Up to 6 ms after the rounded tick line covers the writer's window, `(tick + 0.5, tick + 5.5]`
    // ms from the unrounded tick time.
    let room_blocked = || {
        tps.iter().any(|tp| {
            let after = tp.time() - tick.time();
            after > 0.0 && after <= TICK_REVERT_MS + 1.0
        })
    };
    if revert.is_none() && !room_blocked() {
        return None;
    }
    let sample_set = match crate::rules::ClientRules::Stable.timing_bank(tick.sample_set(), 1) {
        2 => SampleSet::Soft,
        3 => SampleSet::Drum,
        _ => SampleSet::Normal,
    };
    let sound = TickSound { sample_set, custom_index: tick.sample_index().unwrap_or(0).max(0) as u32, volume: tick.volume().unwrap_or(100) };
    Some(TickPair { tick: tick.line(), revert, sound })
}

/// Removes the tick sound dawsu! wrote at `time_ms` (see [`find_tick_pair`]) and returns it.
pub fn remove_tick_pair(file: &mut OsuFile, time_ms: f64) -> Option<TickSound> {
    let pair = find_tick_pair(file, time_ms)?;
    let _ = file.remove_green_line(pair.tick);
    if let Some(revert) = pair.revert {
        let _ = file.remove_green_line(revert);
    }
    Some(pair.sound)
}

/// The tick sounds dawsu! wrote in `file` (see [`find_tick_pair`]) at the slider tick times
/// `tick_times`. Only ticks with a custom-index green line within 1 ms are looked at, so a
/// difficulty without one costs a single read of its timing points.
pub fn tick_pairs_at(file: &OsuFile, tick_times: &[f64]) -> Vec<(f64, TickPair)> {
    let offset = offset_for(file.format_version());
    let custom: Vec<f64> =
        file.timing_points().iter().filter(|tp| !tp.uninherited() && tp.sample_index().unwrap_or(0) >= 2).map(|tp| tp.time() + offset).collect();
    if custom.is_empty() {
        return Vec::new();
    }
    tick_times.iter().filter(|&&t| custom.iter().any(|&c| (c - t).abs() <= 1.0)).filter_map(|&t| Some((t, find_tick_pair(file, t)?))).collect()
}

/// Compiles `base` with `compile` and keeps dawsu!'s tick sounds at `tick_times` right in the
/// result; `file` reaches the compiled difficulty in that result. A tick sound's restore line puts
/// back the sample and volume in force when it was written. Once a compile changes those (a slider
/// body volume, say), that restore line would put back the old values and stand in for the
/// compile's own restore line. Such tick sounds are taken out of `base`, the rest is compiled
/// again, and they are written afresh on the result, so their restore lines put back what the
/// compile wrote. When every tick sound still fits, the result is `compile(base)` as it is.
pub fn compile_keeping_tick_sounds<T, E>(
    base: &OsuFile,
    tick_times: &[f64],
    mut compile: impl FnMut(&OsuFile) -> Result<T, E>,
    file: impl Fn(&mut T) -> Option<&mut OsuFile>,
) -> Result<T, E> {
    let mut pairs = tick_pairs_at(base, tick_times);
    let mut done = compile(base)?;
    if pairs.is_empty() {
        return Ok(done);
    }
    let mut original = base.timing_points();
    original.sort_by(|a, b| a.time().total_cmp(&b.time()).then_with(|| b.uninherited().cmp(&a.uninherited())));
    let mut stale_restores = BTreeSet::new();
    let mut stale = Vec::new();
    // A stale restore can hide the next stale pair, but recompiling can also
    // restore the tail or repeat before it. Only strip proven mismatches.
    // Each extra compile removes at least one candidate from consideration.
    while !pairs.is_empty() {
        let Some(out) = file(&mut done) else { break };
        let before = stale.len();
        pairs.retain(|&(time, pair)| {
            let fits = find_tick_pair(out, time).map(|now| (now.sound, now.revert.is_some())) == Some((pair.sound, pair.revert.is_some()));
            if !fits {
                stale_restores.extend(pair.revert);
                stale.push((time, pair));
            }
            fits
        });
        if stale.len() == before {
            break;
        }
        stale.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut stripped = base.clone();
        for (_, pair) in &stale {
            let _ = stripped.remove_green_line(pair.tick);
            if let Some(revert) = pair.revert {
                let _ = stripped.remove_green_line(revert);
            }
        }
        done = compile(&stripped)?;
        let Some(out) = file(&mut done) else { break };
        // Preserve the writer's 5% floor only within a stripped 5% restore's
        // interval. A later mapper point can legitimately set 0–4%.
        for line in out.timing_points() {
            if line.line() < base.next_line_id() || line.uninherited() || line.volume().is_none_or(|v| v >= 5) {
                continue;
            }
            let end = original.partition_point(|p| p.time() <= line.time());
            if let Some(prior) = original[..end].last()
                && stale_restores.contains(&prior.line())
                && prior.volume() == Some(5)
            {
                let _ = out.set_field(line.line(), 5, "5");
            }
        }
        // One at a time, as the editor wrote them.
        for &(time_ms, TickPair { sound: TickSound { sample_set, custom_index, volume }, .. }) in &stale {
            *out = apply_tick_greenlines(out, &[TickWrite { time_ms, sample_set, custom_index, volume }]).0;
        }
    }
    Ok(done)
}

/// Inherited beat lengths as lazer reads them: `-100 / bl` clamped to `0.1..=10`, `1.0` when invalid.
fn same_velocity(a: f64, b: f64) -> bool {
    let velocity = |bl: f64| if bl < 0.0 && bl.is_finite() { (-100.0 / bl).clamp(0.1, 10.0) } else { 1.0 };
    (velocity(a) - velocity(b)).abs() < 1e-3
}

fn sample_set_to_osu(set: SampleSet) -> i32 {
    match set {
        SampleSet::Normal => 1,
        SampleSet::Soft => 2,
        SampleSet::Drum => 3,
    }
}

fn bank_str_to_osu(bank: &str) -> i32 {
    match bank {
        "normal" => 1,
        "soft" => 2,
        "drum" => 3,
        _ => 0,
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/tick_render.rs"]
mod tests;
