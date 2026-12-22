//! Clean single green-line placement for [`crate::compile`] (no `+6 ms` / `+7 ms` restore stacks).
//!
//! When an object needs a green line for its custom index or volume, we place one green line at
//! its timestamp and defer any restoring green line to the next differing object's own timestamp
//! (or omit the restore completely when no later object before the next timing point needs the old
//! values). If a subsequent edited object in the same `compile()` call lands on a pending restore,
//! that pending restore is removed and shifted forward only if still needed. A `max_reader + 1 ms`
//! restore is only emitted when the next differing lookup is genuinely within 5 ms of `max_reader`
//! (for example a slider head edited alone while its own body at `start + 6 ms` stays unchanged).

use crate::compile::ProblemKind;
use crate::green_line_text::{beat_length_text, meter_and_effects, time_text};
use crate::lazer::control_points::{CONTROL_POINT_LENIENCY, ControlPoints, SamplePointData};
use dawsu_osu_format::{LineId, LineSnapshot, OsuFile};

/// The timing point an object part reads, with lazer's defaults when there is none.
pub(crate) struct Point<'a>(pub(crate) Option<&'a SamplePointData>);

impl Point<'_> {
    pub(crate) fn bank(&self) -> String {
        self.0.map_or_else(|| "normal".to_string(), |p| p.bank.clone())
    }
    pub(crate) fn index(&self) -> i32 {
        self.0.map_or(0, |p| p.custom_sample_bank).max(0)
    }
    pub(crate) fn volume(&self) -> i32 {
        self.0.map_or(100, |p| p.volume)
    }
    pub(crate) fn bank_number(&self) -> String {
        match self.bank().as_str() {
            "normal" => "1".into(),
            "soft" => "2".into(),
            "drum" => "3".into(),
            other => other.to_string(),
        }
    }
}

/// A green line to add before a part's lookup (green-line placement only).
pub(crate) struct Green {
    /// The earliest time the line may sit at.
    at: f64,
    pub(crate) lookup: f64,
    pub(crate) index: i32,
    pub(crate) volume: i32,
    /// Slider body lookup when this green line covers head + body together.
    pub(crate) body_lookup: Option<f64>,
    /// This object's own lookups that are meant to read the line.
    pub(crate) readers: Vec<f64>,
}

impl Green {
    /// For one part: the line at its lookup minus 5 ms.
    pub(crate) fn part(lookup: f64, index: i32, volume: i32) -> Green {
        Green { at: lookup - CONTROL_POINT_LENIENCY, lookup, index, volume, body_lookup: None, readers: vec![lookup] }
    }

    /// For a slider's body without its head: the line at the body's own lookup, 1 ms after the
    /// head's, where the head's restoring line goes too.
    pub(crate) fn body_alone(body_lookup: f64, index: i32, volume: i32) -> Green {
        Green { at: body_lookup, ..Green::part(body_lookup, index, volume) }
    }

    /// For a slider's head and body together: one line at the head's lookup minus 5 ms covering
    /// both `head_lookup` (`start + 5 ms`) and `body_lookup` (`start + 6 ms`).
    pub(crate) fn head_and_body(head_lookup: f64, body_lookup: f64, index: i32, volume: i32) -> Green {
        Green { body_lookup: Some(body_lookup), readers: vec![head_lookup, body_lookup], ..Green::part(head_lookup, index, volume) }
    }
}

/// A restoring green line inserted earlier in the current `compile()` call that can be consumed
/// and shifted forward if a later edited object lands on it.
#[derive(Clone, Debug)]
pub(crate) struct PendingRestore {
    pub(crate) id: LineId,
    /// Lazer time (`raw_time + offset`).
    pub(crate) time: f64,
    /// Exact line text so rollback can re-insert it if a later edit on the same object fails.
    pub(crate) text: String,
}

#[derive(Default, Clone, Debug)]
pub(crate) struct GreenState {
    pub(crate) pending: Vec<PendingRestore>,
    /// Existing green lines edited in place in this `compile()` call, as they were before the
    /// edit, so a refused object puts them back.
    pub(crate) edited: Vec<LineSnapshot>,
}

