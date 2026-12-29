use super::*;

// Continuous beat coordinates, as in look_spec.Pulse. Red lines give the
// exact endpoints, their BPM estimates how many beats lie between them.
pub(super) struct Pulse<'a> {
    lines: &'a [Line],
    ticks: Vec<f64>,
}
impl<'a> Pulse<'a> {
    pub(super) fn new(lines: &'a [Line]) -> Option<Self> {
        if lines.is_empty() || !valid_lines(lines) {
            return None;
        }
        let mut ticks = vec![0.];
        for pair in lines.windows(2) {
            let n = ((pair[1].time_ms - pair[0].time_ms) / pair[0].beat_ms).round_ties_even().max(1.);
            ticks.push(ticks.last()? + n);
        }
        Some(Self { lines, ticks })
    }
    fn period(&self, i: usize) -> f64 {
        if i + 1 == self.lines.len() {
            return self.lines[i].beat_ms;
        }
        (self.lines[i + 1].time_ms - self.lines[i].time_ms) / (self.ticks[i + 1] - self.ticks[i])
    }
    fn at(&self, t: f64) -> f64 {
        let i = self.lines.partition_point(|l| l.time_ms <= t).saturating_sub(1);
        let d = if t < self.lines[0].time_ms { self.lines[0].beat_ms } else { self.period(i) };
        self.ticks[i] + (t - self.lines[i].time_ms) / d
    }
    fn when(&self, k: f64) -> f64 {
        let i = self.ticks.partition_point(|&x| x <= k).saturating_sub(1);
        let d = if k < 0. { self.lines[0].beat_ms } else { self.period(i) };
        self.lines[i].time_ms + (k - self.ticks[i]) * d
    }
    fn fit(&self, u: f64, w: f64, n: f64) -> Option<(f64, f64)> {
        let (a, b) = (self.at(u), self.at(w));
        let pace = (b - a) / n;
        let ratios = [1., 0.5, 2., 2. / 3., 1.5, 1. / 3., 3., 0.75, 4. / 3.];
        let error = |r: f64| (r / pace).ln().abs();
        let r = ratios.into_iter().min_by(|&x, &y| error(x).total_cmp(&error(y)))?;
        let phase = (a + b + n * r) * 0.5;
        ((self.when(phase) - self.when(phase - n * r) - (w - u)).abs() <= 13.).then_some((r, phase))
    }
    pub(super) fn bends(&self, u: f64, w: f64, n: f64) -> bool {
        let Some((r, phase)) = self.fit(u, w, n) else { return true };
        let now = self.when(phase);
        let p = (now - self.when(phase - n * r)) / n;
        (1..=4).any(|k| {
            let k = f64::from(k);
            (self.when(phase + k * r) - now - k * p).abs() > 5. + EPS
        })
    }
    // A count correction ends when the old clock makes the same jump.
    // A small phase edit ends at a bend. Offbeats survive tempo changes.
    fn release(&self, w: f64, p: f64, meter: u8, fit: Option<(f64, f64)>) -> f64 {
        let mut cut = if fit.is_some() { f64::INFINITY } else { w + p * f64::from(meter) };
        for pair in self.lines.windows(2) {
            let t = pair[1].time_ms;
            let change = pair[1].beat_ms / pair[0].beat_ms;
            if t < w - 0.25 * p || (change - 1.).abs() < 0.005 {
                continue;
            }
            if match fit {
                None => true,
                Some((r, _)) if (r - 1.).abs() > EPS => (change / r - 1.).abs() <= 0.06,
                Some((_, phase)) => (phase - phase.round()).abs() <= 0.125,
            } {
                cut = cut.min(t);
                break;
            }
        }
        cut
    }
}

pub(super) enum Target {
    Mix,
    Lock,
    Grid,
}

