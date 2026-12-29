//! Splice a proposed grid only after projecting it through the normal sheet rules.
use super::*;

#[cfg(test)]
mod tests;

pub(crate) struct Window {
    pub times: Vec<f64>,
    pub pinned: Vec<bool>,
    // Gaps interrupted by a red line are not beats. Only count-preserving
    // fits freeze their endpoints, so Auto may still choose a fresh count.
    pub interrupted: Vec<bool>,
    pub range: (f64, f64),
    whole: bool,
    grid: Vec<Beat>,
    start: usize,
}

pub(crate) fn window(sheet: &Sheet, end: f64, range: Option<(f64, f64)>) -> Result<Window, String> {
    sheet.validate()?;
    let (a, b) = range.unwrap_or((0., end));
    if !valid_time(end) || end <= 0. || !a.is_finite() || !b.is_finite() || a >= b {
        return Err("Choose a passage on the song.".into());
    }
    let grid = sheet.beats(end);
    let start = grid.partition_point(|beat| beat.time_ms < a.max(0.));
    let stop = grid.partition_point(|beat| beat.time_ms <= b.min(end));
    let passage = &grid[start..stop.max(start)];
    // Rounding both red lines to integer milliseconds can shift a full beat
    // by up to 1 ms. The unshifted gap must still be legal for the fitter.
    let interrupted = passage
        .windows(2)
        .map(|p| {
            let gap = p[1].time_ms - p[0].time_ms;
            (gap - p[0].beat_ms).abs() > 1. + EPS || !(100. - EPS..=2000. + EPS).contains(&gap)
        })
        .collect();
    let times: Vec<_> = passage.iter().map(|beat| beat.time_ms).collect();
    if range.is_some() && times.len() < 3 {
        return Err("Select at least three existing beats.".into());
    }
    let mut pinned = vec![false; times.len()];
    if !times.is_empty() {
        pinned[0] = true;
        pinned[times.len() - 1] = true;
        for m in &sheet.marks {
            let i = times.partition_point(|&t| t < m.time_ms - EPS);
            if i < times.len() {
                pinned[i] = true;
            }
            if i > 0 && times.get(i).is_none_or(|t| (*t - m.time_ms).abs() > EPS) {
                pinned[i - 1] = true;
            }
        }
    }
    let whole = range.is_none();
    let range = if range.is_some() { (times[0], times[times.len() - 1]) } else { (0., end) };
    Ok(Window { times, pinned, interrupted, range, whole, grid, start })
}

fn poll(cancel: &dyn Fn() -> bool) -> Result<(), String> {
    if cancel() { Err(crate::CANCELLED.into()) } else { Ok(()) }
}

pub(crate) fn rebuild(sheet: &Sheet, w: &Window, times: &[f64], end: f64, cancel: &dyn Fn() -> bool) -> Result<Sheet, String> {
    poll(cancel)?;
    if times.len() != w.times.len()
        || times.len() < 3
        || times.windows(2).any(|p| p[0] >= p[1])
        || times.iter().enumerate().any(|(i, &t)| !valid_time(t) || w.pinned[i] && (t - w.times[i]).abs() > EPS)
    {
        return Err("Keep the passage ends and marked beats in place.".into());
    }
    let mut beats = w.grid[w.start..w.start + times.len()].to_vec();
    for (beat, &t) in beats.iter_mut().zip(times) {
        beat.time_ms = t;
    }
    splice(sheet, w, &beats, end, false, cancel)
}