/// When a green line already sits at exactly `time` (lazer time), sets its index (when given) and
/// volume and keeps every other byte, instead of adding a second line at the same millisecond
/// that Save's same-time cleanup would keep in place of the mapper's line (owner decision
/// 2026-12-10). The sample set is left as written: the caller's values come from this
/// line, so lazer reads the same bank. Returns false when there is no such line.
fn edit_in_place(trial: &mut OsuFile, state: &mut GreenState, offset: f64, time: f64, index: Option<i32>, volume: i32) -> bool {
    const EPS: f64 = 1e-6;
    // Lazer reads the last line at one time; that is the one the caller's values came from.
    let Some(tp) = trial.timing_points().into_iter().rfind(|t| !t.uninherited() && (t.time() + offset - time).abs() <= EPS) else {
        return false;
    };
    let Some(snapshot) = trial.snapshot_line(tp.line()) else {
        return false;
    };
    // Compared as lazer reads them (index below 0 is 0, volume clamped to 0-100), so a field that
    // already plays the wanted value keeps its bytes, for example a volume written as 120.
    let (index_now, volume_now) = (tp.sample_index().map(|i| i.max(0)), tp.volume().map(|v| v.clamp(0, 100)));
    let mut changed = false;
    for (field, current, want) in [(4, index_now, index), (5, volume_now, Some(volume))] {
        let Some(want) = want else { continue };
        if current != Some(want) {
            if trial.set_field(tp.line(), field, &want.to_string()).is_err() {
                trial.restore_line(snapshot);
                return false;
            }
            changed = true;
        }
    }
    if changed {
        if tp.sample_set() == Some(0) && trial.set_field(tp.line(), 3, "2").is_err() {
            trial.restore_line(snapshot);
            return false;
        }
        state.edited.push(snapshot);
    }
    true
}

fn format_green(trial: &OsuFile, offset: f64, time: f64, point: &Point<'_>, index: i32, volume: i32) -> String {
    let (meter, effects) = meter_and_effects(trial, offset, time);
    format!("{},{},{meter},{},{index},{volume},0,{effects}", time_text(time - offset), beat_length_text(trial, offset, time), point.bank_number())
}

/// Puts consumed pending restores back after a refused placement. Each one is also recorded in
/// `removed_this_obj` under its old id, so a rollback of the whole object (which removes every line
/// added since its mark, these re-inserted ones included) re-inserts it again.
fn restore_consumed(
    trial: &mut OsuFile,
    cp: &mut ControlPoints,
    state: &mut GreenState,
    removed_this_obj: &mut Vec<PendingRestore>,
    consumed: Vec<PendingRestore>,
) {
    if consumed.is_empty() {
        return;
    }
    for pr in consumed {
        removed_this_obj.push(pr.clone());
        let new_id = trial.insert_green_line(&pr.text);
        state.pending.push(PendingRestore { id: new_id, time: pr.time, text: pr.text });
    }
    *cp = ControlPoints::from_file(trial);
}

