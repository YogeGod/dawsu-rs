use super::*;

impl Sheet {
    /// Evaluate each segment from its anchor to avoid accumulating rounding error.
    pub fn beats(&self, duration_ms: f64) -> Vec<Beat> {
        if self.lines.is_empty() || !valid_lines(&self.lines) || !valid_time(duration_ms) || duration_ms < 0. {
            return vec![];
        }
        let mut out = Vec::new();
        let pickup = pickup_positions(&self.lines);
        let mut bar = 1;
        let mut index = 0;
        let mut visible = false;
        for (i, &l) in self.lines.iter().enumerate() {
            let meter = i32::from(l.meter);
            if let Some(&position) = pickup.get(i) {
                (bar, index) = position;
            } else if !l.omit_first_bar {
                if !visible {
                    bar = 1;
                    visible = true
                } else if index != 0 {
                    bar += 1
                }
                index = 0;
            } else if index >= meter {
                bar += 1;
                index = 0
            }
            let mut k = if i == 0 { ((-l.time_ms / l.beat_ms).floor() as i32).min(0).div_euclid(meter) * meter - meter } else { 0 };
            let next = self.lines.get(i + 1);
            loop {
                let time_ms = l.time_ms + f64::from(k) * l.beat_ms;
                if next.is_some_and(|n| time_ms >= n.time_ms - EPS || (k != 0 && n.time_ms - time_ms <= l.beat_ms * 0.5 + EPS)) {
                    break;
                }
                let pos = index + k;
                let beat = Beat { time_ms, beat_ms: l.beat_ms, meter: l.meter, bar: bar + pos.div_euclid(meter), index: pos.rem_euclid(meter) as u8 };
                if time_ms >= -64000. - EPS {
                    out.push(beat)
                }
                if time_ms > duration_ms + EPS && beat.index == 0 {
                    return trim(out);
                }
                k += 1;
            }
            bar += (index + k).div_euclid(meter);
            index = (index + k).rem_euclid(meter);
        }
        trim(out)
    }

    pub fn checks(&self, found: &Analysis, duration_ms: f64) -> Vec<Check> {
        let beats = self.beats(duration_ms);
        let mut checks = vec![];
        let mut previous = None;
        let mut bar_number = 0;
        let pulse = carry::Pulse::new(&found.pulse);
        let mut last_bar = None;
        for (i, b) in beats.iter().enumerate().filter(|(_, b)| b.time_ms >= 0. && b.time_ms <= duration_ms) {
            let t = b.time_ms;
            let mut issue = None;
            if b.index == 0 {
                if bar_number % 4 == 0 {
                    issue = Some(("Check the count", 1.))
                }
                if let Some((j, u)) = last_bar
                    && pulse.as_ref().is_some_and(|q| q.bends(u, t, (i - j) as f64))
                {
                    issue = Some(("Pulse changes here", 3.));
                }
                last_bar = Some((i, t));
                bar_number += 1;
            }
            if let Some(p) = previous {
                let change: f64 = b.beat_ms / p - 1.;
                if change.abs() >= 0.005 {
                    issue = Some(("Tempo changes", 3. + change.abs()))
                }
            }
            previous = Some(b.beat_ms);
            let j = found.margins.partition_point(|m| m.end_ms <= t);
            if let Some(m) = found.margins.get(j).filter(|m| m.start_ms <= t && (b.index == 0 || m.start_ms > t - b.beat_ms))
                && m.count.min(m.phase) <= 1.
            {
                issue = Some((if m.count <= m.phase { "Try another count" } else { "Check which beat starts the bar" }, 4.));
            }
            if b.index == 0 && !found.attacks.is_empty() {
                match attack(&found.attacks, t, 35.) {
                    Some(a) if (a - t).abs() > self.tolerance_ms => {
                        if issue.is_none_or(|(_, s)| s < 2.) {
                            issue = Some(("Drum beside the beat", 2.))
                        }
                    }
                    None if issue.is_none() => issue = Some(("No nearby attack", 1.5)),
                    _ => {}
                }
            }
            if let Some((reason, severity)) = issue
                && self.mark_at(t).is_none()
            {
                checks.push(Check { time_ms: t, reason: reason.into(), severity })
            }
        }
        checks
    }
}
fn trim(mut beats: Vec<Beat>) -> Vec<Beat> {
    let start = beats.iter().rposition(|b| b.time_ms < 0. && b.index == 0).unwrap_or(0);
    beats.drain(..start);
    beats
}

// Count the same beats as the forward projection, including the anchor
// even when the next line is less than half a beat away.
fn pickup_positions(lines: &[Line]) -> Vec<(i32, i32)> {
    let Some(first) = lines.iter().position(|l| !l.omit_first_bar) else { return vec![] };
    let mut positions = vec![(1, 0); first];
    let (mut bar, mut index) = (1, 0);
    for i in (0..first).rev() {
        let l = lines[i];
        let meter = i32::from(l.meter);
        let count = (((lines[i + 1].time_ms - l.time_ms - EPS) / l.beat_ms - 0.5).ceil() as i32).max(1);
        let pos = index - count;
        bar += pos.div_euclid(meter);
        index = pos.rem_euclid(meter);
        positions[i] = (bar, index);
    }
    positions
}