pub(crate) fn automatic(sheet: &Sheet, w: &Window, local: &[Line], end: f64, cancel: &dyn Fn() -> bool) -> Result<Sheet, String> {
    poll(cancel)?;
    if local.is_empty() || !valid_lines(local) {
        return Err("No usable automatic timing here.".into());
    }
    if w.whole {
        let mut out = sheet.clone();
        out.replace_lines(local.to_vec())?;
        poll(cancel)?;
        if !sheet.marks.is_empty() {
            check_marks(sheet, &w.grid, &out, &out.beats(end), cancel)?;
        }
        return Ok(out);
    }
    let (a, b) = w.range;
    let mut beats = vec![w.grid[w.start]];
    // Replace the nearest fresh pulses at the joins with the original anchors.
    let crop = Sheet::new(local.to_vec()).beats(b);
    for (i, mut beat) in crop.iter().copied().enumerate() {
        if beat.time_ms > a + beat.beat_ms * 0.5 + EPS && beat.time_ms < b - beat.beat_ms * 0.5 - EPS {
            // The crop can start on any beat of a bar. Count from the pinned
            // beat until the crop itself changes meter or cuts a bar short.
            let prior = *beats.last().unwrap();
            if prior.meter == beat.meter && (i == 0 || (crop[i - 1].meter == beat.meter && beat.index == (crop[i - 1].index + 1) % beat.meter)) {
                beat.index = (prior.index + 1) % beat.meter;
            }
            beats.push(beat);
        }
    }
    if beats.len() < 2 {
        return Err("No new beats between these ends.".into());
    }
    beats.push(w.grid[w.start + w.times.len() - 1]);
    // A crop has no reliable bar origin. Keep the existing accents when
    // the count agrees, even if S1 starts its first bar on a different beat.
    if beats.len() == w.times.len() {
        for (beat, old) in beats.iter_mut().zip(&w.grid[w.start..]) {
            *beat = Beat { time_ms: beat.time_ms, ..*old };
        }
        return splice(sheet, w, &beats, end, false, cancel);
    }
    splice(sheet, w, &beats, end, true, cancel)
}

fn same_phase(a: Beat, b: Beat) -> bool {
    a.meter == b.meter && a.index == b.index
}

// A lock may belong to a half or third. A coincident click on another
// subdivision or another beat of the bar is not the same musical position.
fn position(sheet: &Sheet, grid: &[Beat], mark: Mark) -> Option<(u8, u8, i32)> {
    let i = sheet.lines.partition_point(|l| l.time_ms <= mark.time_ms);
    let line = *sheet.lines.get(i.saturating_sub(1))?;
    let limit = if mark.locked { 0.5 } else { sheet.tolerance_ms };
    let base = supporting_beat(line, sheet.lines.get(i), mark.time_ms, limit, true)?;
    let beat = grid.get(grid.partition_point(|b| b.time_ms < base - EPS))?;
    if (beat.time_ms - base).abs() > EPS {
        return None;
    }
    let sixths = ((mark.time_ms - base) * 6. / beat.beat_ms).round() as i32;
    Some((beat.meter, beat.index, sixths))
}

fn check_marks(sheet: &Sheet, old: &[Beat], out: &Sheet, new: &[Beat], cancel: &dyn Fn() -> bool) -> Result<(), String> {
    for (i, &mark) in sheet.marks.iter().enumerate() {
        if i.is_multiple_of(512) {
            poll(cancel)?;
        }
        if let Some(before) = position(sheet, old, mark)
            && Some(before) != position(out, new, mark)
        {
            return Err("This count changes a marked beat or subdivision. Try Tight or a shorter passage.".into());
        }
    }
    Ok(())
}

// Extend a straight run while its endpoint slope fits every previous click.
// Stop at pins, meter changes and downbeats that cut a bar short.
fn run(beats: &[Beat], pins: &[bool], i: usize, cancel: &dyn Fn() -> bool) -> Result<(usize, f64), String> {
    let mut lo: f64 = 100.;
    let mut hi: f64 = 2000.;
    let mut last = i;
    for j in i + 1..beats.len() {
        if j.is_multiple_of(512) {
            poll(cancel)?;
        }
        let n = (j - i) as f64;
        let slope = (beats[j].time_ms - beats[i].time_ms) / n;
        if slope < lo - EPS || slope > hi + EPS {
            break;
        }
        last = j;
        if pins[j]
            || (beats[i].index != 0 && beats[j].index == 0)
            || beats[j].meter != beats[i].meter
            || beats[j].index != (beats[j - 1].index + 1) % beats[i].meter
        {
            break;
        }
        lo = lo.max(slope - 1. / n);
        hi = hi.min(slope + 1. / n);
    }
    if last == i {
        // A real timing line can truncate an interval to less than 100 ms.
        // Keep the anchor and let projection decide if this join is legal.
        return Ok((i + 1, beats[i].beat_ms));
    }
    Ok((last, ((beats[last].time_ms - beats[i].time_ms) / (last - i) as f64).clamp(100., 2000.)))
}

