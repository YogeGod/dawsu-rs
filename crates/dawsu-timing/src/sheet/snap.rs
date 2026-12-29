use super::*;

#[cfg(test)]
mod tests;

pub const SNAP_DIVISORS: [u8; 11] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 16];

/// A reduced fraction of a beat in sound time. Whole beats are 0/1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapTick {
    pub time_ms: f64,
    pub numerator: u8,
    pub denominator: u8,
}

/// Borrow a validated sheet. Each tempo change restarts the subdivision count.
#[derive(Clone, Copy, Debug)]
pub struct SnapGrid<'a> {
    lines: &'a [Line],
    end: f64,
    divisor: u8,
}

impl<'a> SnapGrid<'a> {
    pub fn new(lines: &'a [Line], duration_ms: f64, divisor: u8) -> Self {
        if !SNAP_DIVISORS.contains(&divisor) || !(0.0..=MAX_TIME).contains(&duration_ms) {
            return Self { lines: &[], end: 0., divisor: 1 };
        }
        Self { lines, end: duration_ms, divisor }
    }

    pub fn nearest(&self, at_ms: f64) -> Option<SnapTick> {
        if !at_ms.is_finite() {
            return None;
        }
        let at = at_ms.clamp(0., self.end);
        match (self.between(0., at).next_back(), self.between(at, self.end).next()) {
            (Some(a), Some(b)) if b.time_ms - at + EPS < at - a.time_ms => Some(b),
            (Some(a), _) => Some(a),
            (None, b) => b,
        }
    }

    /// Ignore player seek jitter within 0.02 ms of the current tick.
    pub fn step(&self, at_ms: f64, forward: bool) -> Option<SnapTick> {
        if forward {
            self.between(at_ms + 0.02, self.end).find(|t| t.time_ms > at_ms + 0.02)
        } else {
            self.between(0., at_ms - 0.02).rfind(|t| t.time_ms < at_ms - 0.02)
        }
    }

    /// Closed visible interval. Binary searches limit work to overlapping lines.
    pub fn between(&self, start_ms: f64, end_ms: f64) -> impl DoubleEndedIterator<Item = SnapTick> + '_ {
        let start = start_ms.max(0.);
        let end = end_ms.min(self.end);
        let first = self.lines.partition_point(|l| l.time_ms <= start).saturating_sub(1);
        let limit = if start_ms.is_finite() && end_ms.is_finite() && start <= end && !self.lines.is_empty() {
            self.lines.partition_point(|l| l.time_ms <= end).max(1)
        } else {
            0
        };
        (first..limit).flat_map(move |i| {
            let l = self.lines[i];
            let next = self.lines.get(i + 1).map_or(f64::INFINITY, |n| n.time_ms);
            let d = f64::from(self.divisor);
            // Include one candidate on either side for roundoff at exact endpoints.
            let (lo, hi) = if valid_time(l.time_ms) && (100.0..=2000.0).contains(&l.beat_ms) {
                let lo = (((start - l.time_ms) * d / l.beat_ms).floor() as i32) - 1;
                let hi = (((end.min(next.max(start)) - l.time_ms) * d / l.beat_ms).ceil() as i32) + 1;
                (if i == 0 { lo } else { lo.max(0) }, hi)
            } else {
                (0, -1)
            };
            (lo..=hi).filter_map(move |k| {
                let mut time_ms = l.time_ms + f64::from(k) * l.beat_ms / d;
                // A projection can miss an exact anchor or song edge by a few ulps.
                // Keep the new anchor's tempo and fraction, and never round to the viewport.
                if k != 0 {
                    if next - time_ms <= EPS {
                        return None;
                    }
                    if (-EPS..=self.end + EPS).contains(&time_ms) {
                        time_ms = time_ms.clamp(0., self.end);
                    }
                }
                if time_ms < start || time_ms > end {
                    return None;
                }
                let n = k.rem_euclid(i32::from(self.divisor)) as u8;
                let (mut a, mut b) = (self.divisor, n);
                while b != 0 {
                    (a, b) = (b, a % b);
                }
                Some(SnapTick { time_ms, numerator: n / a, denominator: self.divisor / a })
            })
        })
    }
}

impl Sheet {
    pub(super) fn grid_tick(&self, at: f64, divisor: u8, end: f64) -> Result<SnapTick, String> {
        if !(0.0..=end).contains(&at) {
            return Err("Choose a place on the song.".into());
        }
        SnapGrid::new(&self.lines, end, divisor).nearest(at).ok_or_else(|| "Choose a beat grid and a valid snap divisor first.".into())
    }

    pub(super) fn grid_point(&mut self, at: f64, divisor: u8, downbeat: bool, found: &Analysis, end: f64) -> Result<String, String> {
        let tick = self.grid_tick(at, divisor, end)?;
        let t = tick.time_ms;
        // The beat display can omit a whole tick immediately before a tempo change.
        // Only delegate if the standard edit will land at the exact requested time.
        if tick.numerator == 0 && self.beats(end).iter().any(|b| (b.time_ms - t).abs() <= EPS) {
            let edit = if downbeat { Edit::Downbeat { at_ms: t } } else { Edit::Split { at_ms: t } };
            return self.change(edit, found, end);
        }
        let i = self.lines.partition_point(|l| l.time_ms <= t);
        let line = self.lines[i.saturating_sub(1)];
        // Pin the previous beat when a short join would hide it or a new
        // first line would change the phase of all backward projections.
        let position = (t - line.time_ms) / line.beat_ms;
        let base = line.time_ms + if tick.numerator == 0 { position.round() - 1. } else { position.floor() } * line.beat_ms;
        if i == 0 || (base > line.time_ms + EPS && t - base <= line.beat_ms * 0.5 + EPS) {
            self.insert(Line { time_ms: base, omit_first_bar: true, ..line });
        }
        self.insert(Line { time_ms: t, omit_first_bar: !downbeat, ..line });
        self.put_mark(t, false);
        Ok(if downbeat { format!("Beat 1 at {t:.2} ms.") } else { format!("New tempo starts at {t:.2} ms.") })
    }
}
