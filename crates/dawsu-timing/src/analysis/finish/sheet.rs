//! S1's unconstrained sheet writer. The beat axis is integral and there are no locks.
use super::*;

const EPS: f64 = 1e-7;
const TOL: f64 = 4.;

fn grammar(n: usize, bars: &[Bar]) -> (Vec<usize>, Vec<u8>) {
    let fallback;
    let bars = if bars.is_empty() {
        fallback = (0..n).step_by(4).map(|i| (i, 4)).collect::<Vec<_>>();
        &fallback
    } else {
        bars
    };
    let mut meter = vec![bars[0].1; n];
    let mut stop = vec![n - 1; n];
    let mut next_bar = n - 1;
    let mut next_change = n - 1;
    let mut j = bars.len();
    for i in (0..n).rev() {
        meter[i] = bars[j.saturating_sub(1)].1;
        if j > 0 && bars[j - 1].0 == i {
            stop[i] = next_change;
            next_bar = i;
            j -= 1;
            if j == 0 || bars[j - 1].1 != meter[i] || i - bars[j - 1].0 != meter[i] as usize {
                next_change = i
            }
        } else {
            stop[i] = next_bar
        }
    }
    (stop, meter)
}

#[derive(Clone, Copy)]
struct State {
    lines: usize,
    cost: f64,
    prev: (usize, usize),
}

pub(super) fn layout(x: &[f64], w: &[f64], bars: &[Bar], cancel: Cancel) -> Vec<Line> {
    let n = x.len();
    if n < 2 || n != w.len() || x.windows(2).any(|p| p[0] >= p[1]) || x.iter().any(|t| !t.is_finite()) || w.iter().any(|v| !v.is_finite() || *v < 0.) {
        return vec![];
    }
    let (stop, meter) = grammar(n, bars);
    let cand: Vec<[f64; 9]> = x
        .iter()
        .map(|t| {
            let low = (t - TOL - EPS).ceil();
            let high = (t + TOL + EPS).floor();
            std::array::from_fn(|i| high.min(low + i as f64))
        })
        .collect();
    let mut states = vec![[State { lines: n + 1, cost: f64::INFINITY, prev: (0, 0) }; 9]; n];
    states[0] = cand[0].map(|t| State { lines: 0, cost: (t - x[0]).powi(2) * w[0], prev: (0, 0) });
    let mut best = n + 1;
    for i in 0..n - 1 {
        if i % 16 == 0 && cancel() {
            return vec![];
        }
        for (a, &left) in cand[i].iter().enumerate() {
            if a > 0 && left == cand[i][a - 1] {
                continue;
            }
            let state = states[i][a];
            let lines = state.lines + 1;
            if lines > n || lines > best {
                continue;
            }
            let (mut lo, mut hi) = (100_f64, 2000_f64);
            let (mut mass, mut y, mut yy) = (0., 0., 0.);
            let reference = x[i + 1] - x[i];
            // Intersect allowable slopes while extending this line, minimizing
            // line count first, then weighted squared displacement.
            for j in i + 1..=stop[i] {
                let len = (j - i) as f64;
                let err = x[j] - left - reference * len;
                mass += w[j] * len * len;
                y += w[j] * len * err;
                yy += w[j] * err * err;
                lo = lo.max((x[j] - TOL - left - EPS) / len);
                hi = hi.min((x[j] + TOL - left + EPS) / len);
                if lo > hi {
                    break;
                }
                if lines == best && j != n - 1 {
                    continue;
                }
                if cand[j][8] + EPS < left + lo * len || cand[j][0] - EPS > left + hi * len {
                    continue;
                }
                for (b, &right) in cand[j].iter().enumerate() {
                    let next = &mut states[j][b];
                    if (b > 0 && right == cand[j][b - 1]) || lines > next.lines {
                        continue;
                    }
                    let d = (right - left) / len;
                    if d < lo || d > hi {
                        continue;
                    }
                    let v = d - reference;
                    let cost = state.cost + (yy + v * (v * mass - 2. * y)).max(0.);
                    if lines < next.lines || cost < next.cost - EPS {
                        *next = State { lines, cost, prev: (i, a) };
                        if j == n - 1 {
                            best = best.min(lines)
                        }
                    }
                }
            }
        }
    }
    if best >= n {
        return vec![];
    }
    let mut j = n - 1;
    let mut b = (0..9).filter(|&b| states[j][b].lines == best).min_by(|&a, &b| states[j][a].cost.total_cmp(&states[j][b].cost)).unwrap_or(0);
    let mut out = Vec::with_capacity(best);
    while j > 0 {
        let (i, a) = states[j][b].prev;
        let left = cand[i][a];
        let d = (cand[j][b] - left) / (j - i) as f64;
        if j > stop[i] || (i..=j).any(|k| (left + d * (k - i) as f64 - x[k]).abs() > TOL + 2e-6) {
            return vec![];
        }
        out.push(Line::new(left, d, meter[i]));
        (j, b) = (i, a);
    }
    out.reverse();
    out
}
