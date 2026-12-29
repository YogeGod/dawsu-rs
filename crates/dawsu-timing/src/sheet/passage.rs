use super::*;

// A candidate straight stretch must pass every target inside its tolerance.
// Once the range of possible slopes is empty no later endpoint can work.
fn fit(targets: &[(f64, f64)]) -> Result<Vec<f64>, String> {
    // Shortest path between supported endpoints. Bound the interactive
    // cost on long selections by taking the furthest fit once the budget
    // is spent. A straight passage finishes in one scan at any length.
    let mut budget = 250_000_usize;
    let end = targets.len() - 1;
    let mut cost = vec![usize::MAX; targets.len()];
    let mut parent = vec![0; targets.len()];
    cost[0] = 0;
    let mut i = 0;
    while i < end {
        if cost[i] == usize::MAX {
            i += 1;
            continue;
        }
        let start = targets[i].0;
        let (mut low, mut high) = (100_f64, 2000_f64);
        let mut last = None;
        for (j, &(t, tol)) in targets.iter().enumerate().skip(i + 1) {
            budget = budget.saturating_sub(1);
            let n = (j - i) as f64;
            let slope = (t - start) / n;
            if slope >= low - EPS && slope <= high + EPS {
                if cost[i] + 1 < cost[j] {
                    cost[j] = cost[i] + 1;
                    parent[j] = i;
                }
                last = Some(j);
            }
            low = low.max(slope - tol / n);
            high = high.min(slope + tol / n);
            if low > high + EPS {
                break;
            }
        }
        if cost[end] == 1 {
            break;
        }
        i = if budget == 0 { last.unwrap_or(i + 1) } else { i + 1 };
    }
    if cost[end] == usize::MAX {
        return Err("The tempo changes between these marks. Split the passage first.".into());
    }
    let mut out = vec![0.; targets.len()];
    let mut j = end;
    while j > 0 {
        let i = parent[j];
        let slope = (targets[j].0 - targets[i].0) / (j - i) as f64;
        for (k, t) in out[i..j].iter_mut().enumerate() {
            *t = targets[i].0 + k as f64 * slope;
        }
        j = i;
    }
    out[end] = targets[end].0;
    Ok(out)
}

impl Sheet {
    pub(super) fn passage(&mut self, start: f64, stop: f64, tolerance: Option<f64>, found: &Analysis, end: f64) -> Result<String, String> {
        if !valid_time(start) || !valid_time(stop) || start >= stop {
            return Err("Select a passage from left to right.".into());
        }
        let beats = self.beats(end);
        let a = beat_index(&beats, start)?;
        let z = beat_index(&beats, stop)?;
        if a >= z {
            return Err("Select at least two beats.".into());
        }
        let section = &beats[a..=z];
        let base = beats[a];
        if section[..section.len() - 1].iter().any(|b| b.meter != base.meter) {
            return Err("Select one time signature at a time.".into());
        }
        let tol = tolerance.unwrap_or(self.tolerance_ms);
        if !(3.0..=15.0).contains(&tol) {
            return Err("Choose a tolerance from 3 to 15 ms.".into());
        }
        let mut targets = Vec::with_capacity(section.len());
        let mut support = 0;
        for (i, b) in section.iter().enumerate() {
            let target = if let Some(j) = self.mark_at(b.time_ms) {
                let m = self.marks[j];
                (m.time_ms, if m.locked { 0.5 } else { tol })
            } else if i == 0 || i == z - a {
                (b.time_ms, 0.)
            } else if tolerance.is_some() {
                if let Some(t) = attack(&found.attacks, b.time_ms, 35_f64.min(b.beat_ms * 0.2)) {
                    support += 1;
                    (t, tol)
                } else {
                    (b.time_ms, tol)
                }
            } else {
                (b.time_ms, f64::INFINITY)
            };
            targets.push(target);
        }
        if tolerance.is_some() && support == 0 && section[1..z - a].iter().all(|b| self.mark_at(b.time_ms).is_none()) {
            return Err("No nearby attacks or marks to follow in this passage.".into());
        }
        let points = fit(&targets)?;
        let last = points.len() - 1;
        let resume = Beat { time_ms: points[last], ..beats[z] };
        self.lines.retain(|l| l.time_ms < base.time_ms - EPS || l.time_ms > beats[z].time_ms + EPS);
        self.split(resume);
        self.write_points(&points[..last], base, points[1] - points[0]);
        // The last interval may have a different slope from the preceding one.
        let period = points[last] - points[last - 1];
        let i = self.lines.partition_point(|l| l.time_ms < resume.time_ms - EPS);
        if i > 0 && (self.lines[i - 1].beat_ms - period).abs() > EPS {
            self.insert(Line { time_ms: points[last - 1], beat_ms: period, meter: base.meter, omit_first_bar: beats[z - 1].index != 0 });
        }
        self.tolerance_ms = tol;
        Ok(format!("Fitted {last} beats through {:.2} ms.", resume.time_ms))
    }
}