impl Sheet {
    pub(super) fn drag(&mut self, from: f64, to: f64, target: Target, found: &Analysis, end: f64) -> Result<String, String> {
        let beats = self.beats(end);
        let i = beat_index(&beats, from)?;
        let b = beats[i];
        let lock = matches!(target, Target::Lock);
        let w = match target {
            Target::Mix => nearest_attack(&found.attacks, to).unwrap_or(to),
            Target::Grid if (b.time_ms - from).abs() > EPS || !(0.0..=end).contains(&from) => return Err("Select the beat again before moving it.".into()),
            Target::Grid if (b.time_ms - to).abs() <= EPS => return Ok("Beat stayed in place.".into()),
            Target::Grid | Target::Lock => to,
        };
        if !valid_time(w) || !valid_time(to) {
            return Err("Choose a valid beat position.".into());
        }
        let old = self.mark_at(b.time_ms);
        let locked = old.is_some_and(|j| self.marks[j].locked);
        if let Some(j) = old {
            if self.marks[j].locked && (self.marks[j].time_ms - w).abs() > EPS {
                return Err("Unlock this mark before moving it.".into());
            }
            self.marks.remove(j);
        }
        let pos = self.marks.partition_point(|m| m.time_ms < b.time_ms);
        let before = pos.checked_sub(1).map(|j| self.marks[j].time_ms);
        let after = self.marks.get(pos).map(|m| m.time_ms);
        if before.is_some_and(|t| t >= w) || after.is_some_and(|t| t <= w) {
            return Err("A mark cannot cross another mark.".into());
        }
        self.put_mark(w, lock || locked);
        let Some(u) = before else {
            // Translate the first section without moving an existing later anchor.
            let delta = w - b.time_ms;
            let first = self.lines.partition_point(|l| l.time_ms <= b.time_ms + EPS).saturating_sub(1);
            let stop = self.lines.get(first + 1).map_or(f64::INFINITY, |l| l.time_ms).min(after.unwrap_or(f64::INFINITY));
            if w >= stop {
                return Err("Move this beat before the next tempo change.".into());
            }
            let anchor = self.lines[first].time_ms;
            if let Some(t) = after.filter(|&t| t <= stop && (t - anchor).abs() > EPS) {
                self.split(Beat { time_ms: t, ..beats[beat_index(&beats, t)?] })
            }
            if after.is_some_and(|t| t <= anchor + EPS) {
                // The backward grid now starts at the later mark. Give the
                // dragged pickup its own phase without translating that mark.
                self.split(Beat { time_ms: w, ..b });
            } else {
                self.lines[first].time_ms += delta;
            }
            return Ok(format!("Beat anchored at {w:.2} ms. Drag another beat to set the tempo."));
        };
        let a = beat_index(&beats, u)?;
        if a >= i {
            return Err("Choose a different beat after the previous mark.".into());
        }
        let n = (i - a) as f64;
        let p = (w - u) / n;
        if !(100.0..=2000.0).contains(&p) {
            return Err("These marks need a tempo outside 30–600 BPM.".into());
        }
        let pulse = Pulse::new(&found.pulse);
        let fit = pulse.as_ref().and_then(|q| q.fit(u, w, n));
        let release = pulse.as_ref().map_or_else(
            || self.lines.iter().find(|l| l.time_ms > b.time_ms + EPS && (l.beat_ms / b.beat_ms - 1.).abs() >= 0.005).map_or(f64::INFINITY, |l| l.time_ms),
            |q| q.release(w, p, b.meter, fit),
        );
        let stop = after.unwrap_or(f64::INFINITY).min(release.max(w + 0.5 * p));
        let mut tail = None;
        if stop <= end {
            if after == Some(stop) || pulse.is_none() {
                let mut resume = beats[beat_index(&beats, stop)?];
                resume.time_ms = stop;
                tail = Some(resume);
            } else if let Some(q) = &pulse {
                let k = (q.at(stop) - EPS).ceil();
                let j = q.ticks.partition_point(|&x| x <= k).saturating_sub(1);
                let l = q.lines[j];
                tail = Some(Beat {
                    time_ms: q.when(k),
                    beat_ms: q.period(j),
                    meter: l.meter,
                    bar: 0,
                    index: ((k - q.ticks[j]) as i32).rem_euclid(i32::from(l.meter)) as u8,
                });
                if let Some(t) = after
                    && tail.is_some_and(|b| b.time_ms >= t)
                {
                    tail = Some(Beat { time_ms: t, ..beats[beat_index(&beats, t)?] });
                }
            }
        }
        let join = tail.map_or(end + EPS, |b| b.time_ms);
        self.lines.retain(|l| l.time_ms < u - EPS || l.time_ms >= join - EPS);
        if let Some(resume) = tail {
            if let Some(q) = &pulse
                && after.is_none_or(|t| t > join + EPS)
            {
                let limit = after.unwrap_or(end + EPS);
                if let Some(t) = after {
                    self.split(Beat { time_ms: t, ..beats[beat_index(&beats, t)?] })
                }
                self.lines.retain(|l| l.time_ms < join - EPS || l.time_ms >= limit - EPS);
                let idx = self.lines.partition_point(|l| l.time_ms < join);
                self.lines.splice(idx..idx, q.lines.iter().copied().filter(|l| l.time_ms > join + EPS && l.time_ms < limit - EPS));
            }
            self.split(resume)
        }
        let base = beats[a];
        let mut points = Vec::with_capacity(i - a + 2);
        for k in 0..(i - a) {
            points.push(u + k as f64 * p)
        }
        points.push(w);
        let mut last = w;
        for k in 1..=50000 {
            let t = if let (Some(q), Some((r, phase))) = (&pulse, fit) { q.when(phase + f64::from(k) * r) } else { w + f64::from(k) * p };
            if t >= join - EPS || t > end {
                break;
            }
            if t - last < 100. - EPS || t - last > 2000. + EPS {
                return Err("The continuing pulse leaves 30–600 BPM. Split the passage first.".into());
            }
            if tail.is_some() && join - t < (t - last) * 0.5 {
                break;
            }
            points.push(t);
            last = t;
        }
        self.write_points(&points, base, p);
        Ok(format!("{:.3} BPM between marks. Correction reaches {:.2} ms.", 60000. / p, join.min(end)))
    }

    // Preserve meter through an interior change by hiding that line and
    // emitting a visible line at the next bar. Coalesce equal intervals.
    pub(super) fn write_points(&mut self, points: &[f64], base: Beat, fallback: f64) {
        let mut period = fallback;
        let mut reset = false;
        let mut lines = Vec::new();
        for (i, &t) in points.iter().enumerate() {
            let next = points.get(i + 1).map_or(period, |&v| v - t);
            let down = (usize::from(base.index) + i).is_multiple_of(usize::from(base.meter));
            if i == 0 || (period - next).abs() > EPS || (reset && down) {
                lines.push(Line { time_ms: t, beat_ms: next, meter: base.meter, omit_first_bar: !down });
                reset = !down;
            }
            period = next;
        }
        let at = self.lines.partition_point(|l| l.time_ms < points[0]);
        self.lines.splice(at..at, lines);
    }
}