/// Adds a green line at `g.at` (or 1 ms after an intervening mapper line still at or before
/// `g.lookup`) giving its readers `g.index` and `g.volume`, and schedules a restoring line
/// at the next differing lookup's own timestamp when needed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn place_green(
    trial: &mut OsuFile,
    cp: &mut ControlPoints,
    state: &mut GreenState,
    removed_this_obj: &mut Vec<PendingRestore>,
    offset: f64,
    lookups: &[(f64, LineId)],
    own: LineId,
    g: &Green,
) -> Result<(), ProblemKind> {
    const EPS: f64 = 1e-6;
    let max_reader = g.readers.iter().copied().fold(g.lookup, f64::max);
    let base_at = g.at;
    let other = |t: f64, line: LineId| !(line == own && g.readers.contains(&t));

    // Snapshot control points before consuming any pending restore from this compile() call so
    // any forwarded restore line still restores the true pre-edit values.
    let cp_before = cp.clone();
    let mut consumed = Vec::new();
    let mut keep = Vec::with_capacity(state.pending.len());
    for pr in state.pending.drain(..) {
        if pr.time >= base_at - EPS && pr.time <= max_reader + EPS {
            let _ = trial.remove_green_line(pr.id);
            consumed.push(pr);
        } else {
            keep.push(pr);
        }
    }
    state.pending = keep;
    if !consumed.is_empty() {
        *cp = ControlPoints::from_file(trial);
    }

    let lines = trial.timing_points();
    let mut at = base_at;
    if let Some(last) = lines.iter().map(|t| t.time() + offset).filter(|&t| t > at && t <= g.lookup).reduce(f64::max) {
        at = last + 1.0;
        if at > g.lookup {
            restore_consumed(trial, cp, state, removed_this_obj, consumed);
            return Err(ProblemKind::LookupWindowTaken);
        }
    }

    let first = lines.iter().map(|t| t.time() + offset).fold(f64::INFINITY, f64::min);
    if at <= first && lookups.iter().any(|(t, line)| other(*t, *line) && *t < at) {
        restore_consumed(trial, cp, state, removed_this_obj, consumed);
        return Err(ProblemKind::LookupWindowTaken);
    }

    let mut has_body_green = false;
    for t in &lines {
        let time = t.time() + offset;
        if time <= at || time > max_reader + EPS {
            continue;
        }
        if g.body_lookup.is_some_and(|bl| !t.uninherited() && (time - bl).abs() <= EPS) {
            has_body_green = true;
        } else {
            restore_consumed(trial, cp, state, removed_this_obj, consumed);
            return Err(ProblemKind::LookupWindowTaken);
        }
    }

    if lookups.iter().any(|(t, line)| other(*t, *line) && *t >= at && *t <= max_reader) {
        restore_consumed(trial, cp, state, removed_this_obj, consumed);
        return Err(ProblemKind::LookupWindowTaken);
    }

    let before = Point(cp.sample_point_at(g.lookup));
    let head_write = before.index() != g.index || before.volume() != g.volume;
    let before_body = has_body_green.then(|| Point(cp.sample_point_at(g.body_lookup.unwrap())));
    let body_write = before_body.as_ref().is_some_and(|b| b.volume() != g.volume);
    if !head_write && !body_write && consumed.is_empty() {
        return Ok(());
    }

    let next_tp = lines.iter().map(|t| t.time() + offset).filter(|&t| t > max_reader + EPS).reduce(f64::min);
    let next_lookup = lookups.iter().filter(|(t, line)| other(*t, *line) && *t > max_reader).map(|(t, _)| *t).reduce(f64::min);

    let mut restore: Option<(f64, String)> = None;
    if let Some(next_l) = next_lookup
        && next_tp.is_none_or(|tp_t| next_l + EPS < tp_t)
    {
        let cand_restore = if next_l > max_reader + CONTROL_POINT_LENIENCY { next_l - CONTROL_POINT_LENIENCY } else { max_reader + 1.0 };
        if cand_restore > next_l {
            restore_consumed(trial, cp, state, removed_this_obj, consumed);
            return Err(ProblemKind::LookupWindowTaken);
        }
        let after = Point(cp_before.sample_point_at(cand_restore));
        let (eff_bank, eff_idx, eff_vol) = if let Some(bb) = &before_body { (bb.bank(), bb.index(), g.volume) } else { (before.bank(), g.index, g.volume) };
        if (after.index(), after.volume()) != (eff_idx, eff_vol) || after.bank() != eff_bank {
            let text = format_green(trial, offset, cand_restore, &after, after.index(), after.volume());
            restore = Some((cand_restore, text));
        }
    }

    let head_text = head_write.then(|| format_green(trial, offset, at, &before, g.index, g.volume));
    let body_text =
        before_body.as_ref().filter(|b| b.volume() != g.volume).map(|b| format_green(trial, offset, g.body_lookup.unwrap(), b, b.index(), g.volume));

    if let Some(line) = head_text
        && !edit_in_place(trial, state, offset, at, Some(g.index), g.volume)
    {
        trial.insert_green_line(&line);
    }
    if let Some(line) = body_text
        && !edit_in_place(trial, state, offset, g.body_lookup.unwrap(), None, g.volume)
    {
        trial.insert_green_line(&line);
    }
    if let Some((restore_time, restore_str)) = restore {
        let id = trial.insert_green_line(&restore_str);
        state.pending.push(PendingRestore { id, time: restore_time, text: restore_str });
    }
    removed_this_obj.extend(consumed);
    *cp = ControlPoints::from_file(trial);
    Ok(())
}

/// When an edited circle/spinner (with `i_raw == 0 && v_raw == 0`) lands on a `PendingRestore`
/// from an earlier object in this `compile()` call and wants the exact `(index, volume)` already
/// carried by the running green line behind that pending restore, consumes and forwards the
/// pending restore so the section stays on one single green line.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_inherit_pending(
    trial: &mut OsuFile,
    cp: &mut ControlPoints,
    state: &mut GreenState,
    removed_this_obj: &mut Vec<PendingRestore>,
    offset: f64,
    lookups: &[(f64, LineId)],
    own: LineId,
    lookup: f64,
    want_index: Option<u32>,
    want_volume: i32,
) -> bool {
    const EPS: f64 = 1e-6;
    let base_at = lookup - CONTROL_POINT_LENIENCY;
    if !state.pending.iter().any(|pr| pr.time >= base_at - EPS && pr.time <= lookup + EPS) {
        return false;
    }
    let mut probe_file = trial.clone();
    for pr in &state.pending {
        if pr.time >= base_at - EPS && pr.time <= lookup + EPS {
            let _ = probe_file.remove_green_line(pr.id);
        }
    }
    let probe_cp = ControlPoints::from_file(&probe_file);
    let behind = Point(probe_cp.sample_point_at(lookup));
    if behind.volume() != want_volume || want_index.is_some_and(|w| behind.index() != w as i32) {
        return false;
    }
    let g = Green::part(lookup, behind.index(), want_volume);
    place_green(trial, cp, state, removed_this_obj, offset, lookups, own, &g).is_ok()
}