fn splice(sheet: &Sheet, w: &Window, beats: &[Beat], end: f64, auto: bool, cancel: &dyn Fn() -> bool) -> Result<Sheet, String> {
    poll(cancel)?;
    let old = &w.grid[w.start..w.start + w.times.len()];
    let last = beats.len() - 1;
    let a = beats[0].time_ms;
    let b = beats[last].time_ms;
    if old.len() == beats.len() && old.iter().zip(beats).all(|(&x, &y)| same_phase(x, y) && (x.time_ms - y.time_ms).abs() <= EPS) {
        return Ok(sheet.clone());
    }
    let mut pins = vec![false; beats.len()];
    for (i, &pin) in w.pinned.iter().enumerate() {
        if !pin {
            continue;
        }
        let j = beats.partition_point(|x| x.time_ms < old[i].time_ms - EPS);
        if beats.get(j).is_none_or(|x| (x.time_ms - old[i].time_ms).abs() > EPS) {
            return Err("This count would move a marked beat. Try Tight or a shorter passage.".into());
        }
        pins[j] = pin;
    }
    // Even a rounding residual is not a tempo change. Preserve the exact
    // original period whenever both ends of a non-exact join stayed put.
    let mut interrupted = vec![None; beats.len()];
    for pair in old.windows(2) {
        let [from, to] = [pair[0], pair[1]];
        if (to.time_ms - from.time_ms - from.beat_ms).abs() <= EPS {
            continue;
        }
        let i = beats.partition_point(|beat| beat.time_ms < from.time_ms - EPS);
        if i < last && (beats[i].time_ms - from.time_ms).abs() <= EPS && (beats[i + 1].time_ms - to.time_ms).abs() <= EPS {
            interrupted[i] = Some(from.beat_ms);
            pins[i] = true;
            pins[i + 1] = true;
        }
    }
    let mut out = sheet.clone();
    out.lines.retain(|l| l.time_ms < a - EPS);
    let mut first_bar = sheet.lines.iter().find(|l| !l.omit_first_bar).map(|l| l.time_ms);
    // The first visible downbeat numbers every preceding pickup backwards.
    if !auto
        && let Some(t) = first_bar
        && let Some(k) = old.iter().position(|x| (x.time_ms - t).abs() <= EPS)
    {
        first_bar = Some(beats[k].time_ms);
        pins[k] = true;
    }
    let tail = sheet.lines.partition_point(|l| l.time_ms < b - EPS);
    let restore = sheet.lines.get(tail).is_none_or(|l| l.time_ms > b + EPS);
    let mut i = 0;
    while i < last || (i == last && restore) {
        poll(cancel)?;
        let beat = beats[i];
        let (j, period) = if i == last || interrupted[i].is_some() { (i + 1, interrupted[i].unwrap_or(beat.beat_ms)) } else { run(beats, &pins, i, cancel)? };
        // Endpoint subtraction can lose the last bits of a fractional BPM.
        let period = if (period - beat.beat_ms).abs() <= 1e-10 { beat.beat_ms } else { period };
        let pickup = first_bar.is_some_and(|t| beat.time_ms < t - EPS);
        let omit_first_bar = beat.index != 0 || pickup;
        let line = Line { omit_first_bar, ..Line::new(beat.time_ms, period, beat.meter) };
        // Backward projection is only relevant for playable pickup beats.
        if i == 0
            && out.lines.is_empty()
            && line != sheet.lines[0]
            && let Some(guard) = w.grid[..w.start].iter().find(|x| x.time_ms >= 0.)
        {
            out.lines.push(Line { omit_first_bar: first_bar.is_some(), ..Line::new(guard.time_ms, guard.beat_ms, guard.meter) });
        }
        let previous = if i > 0 { Some(&beats[i - 1]) } else { w.grid[..w.start].last() };
        let redundant = out.lines.last().is_some_and(|l| {
            let n = ((beat.time_ms - l.time_ms) / l.beat_ms).round();
            (l.time_ms + n * l.beat_ms - beat.time_ms).abs() <= EPS && l.beat_ms == period && l.meter == beat.meter
        }) && (i == 0 || interrupted[i - 1].is_none())
            // Only an explicit anchor survives a reset within half a beat (see Sheet::beats).
            && beats.get(i + 1).is_none_or(|next| next.time_ms - beat.time_ms > period * 0.5 + EPS)
            && first_bar.is_none_or(|t| (t - beat.time_ms).abs() > EPS)
            && (omit_first_bar || out.lines.last().is_none_or(|l| !l.omit_first_bar))
            && previous.is_some_and(|p| beat.index == (p.index + 1) % beat.meter);
        // The last playable beat needs no tempo restore if the preceding
        // run lands on it, with no extra click or marked subdivision after it.
        let open_tail = i == last
            && w.whole
            && tail == sheet.lines.len()
            && sheet.marks.last().is_none_or(|m| m.time_ms < b)
            && previous.is_some_and(|p| p.meter == beat.meter && beat.index == (p.index + 1) % beat.meter)
            && first_bar.is_none_or(|t| (t - b).abs() > EPS)
            && out.lines.last().is_some_and(|l| {
                let n = ((b - l.time_ms) / l.beat_ms).round();
                (l.time_ms + n * l.beat_ms - b).abs() <= EPS && b + l.beat_ms > end + EPS
            });
        if !redundant && !open_tail {
            out.lines.push(line);
        }
        i = j;
    }
    // A hidden tempo line carries phase in the editor. Export only stores
    // the omit flag, so explicitly restart the next bar as Sheet::split does.
    let beat = beats[last];
    if restore && beat.index != 0 && out.lines.last().is_some_and(|l| l.omit_first_bar) && first_bar.is_some_and(|t| t <= b + EPS) {
        let reset = b + f64::from(beat.meter - beat.index) * beat.beat_ms;
        if reset <= end + EPS && sheet.lines.get(tail).is_none_or(|l| l.time_ms >= reset + beat.beat_ms - EPS) {
            out.lines.push(Line::new(reset, beat.beat_ms, beat.meter));
        }
    }
    out.lines.extend_from_slice(&sheet.lines[tail..]);
    // When the pickup tempo stays unchanged the next anchor already
    // projects it backwards. Remove only hidden lines we just synthesized.
    while out.lines.len() >= 2 && out.lines[0].time_ms < sheet.lines[0].time_ms - EPS && out.lines[0].omit_first_bar {
        let (x, y) = (out.lines[0], out.lines[1]);
        let n = ((y.time_ms - x.time_ms) / x.beat_ms).round();
        if x.meter != y.meter || x.beat_ms != y.beat_ms || (x.time_ms + n * x.beat_ms - y.time_ms).abs() > EPS {
            break;
        }
        out.lines.remove(0);
    }
    out.validate()?;
    poll(cancel)?;
    let projected = out.beats(end);
    check_marks(sheet, &w.grid, &out, &projected, cancel)?;
    let mismatch = if a <= sheet.lines[0].time_ms + EPS {
        "Cannot preserve the pickup before the first timing line."
    } else {
        "This timing would change the surrounding beats or bar accents."
    };
    // Sheet::beats pads both ends with display bars. Their lengths can
    // change with the first and last tempo. Compare the entire playable grid.
    let start = w.grid.partition_point(|x| x.time_ms < 0.);
    let stop = w.grid.partition_point(|x| x.time_ms <= end);
    let prefix = &w.grid[start..w.start];
    let suffix = &w.grid[w.start + old.len()..stop];
    let playable = &projected[projected.partition_point(|x| x.time_ms < 0.)..projected.partition_point(|x| x.time_ms <= end)];
    if playable.len() != prefix.len() + beats.len() + suffix.len() {
        return Err(mismatch.into());
    }
    for (i, (&x, &y)) in prefix.iter().chain(beats).chain(suffix).zip(playable).enumerate() {
        let i = i + start;
        if i.is_multiple_of(512) {
            poll(cancel)?;
        }
        let inside = i > w.start && i < w.start + last;
        let exact = !inside || pins[i - w.start];
        if (x.time_ms - y.time_ms).abs() > if exact { EPS } else { 1. + EPS }
            || (!auto && x.bar != y.bar)
            || ((!inside || !auto) && !same_phase(x, y))
            || (!inside && i != w.start && !(w.whole && i == w.start + last) && x.beat_ms != y.beat_ms)
        {
            return Err(mismatch.into());
        }
    }
    Ok(out)
}
