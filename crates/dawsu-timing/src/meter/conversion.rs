//! Project a local count into new red points. Everything stays in sound time.
use super::{EPS, LIMIT, MeterTrack, QuarterClock, Signature};
use crate::{Line, sheet::Sheet};

#[cfg(test)]
mod tests;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeterExport {
    #[default]
    Map,
    Exact,
    Split7,
}

const MAX_LINES: usize = 50_000;
const TOO_MANY: &str = "This conversion needs more than 50,000 timing points.";

fn speed_limit(bpm: f64) -> String {
    let rounded = format!("{bpm:.6}");
    let rate = rounded.trim_end_matches('0').trim_end_matches('.');
    let rate = if matches!(rate, "30" | "600") { bpm.to_string() } else { rate.to_owned() };
    format!("{rate} BPM. The limit is 30–600 BPM. Choose Keep map timing.")
}

pub fn export_lines(lines: &[Line], track: &MeterTrack, duration_ms: f64, mode: MeterExport) -> Result<Vec<Line>, String> {
    convert(lines, track, duration_ms, mode, None)
}

/// Cover map zero for pickups and resolve close generated barlines on the file grid.
/// The grid origin and all returned times are in sound milliseconds.
pub fn export_file_lines(lines: &[Line], track: &MeterTrack, duration_ms: f64, mode: MeterExport, grid_origin: f64) -> Result<Vec<Line>, String> {
    convert(lines, track, duration_ms, mode, Some(grid_origin))
}

fn convert(lines: &[Line], track: &MeterTrack, duration_ms: f64, mode: MeterExport, grid: Option<f64>) -> Result<Vec<Line>, String> {
    if mode == MeterExport::Map {
        return Ok(lines.to_vec());
    }
    track.validate()?;
    if lines.is_empty() || !(0.0..=LIMIT).contains(&duration_ms) || duration_ms == 0. {
        return Err("Choose timing lines and a song up to one hour long.".into());
    }
    if lines.len() > MAX_LINES {
        return Err(TOO_MANY.into());
    }
    for line in lines {
        if !(100.0..=2000.0).contains(&line.beat_ms) {
            let (n, d) = track.at(line.time_ms).map_or((line.meter, 4), |sig| (sig.numerator, sig.denominator));
            return Err(format!("{n}/{d} at {:.3} ms has a source tempo of {}", line.time_ms, speed_limit(line.bpm())));
        }
    }
    for pair in lines.windows(2) {
        if (pair[1].time_ms - pair[0].time_ms).abs() < 1. {
            return Err(too_close(pair[0].time_ms, pair[1].time_ms));
        }
    }
    Sheet::new(lines.to_vec()).validate()?;
    let clock = QuarterClock::new(lines);
    let anchor = lines.iter().find(|l| !l.omit_first_bar).unwrap_or(&lines[0]).time_ms;
    let changes = &track.changes[..track.changes.partition_point(|c| c.time_ms < duration_ms)];
    // A first point at the change would extrapolate its new tempo backwards.
    // Cover both audible time and osu! time, keeping the original bar phase.
    let pickup = if let Some(change) = changes.first().filter(|c| c.time_ms <= lines[0].time_ms + EPS) {
        let shift = grid.unwrap_or_default();
        if !(-60_000.0..=60_000.).contains(&shift) {
            return Err("Choose a valid map shift for the pickup.".into());
        }
        let first = shift.min(0.);
        (first < change.time_ms).then_some(first)
    } else {
        None
    };
    let mut result = Vec::with_capacity(lines.len());
    let mut used_split = false;
    let mut previous = None;
    let mut start = 0;
    for i in 0..=changes.len() {
        let until = changes.get(i).map_or(f64::INFINITY, |c| c.time_ms);
        let end = lines.partition_point(|l| l.time_ms < until - EPS);
        let originals = &lines[start..end];
        start = end;
        let (origin, sig) = if i > 0 {
            let change = &changes[i - 1];
            (change.time_ms, &change.signature)
        } else if let Some(sig) = &track.whole {
            (anchor, sig)
        } else {
            if let Some(first) = pickup {
                let line = lines[0];
                let bar = line.beat_ms * f64::from(line.meter);
                let time_ms = line.time_ms - ((line.time_ms - first) / bar).ceil() * bar;
                result.push(Line { time_ms, ..line });
            }
            result.extend_from_slice(originals);
            previous = result.last().map(|line| (line.time_ms, Marker::Original));
            continue;
        };
        let split = mode == MeterExport::Split7 && (sig.numerator, sig.denominator) == (7, 8);
        let section = Section { clock: &clock, sig, split, origin_q: clock.quarter(origin), end: until.min(duration_ms) };
        let mut times: Vec<_> = originals.iter().map(|l| l.time_ms).collect();
        let mut first = lines[0].time_ms;
        if i > 0 {
            if i == 1
                && pickup.is_some()
                && let Some(last) = result.last()
                && origin - last.time_ms <= EPS
            {
                return Err(too_close(last.time_ms, origin));
            }
            first = origin;
            times.push(origin);
        } else if let Some(zero) = pickup {
            if split {
                let pair = section.cycle(zero, 7.);
                let middle = clock.time(pair + 3.);
                first = if middle <= zero { middle } else { clock.time(pair) };
            } else {
                let width = f64::from(sig.numerator) * 4. / f64::from(sig.denominator);
                times.push(clock.time(section.cycle(zero, width)));
            }
        }
        if split {
            // Start at the pair containing the earliest pickup, even for negative quarters.
            let mut pair = section.cycle(first, 7.);
            while clock.time(pair) < section.end {
                for q in [pair, pair + 3.] {
                    let t = clock.time(q);
                    if t >= first - EPS && t < section.end - EPS {
                        times.push(t);
                    }
                }
                pair += 7.;
            }
        } else {
            // Omit hides just the initial barline. Reset at the next local downbeat
            // so osu! doesn't keep counting bars from an interior tempo change.
            let width = f64::from(sig.numerator) * 4. / f64::from(sig.denominator);
            for line in originals {
                let t = line.time_ms;
                let prev = section.cycle(t, width);
                let before = clock.time(prev);
                let after = clock.time(prev + width);
                if (before - t).abs() <= EPS || (after - t).abs() <= EPS {
                    continue;
                }
                // Even an implicit downbeat must remain distinct on the file grid.
                if t - before < 1.
                    && before >= lines[0].time_ms
                    && before < section.end
                    && ((before - origin).abs() <= EPS || rounded_boundary(before, t, grid).is_none())
                {
                    return Err(too_close(before, t));
                }
                if after < section.end - EPS {
                    times.push(after);
                }
            }
        }
        times.sort_unstable_by(f64::total_cmp);
        for time in times {
            let index = lines.partition_point(|l| l.time_ms <= time + EPS).saturating_sub(1);
            let base = lines[index];
            let t = if (base.time_ms - time).abs() <= EPS { base.time_ms } else { time };
            let marker = if t == base.time_ms {
                Marker::Original
            } else if i > 0 && (t - origin).abs() <= EPS {
                Marker::Change
            } else {
                Marker::Generated
            };
            // Keep the ideal time for deduplication, phase and all subsequent comparisons.
            let mut output_time = t;
            if let Some((prev, kind)) = previous {
                if (t - prev).abs() <= EPS {
                    continue;
                }
                if t - prev < 1. {
                    let blocked = || too_close(prev, t);
                    match (kind, marker) {
                        (Marker::Original, Marker::Generated) => output_time = rounded_boundary(t, prev, grid).ok_or_else(blocked)?,
                        (Marker::Generated, Marker::Original) => {
                            result.last_mut().ok_or_else(blocked)?.time_ms = rounded_boundary(prev, t, grid).ok_or_else(blocked)?;
                        }
                        _ => return Err(blocked()),
                    }
                }
            }
            if output_time != t && output_time >= section.end {
                return Err(format!("The rounded barline at {output_time:.6} ms would reach the end of the section."));
            }
            previous = Some((t, marker));
            if result.len() >= MAX_LINES {
                return Err(TOO_MANY.into());
            }
            result.push(Line { time_ms: output_time, ..section.project(t, base.beat_ms)? });
            used_split |= split && section.end > 0. && t < section.end;
        }
    }
    if mode == MeterExport::Split7 && !used_split {
        return Err("Choose a 7/8 section in the song to split into 3/4 and 4/4.".into());
    }
    let output = Sheet::new(result);
    output.validate()?;
    Ok(output.lines)
}

