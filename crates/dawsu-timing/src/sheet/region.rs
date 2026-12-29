//! Splice a proposed grid only after projecting it through the normal sheet rules.
use super::*;

#[cfg(test)]
mod tests;

pub(crate) struct Window {
    pub times: Vec<f64>,
    pub pinned: Vec<bool>,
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
    let times: Vec<_> = grid[start..stop.max(start)].iter().map(|beat| beat.time_ms).collect();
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
    Ok(Window { times, pinned, range, whole, grid, start })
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
        return Ok(out);
    }
    let (a, b) = w.range;
    let mut beats = vec![w.grid[w.start]];
    // Replace the nearest fresh pulses at the joins with the original anchors.
    for beat in Sheet::new(local.to_vec()).beats(b) {
        if beat.time_ms > a + beat.beat_ms * 0.5 + EPS && beat.time_ms < b - beat.beat_ms * 0.5 - EPS {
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
            return Err("This count would move a marked beat.".into());
        }
        pins[j] = pin;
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
    // Without a previous line the new tempo would also run backwards.
    if out.lines.is_empty() && w.start > 0 {
        let guard = w.grid[..w.start].iter().rev().find(|x| x.index == 0).ok_or("Cannot preserve the pickup before this passage.")?;
        out.lines.push(Line { omit_first_bar: first_bar.is_some(), ..Line::new(guard.time_ms, guard.beat_ms, guard.meter) });
    }
    let mut i = 0;
    while i < last {
        poll(cancel)?;
        let (j, period) = run(beats, &pins, i, cancel)?;
        let beat = beats[i];
        let pickup = first_bar.is_some_and(|t| beat.time_ms < t - EPS);
        let omit_first_bar = beat.index != 0 || pickup;
        let previous = if i > 0 { Some(&beats[i - 1]) } else { w.grid[..w.start].last() };
        let redundant = out.lines.last().is_some_and(|l| {
            let n = ((beat.time_ms - l.time_ms) / l.beat_ms).round();
            (l.time_ms + n * l.beat_ms - beat.time_ms).abs() <= EPS && (l.beat_ms - period).abs() <= 1e-10 && l.meter == beat.meter
        }) && first_bar.is_none_or(|t| (t - beat.time_ms).abs() > EPS)
            && (omit_first_bar || out.lines.last().is_none_or(|l| !l.omit_first_bar))
            && previous.is_some_and(|p| beat.index == (p.index + 1) % beat.meter);
        if !redundant {
            out.lines.push(Line { omit_first_bar, ..Line::new(beat.time_ms, period, beat.meter) });
        }
        i = j;
    }
    let tail = sheet.lines.partition_point(|l| l.time_ms < b - EPS);
    if sheet.lines.get(tail).is_none_or(|l| l.time_ms > b + EPS) {
        let beat = beats[last];
        out.lines.push(Line { omit_first_bar: beat.index != 0 || first_bar.is_some_and(|t| b < t - EPS), ..Line::new(b, beat.beat_ms, beat.meter) });
    }
    out.lines.extend_from_slice(&sheet.lines[tail..]);
    out.validate()?;
    poll(cancel)?;
    let projected = out.beats(end);
    let mismatch = if a <= sheet.lines[0].time_ms + EPS {
        "Cannot preserve the pickup before the first timing line."
    } else {
        "This timing would change the surrounding beats or bar accents."
    };
    if projected.len() != w.grid.len() - old.len() + beats.len() {
        return Err(mismatch.into());
    }
    for (i, (&x, &y)) in w.grid[..w.start].iter().chain(beats).chain(&w.grid[w.start + old.len()..]).zip(&projected).enumerate() {
        if i.is_multiple_of(512) {
            poll(cancel)?;
        }
        let inside = i > w.start && i < w.start + last;
        let exact = !inside || pins[i - w.start];
        if (x.time_ms - y.time_ms).abs() > if exact { EPS } else { 1. + EPS }
            || (!auto && x.bar != y.bar)
            || ((!inside || !auto) && !same_phase(x, y))
            || (!inside && i != w.start && x.beat_ms != y.beat_ms)
        {
            return Err(mismatch.into());
        }
    }
    Ok(out)
}
