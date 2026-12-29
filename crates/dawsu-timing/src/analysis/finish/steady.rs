//! Evidence for keeping a single clock and choosing its phase.
use super::*;

pub(super) fn position(a: &Anchor, end: f64) -> (f64, f64) {
    let (o, t) = (a[0], a[1]);
    let raw = 60000. / t;
    for step in [1., 2., 4., 10., 20., 100.] {
        let d = 60000. / ((raw * step).round_ties_even() / step);
        if (d / t - 1.).abs() * end <= 12. {
            return ((o + (end * 0.5 - o) * (1. - d / t)).rem_euclid(d), d);
        }
    }
    (o, t)
}

fn fraction(x: &[f64], test: impl Fn(f64) -> bool) -> f64 {
    x.iter().filter(|&&v| test(v)).count() as f64 / x.len() as f64
}

pub(super) fn stay(x: &[f64], a: &Anchor) -> bool {
    if x.len() < 8 || a[4] < 0.08 {
        return false;
    }
    let j = series(x.len(), |i| ((x[i] - a[0]) / a[1]).round_ties_even());
    if j.windows(2).any(|p| p[1] - p[0] != 1.) {
        return false;
    }
    let shift = series(x.len(), |i| x[i] - a[0] - a[1] * j[i]);
    fraction(&shift, |s| s.abs() <= 10.) >= 0.945 && uniform(&series(x.len(), |i| shift[i].clamp(-20., 20.)), 17, false).iter().all(|v| v.abs() < 12.)
}

fn support(f: f64, p: f64, conflict: bool) -> f64 {
    let (weights, width, power) = if conflict { ([1., 0.92, 0.80, 0.68], 10., 6) } else { ([1., 0.76, 0.50, 0.43], 9., 4) };
    let mut best = 0_f64;
    for (den, v) in [1., 2., 4., 3.].into_iter().zip(weights) {
        let e = (f * den - (f * den).round_ties_even()) * p / den;
        best = best.max(v / (1. + (e / width).powi(power)))
    }
    best
}

fn compare(x: &[f64], time: f64, o: f64, d: f64, conflict: bool) -> (usize, f64, f64) {
    let i = x.partition_point(|&v| v <= time).saturating_sub(1).min(x.len() - 2);
    let dx = period(x, i);
    (i, support((time - o) / d, d, conflict), support((time - x[i]) / dx, dx, conflict))
}

// Constant-zero boundaries, including the extra sample on the left for even widths.
fn sums(x: &[f64], size: usize) -> Vec<f64> {
    let mut sum = x[..x.len().min(size / 2)].iter().sum::<f64>();
    series(x.len(), |i| {
        if i > 0 {
            sum += x.get(i + size / 2 - 1).copied().unwrap_or(0.) - i.checked_sub(size / 2 + 1).map_or(0., |j| x[j]);
        }
        sum / size as f64 * size as f64
    })
}
fn improvement(wins: &[f64], signal: &[f64], width: usize, floor: f64) -> f64 {
    let a = sums(wins, width);
    let b = sums(signal, width);
    a.iter().zip(b).map(|(x, y)| x / y.max(floor * width as f64)).fold(0., f64::max)
}

pub(super) fn settle(q: &Features, x: &[f64], a: &Anchor) -> bool {
    let n = x.len();
    if n < 20 || a[4] < 0.17 {
        return false;
    }
    let (o, t) = (a[0], a[1]);
    let delta = series(n, |i| x[i] - o - ((x[i] - o) / t).round_ties_even() * t);
    let abs = series(n, |i| delta[i].abs());
    let speed = series(n - 1, |i| period(x, i) / t);
    if median(&abs) > 2.25 || fraction(&speed, |v| (v - 1.).abs() > 0.075) >= 0.015 || fraction(&abs, |v| v > 16.) > 0.043 || percentile(&abs, 90.) >= 10. {
        return false;
    }
    let med = series(n - 1, |i| {
        let mut values: [f64; 7] = std::array::from_fn(|j| speed[(i + j).saturating_sub(3).min(n - 2)]);
        values.sort_by(f64::total_cmp);
        values[3]
    });
    if fraction(&med, |v| (v - 1.).abs() > 0.026) >= 0.03 {
        return false;
    }
    let mut sig = vec![0.; n];
    let mut wins = vec![0.; n];
    for (&time, &weight) in q.t.iter().zip(&q.w) {
        let sw = weight.clamp(0., 1.45).powf(1.5);
        let (i, rigid, bend) = compare(x, time, o, t, false);
        sig[i] += sw;
        wins[i] += (bend - rigid) * sw;
    }
    let drift = uniform(&series(n, |i| delta[i].clamp(-32., 32.)), 21, true);
    let weight = uniform(&sig, 21, false);
    (0..n).all(|i| drift[i].abs() * (weight[i] / 0.65).clamp(0., 1.) < 22.) && [12, 30, 72].into_iter().all(|width| improvement(&wins, &sig, width, 0.65) < 0.7)
}

