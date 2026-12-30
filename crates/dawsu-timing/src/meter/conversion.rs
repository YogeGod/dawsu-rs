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
    let mut result = Vec::with_capacity(lines.len());
    let mut used_split = false;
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
            result.extend_from_slice(originals);
            continue;
        };
        let split = mode == MeterExport::Split7 && (sig.numerator, sig.denominator) == (7, 8);
        used_split |= split && until > 0.;
        let section = Section { clock: &clock, sig, split, origin_q: clock.quarter(origin), end: until.min(duration_ms) };
        let mut times: Vec<_> = originals.iter().map(|l| l.time_ms).collect();
        if i > 0 {
            times.push(origin);
        }
        if split {
            // Start at the pair containing the earliest pickup, even for negative quarters.
            let first = if i == 0 { lines[0].time_ms } else { origin };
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
                if t - before < 1. && before >= lines[0].time_ms && before < section.end {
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
            if let Some(last) = result.last() {
                if (t - last.time_ms).abs() <= EPS {
                    continue;
                }
                if t - last.time_ms < 1. {
                    return Err(too_close(last.time_ms, t));
                }
            }
            if result.len() >= MAX_LINES {
                return Err(TOO_MANY.into());
            }
            result.push(section.project(t, base.beat_ms)?);
        }
    }
    if mode == MeterExport::Split7 && !used_split {
        return Err("Choose a 7/8 section in the song to split into 3/4 and 4/4.".into());
    }
    let output = Sheet::new(result);
    output.validate()?;
    Ok(output.lines)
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