#[derive(Clone, Copy)]
enum Marker {
    Original,
    Change,
    Generated,
}

fn rounded_boundary(boundary: f64, original: f64, grid: Option<f64>) -> Option<f64> {
    let origin = grid?;
    let source = original - origin;
    let raw = boundary - origin;
    let tick = raw.round();
    let sound = tick + origin;
    // Reject ties and require identical integer output for modern and legacy maps.
    if origin.abs() <= 60_000.
        && source.fract() == 0.
        && source + origin == original
        && (sound - original).abs() >= 1.
        && (sound - boundary).abs() < 0.5 - EPS
        && sound - origin == tick
        && (raw - 24.).round() == tick - 24.
    {
        Some(sound)
    } else {
        None
    }
}

fn too_close(a: f64, b: f64) -> String {
    format!("Timing points at {a:.6} ms and {b:.6} ms would be less than 1 ms apart.")
}

struct Section<'a> {
    clock: &'a QuarterClock<'a>,
    sig: &'a Signature,
    split: bool,
    origin_q: f64,
    end: f64,
}

impl Section<'_> {
    fn cycle(&self, t: f64, width: f64) -> f64 {
        self.origin_q + ((self.clock.quarter(t) - self.origin_q) / width).floor() * width
    }

    fn project(&self, t: f64, beat_ms: f64) -> Result<Line, String> {
        let Signature { numerator, denominator, .. } = *self.sig;
        let scale = if self.split { 1. } else { 4. / f64::from(denominator) };
        let width = f64::from(numerator) * scale;
        let start = self.cycle(t, width);
        let near = |q| (self.clock.time(q) - t).abs() <= EPS;
        let downbeat = near(start) || near(start + width);
        let (meter, visible) = if self.split {
            let middle = self.clock.time(start + 3.);
            if downbeat || t < middle - EPS { (3, downbeat) } else { (4, near(start + 3.)) }
        } else {
            (numerator, downbeat)
        };
        let line = Line { time_ms: t, beat_ms: beat_ms * scale, meter, omit_first_bar: !visible };
        if !(100.0..=2000.0).contains(&line.beat_ms) {
            return Err(format!("{numerator}/{denominator} at {t:.3} ms would require {}", speed_limit(line.bpm())));
        }
        Ok(line)
    }
}