pub(super) fn allow(q: &Features, x: &[f64], a: &Anchor) -> bool {
    if a[4] < 0.1 {
        return false;
    }
    let (o, t) = position(a, q.n as f64);
    let n = x.len();
    if fraction(&diff(x), |v| (v / t - 1.).abs() < 0.037) < 0.93
        || fraction(x, |v| {
            let u = (v - o) / t;
            (u - u.round_ties_even()).abs() * t <= 11.
        }) < 0.88
    {
        return false;
    }
    let [mut evidence, mut win, mut raw, mut fight, mut key] = std::array::from_fn(|_| vec![0.; n]);
    let (times, height, upper) = &q.edge;
    let mut total = 0.;
    for (((&time, &z), &g), &h) in times.iter().zip(height).zip(upper).zip(&q.crisp.0) {
        let w = 0.72 * ((h - 0.48) / 0.44).clamp(0., 1.) + 0.28 * (z / 8.).clamp(0., 1.) * (g / 2.).clamp(0., 1.);
        let w = w.clamp(0., 1.4).powf(1.4);
        let (i, old, new) = compare(x, time, o, t, true);
        total += w;
        evidence[i] += w;
        win[i] += w * (new - old).max(0.);
        raw[i] += w * (new - old);
        if new > 0.55 && old < 0.18 {
            fight[i] += w
        }
        key[i] += w * old;
    }
    total / n as f64 >= 0.16
        && key.iter().sum::<f64>() / total.max(1.) >= 0.49
        && win.iter().sum::<f64>() / total.max(1.) < 0.14
        && improvement(&win, &evidence, 8, 0.6) < 0.8
        && improvement(&fight, &evidence, 8, 0.6) < 0.75
        && improvement(&raw, &evidence, 48, 0.6) < 0.31
        && sums(&fight, 20).iter().zip(sums(&key, 20)).all(|(f, k)| f - k * 0.22 < 3.5)
}

fn tempo_vote(q: &Features, o: f64, d: f64) -> Option<usize> {
    let n = ((q.n as f64 - o) / d).ceil() as usize;
    if !(10..=q.n).contains(&n) {
        return None;
    }
    let pool = pool_grid(q);
    let hue = hue(q);
    let step = (o + d) - o;
    let mut sums = [[0.; 4]; 2];
    let mut opening = None;
    let mut attacks = Vec::with_capacity(n);
    for i in 0..n {
        let time = o + i as f64 * step;
        let row = [&hue, &pool[0], &pool[1], &pool[3]].map(|z| read(z, time));
        if opening.is_none() && row[1] > 0.6 && row[2] > 0.38 {
            opening = Some(if i > 48 || (i > 0 && mean(&attacks[i.saturating_sub(5)..]) > 0.35) {
                0.
            } else if i % 2 == 0 {
                0.16
            } else {
                -0.16
            });
        }
        attacks.push(row[1]);
        if i < n / 2 * 2 {
            for (dst, v) in sums[i % 2].iter_mut().zip(row) {
                *dst += v
            }
        }
    }
    let v = series(4, |j| sums[0][j] / (n / 2) as f64 - sums[1][j] / (n / 2) as f64);
    let direct = 0.5 * v[1] + 0.5 * v[2];
    if direct.abs() < 0.1 {
        return None;
    }
    Some(usize::from(0.31 * v[0] + 0.43 * direct + 0.26 * v[3] + opening.unwrap_or(0.) < 0.))
}

pub(super) fn candidate(q: &Features, a: &Anchor, x: &[f64], bars: &[Bar]) -> Line {
    let (mut o, mut d) = position(a, q.n as f64);
    let bpm = 60000. / a[1];
    if a[6] > 0.01
        && ((bpm >= 235. && a[7] / a[6] < 0.30) || (bpm >= 215. && a[7] / a[6] < 0.135))
        && let Some(i) = tempo_vote(q, o, d)
    {
        o += d * i as f64;
        d *= 2.
    }
    let mut counts = [0.; 14];
    for &(_, m) in bars {
        counts[m as usize] += 1.
    }
    let meter = if bars.is_empty() { 4 } else { argmax(&counts) };
    let mut residues = vec![0.; meter];
    for &(i, m) in bars {
        if m as usize == meter {
            let r = ((x[i] - o) / d).round_ties_even().rem_euclid(meter as f64);
            residues[r as usize] += 1.;
        }
    }
    Line::new((o + argmax(&residues) as f64 * d).round_ties_even(), d, meter as u8)
}
