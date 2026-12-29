//! S1 barplan. Each feasible slope must keep every intervening beat within 4.5 ms.
use super::{Line, best};
const EPS: f64 = 1e-7;
const TOL: f64 = 4.5;

fn one(t: &[f64], bars: &[(usize, u8)]) -> Line {
    let mut weight = [0.; 14];
    let mut phase = [0.; 14];
    let lengths = bars.iter().enumerate().map(|(i, &(j, m))| (j, m as usize, (bars.get(i + 1).map_or(t.len(), |b| b.0) - j) as f64));
    for (_, m, w) in lengths.clone() {
        weight[m] += w;
    }
    let meter = best(&weight);
    for (j, m, w) in lengths {
        if m == meter {
            phase[j % m] += w
        }
    }
    let beat = (t[t.len() - 1] - t[0]) / (t.len() - 1) as f64;
    let mut start = 0.;
    let mut err = f64::INFINITY;
    for j in (best(&phase)..t.len()).step_by(meter).take(8) {
        let mut a = t[j].round_ties_even();
        if a - j as f64 * beat < -1e-6 {
            a = t[j].ceil()
        }
        if a - (j + 1) as f64 * beat >= -1e-6 {
            a = t[j].floor()
        }
        if (a - t[j]).abs() < err {
            err = (a - t[j]).abs();
            start = a
        }
    }
    Line::new(start, beat, meter as u8)
}

#[derive(Clone, Copy, Default)]
struct Rule {
    stop: usize,
    meter: u8,
    visible: bool,
    forced: bool,
}

fn grammar(n: usize, bars: &[(usize, u8)]) -> Vec<Rule> {
    let mut rules = vec![Rule::default(); n];
    for (k, &(i, meter)) in bars.iter().enumerate() {
        rules[i].visible = true;
        rules[i].forced = k == 0 || bars[k - 1].1 != meter || i - bars[k - 1].0 != meter as usize;
    }
    let mut meter = bars[0].1;
    let mut bar = 0;
    for r in &mut rules {
        if r.visible {
            meter = bars[bar].1;
            bar += 1
        }
        r.meter = meter;
    }
    let (mut change, mut down) = (n - 1, n - 1);
    for (i, r) in rules.iter_mut().enumerate().rev() {
        r.stop = if r.visible { change } else { down };
        if r.visible {
            down = i
        }
        if r.forced {
            change = i
        }
    }
    rules
}

// Sum of squared errors as a quadratic in the slope relative to the first interval.
#[derive(Default)]
struct Fit {
    w: f64,
    y: f64,
    yy: f64,
}
impl Fit {
    fn add(&mut self, d: f64, e: f64) {
        self.w += d * d;
        self.y += d * e;
        self.yy += e * e
    }
    fn cost(&self, r: f64) -> f64 {
        (self.yy + r * (self.w * r - 2. * self.y)).max(0.) * (1. / (16. * TOL * TOL))
    }
}

#[derive(Clone, Copy)]
struct Node {
    cost: f64,
    prev: usize,
    slot: usize,
    initial: bool,
}

pub(super) fn represent(t: &[f64], bars: &[(usize, u8)], constant: bool, cancel: &dyn Fn() -> bool) -> Option<Vec<Line>> {
    let default;
    let bars = if bars.is_empty() {
        default = (0..t.len()).step_by(4).map(|i| (i, 4)).collect::<Vec<_>>();
        &default[..]
    } else {
        bars
    };
    if constant {
        return Some(vec![one(t, bars)]);
    }
    let last = t.len();
    let mut x = t.to_vec();
    x.push(t[last - 1] + t[last - 1] - t[last - 2]);
    let rules = grammar(x.len(), bars);
    let first = bars[0].0;
    let candidates: Vec<[f64; 7]> = x.iter().map(|v| std::array::from_fn(|i| v.round_ties_even() + (i as f64 - 3.))).collect();
    let mut nodes = vec![[Node { cost: f64::INFINITY, prev: 0, slot: 0, initial: false }; 7]; x.len()];
    for node in &mut nodes[0] {
        node.cost = 0.
    }
    for i in 0..last {
        if cancel() {
            return None;
        }
        let initial = i == first && i > 0;
        let price = if rules[i].visible { 1. } else { 1.5 };
        let reference = x[i + 1] - x[i];
        for (slot, &left) in candidates[i].iter().enumerate() {
            let base = nodes[i][slot].cost;
            if (!base.is_finite() && !initial) || (i == 0 && left < 0.) {
                continue;
            }
            let mut lo = if i == 0 { 100f64.max(left + 2e-6) } else { 100. };
            let mut hi = 2000f64;
            let mut fit = Fit::default();
            let mut prefix = Fit::default();
            let (mut low, mut high) = (100f64, 2000f64);
            // The first visible downbeat can extend back over all pickups for free.
            if initial {
                high = high.min((left + EPS) / i as f64);
                low = low.max((left + 2e-6) / (i + 1) as f64);
                for (k, &time) in x[..i].iter().enumerate() {
                    let d = k as f64 - i as f64;
                    low = low.max((time + TOL + EPS - left) / d);
                    high = high.min((time - TOL - EPS - left) / d);
                    prefix.add(d, time - left - d * reference);
                }
            }
            for j in i + 1..=rules[i].stop {
                let d = (j - i) as f64;
                lo = lo.max((x[j] - left - TOL - EPS) / d);
                hi = hi.min((x[j] - left + TOL + EPS) / d);
                if lo > hi {
                    break;
                }
                fit.add(d, x[j] - left - d * reference);
                if candidates[j][6] < left + lo * d - EPS || candidates[j][0] > left + hi * d + EPS {
                    continue;
                }
                for (&right, node) in candidates[j].iter().zip(&mut nodes[j]) {
                    let slope = (right - left) / d;
                    if slope < lo || slope > hi {
                        continue;
                    }
                    let r = slope - reference;
                    let extra = if initial && (low..=high).contains(&slope) { prefix.cost(r) } else { f64::INFINITY };
                    let cost = base.min(extra) + price + fit.cost(r);
                    if cost + EPS < node.cost {
                        *node = Node { cost, prev: i, slot, initial: extra < base }
                    }
                }
            }
        }
    }
    let mut j = last;
    let mut h = best(&nodes[j].map(|n| -n.cost));
    if !nodes[j][h].cost.is_finite() {
        return None;
    }
    let mut lines = Vec::new();
    while j > 0 {
        let node = nodes[j][h];
        let i = node.prev;
        let time_ms = candidates[i][node.slot];
        lines.push(Line { time_ms, beat_ms: (candidates[j][h] - time_ms) / (j - i) as f64, meter: rules[i].meter, omit_first_bar: !rules[i].visible });
        if node.initial {
            break;
        }
        j = i;
        h = node.slot;
    }
    lines.reverse();
    Some(lines)
}
