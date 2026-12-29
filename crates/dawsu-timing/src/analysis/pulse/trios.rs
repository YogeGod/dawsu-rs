//! Test repeating groups of three against pairs, fours and swing.
use super::*;

pub(super) struct Vote {
    pub strength: Vec<f64>,
    pub phase: Vec<f64>,
    pub mult: f64,
    pair: Vec<f64>,
}
fn drives(ctx: &Context<'_>) -> [Vec<f64>; 4] {
    let mut z = [0, 2, 3, 4, 7, 8].map(|j| {
        let row = &ctx.grid[j];
        let avg = mean(row);
        let d = deviation(row).max(0.08);
        series(row.len(), |i| ((row[i] - avg) / d).clamp(-2.5, 4.))
    });
    let n = z[0].len();
    let pulse = series(n, |i| (z[0][i] + z[1][i] * 0.5 + z[2][i] * 0.7 + z[3][i] * 0.3) / 2.5);
    let chord = series(n, |i| 0.5 * (z[4][i] + z[5][i]));
    [pulse, std::mem::take(&mut z[2]), chord, std::mem::take(&mut z[0])]
}
fn fold(stress: &[f64], m: usize) -> (Vec<f64>, Vec<f64>) {
    let n = stress.len();
    let mut total = vec![0.; n];
    let mut peak = vec![f64::NEG_INFINITY; n];
    let mut phase = vec![0.; n];
    for j in 0..m {
        let a = series(n, |i| if i % m == j { stress[i] } else { 0. });
        for (i, v) in uniform(&a, 48, true).into_iter().enumerate() {
            let v = v * m as f64;
            total[i] += v;
            if v > peak[i] {
                peak[i] = v;
                phase[i] = j as f64
            }
        }
    }
    (series(n, |i| peak[i] - total[i] / m as f64), phase)
}
fn evidence(x: &[f64], m: usize, u: &[Vec<f64>; 4], peaks: &[f64]) -> Vote {
    let n = (x.len() - 1) * m;
    let t = series(n, |i| interpolate(i as f64 / m as f64, x));
    let raw = series(n, |i| 0.40 * read(&u[0], t[i]) + 0.28 * read(&u[1], t[i]) + 0.27 * read(&u[2], t[i]) + 0.05 * read(&u[3], t[i]));
    let avg = uniform(&raw, 48, false);
    let stress = series(n, |i| raw[i] - avg[i]);
    let (s3, phase) = fold(&stress, 3);
    let (s2, _) = fold(&stress, 2);
    let (s4, _) = fold(&stress, 4);
    let distinct = uniform(&series(n, |i| f64::from(sample(peaks, t[i]) > 0.18)), 48, false);
    let mut signal = series(n, |i| {
        let margin = s3[i] - s2[i].max(s4[i]);
        unit((s3[i] - 0.22) / 0.30) * unit((margin - 0.10) / 0.27) * unit((distinct[i] - 0.48) / 0.25)
    });
    if n > 48 {
        let (a, b) = (signal[24], signal[n - 25]);
        signal[..24].fill(a);
        signal[n - 24..].fill(b)
    }
    let take = |v: Vec<f64>| v.into_iter().step_by(m).collect();
    Vote { strength: take(uniform(&signal, 9, true)), phase: take(phase), pair: take(s2), mult: m as f64 }
}
pub(super) fn regroup(ctx: &Context<'_>, x: &[f64]) -> Option<Vote> {
    let u = drives(ctx);
    let d = diff(x);
    let period = median(&d);
    for m in [2, 1] {
        if 3. * period / m as f64 > 930. {
            continue;
        }
        let vote = evidence(x, m, &u, &ctx.peaks);
        if mean(&vote.strength) < 0.15 {
            let mut padded = vec![0.; 21];
            padded.extend(&vote.strength);
            padded.resize(vote.strength.len() + 42, 0.);
            if uniform(&padded, 42, false)[21..21 + d.len()].iter().all(|v| *v < 0.65) {
                continue;
            }
        }
        let active: Vec<_> = (0..d.len()).filter(|&i| vote.strength[i] > 0.50).collect();
        if active.len() < 8 {
            continue;
        }
        let selected = |f: &dyn Fn(usize) -> f64| series(active.len(), |j| f(active[j]));
        if mean(&selected(&|i| read(&ctx.hue, x[i]) - read(&ctx.hue, x[i] + 0.5 * d[i]))) > 0.45 {
            continue;
        }
        let energy = |r: f64| mean(&selected(&|i| sample(&ctx.peaks, x[i] + r * d[i])));
        let on = energy(0.);
        if on <= 0.025 {
            continue;
        }
        let half = energy(0.5) / on;
        if m == 1 && (half > 0.20 || median(&selected(&|i| d[i])) > 280.) {
            continue;
        }
        if m == 2 && (half < 0.72 || mean(&selected(&|i| vote.pair[i])) > 0.27) {
            continue;
        }
        return Some(vote);
    }
    None
}

pub(super) fn protect(ctx: &Context<'_>, x: &[f64]) -> Option<bool> {
    if swing(ctx, x)? {
        return Some(true);
    }
    let energy = |r: f64| mean(&series(x.len() - 1, |i| sample(&ctx.peaks, x[i] + r * (x[i + 1] - x[i]))));
    let fourth = 0.5 * (energy(0.25) + energy(0.75));
    let third = energy(1. / 3.).min(energy(2. / 3.));
    Some(third - fourth > 0.18 * (energy(0.) - fourth).max(0.01))
}

const BINS: usize = 144;
fn average(rows: &mut [f64]) {
    let n = rows.len() / BINS;
    for j in 0..BINS {
        let col = series(n, |i| rows[i * BINS + j]);
        for (i, v) in uniform(&col, 32, false).into_iter().enumerate() {
            rows[i * BINS + j] = v
        }
    }
}
fn swing(ctx: &Context<'_>, x: &[f64]) -> Option<bool> {
    let n = x.len() - 1;
    let mut bins = vec![0.; n * BINS + 1];
    for (&t, &w) in ctx.q.t.iter().zip(&ctx.q.w) {
        if t < x[0] || t >= x[n] {
            continue;
        }
        let f = position(x, t) * BINS as f64;
        let k = (f as usize).min(n * BINS - 1);
        let amp = (w - 0.08).clamp(0., 1.4).powf(1.25);
        bins[k] += amp * (1. - f + k as f64);
        bins[k + 1] += amp * (f - k as f64);
    }
    bins.pop();
    let mut y = gaussian(&bins, 0.021 * BINS as f64);
    for v in &mut y {
        *v *= TAU.sqrt() * 0.021 * BINS as f64
    }
    // The circular autocorrelation is symmetric. Compute the 73 distinct
    // lags directly on these short rows, avoiding a padded linear transform.
    let mut ac = vec![0.; y.len()];
    for (i, row) in y.as_chunks::<BINS>().0.iter().enumerate() {
        if i % 64 == 0 && (ctx.cancel)() {
            return None;
        }
        for j in 0..=BINS / 2 {
            let corr = row.iter().zip(row[j..].iter().chain(&row[..j])).map(|(a, b)| a * b).sum();
            ac[i * BINS + j] = corr;
            if j != 0 {
                ac[i * BINS + BINS - j] = corr
            }
        }
    }
    average(&mut ac);
    average(&mut y);
    let ok = series(n, |i| {
        let row = &y[i * BINS..][..BINS];
        let center = median(row);
        let p = series(BINS, |j| (row[j] - center).max(0.));
        let ac = &ac[i * BINS..][..BINS];
        let norm = ac[0].max(0.05);
        let ac = series(BINS, |j| ac[j] / norm);
        let base = median(&ac);
        let mut best = f64::NEG_INFINITY;
        let mut selected = 81;
        let mut corr = 0.;
        for j in 81..=115 {
            let c = (ac[j] - base).max(0.);
            let score = (p[j] - 0.35 * p[BINS - j]) * (0.6 + (c * 2.7).min(1.));
            if score > best {
                best = score;
                selected = j;
                corr = c
            }
        }
        let peak = |v: &[f64]| v.iter().copied().fold(0., f64::max);
        let down = peak(&p[..6]);
        let opposed = BINS - selected;
        let denom = 0.018_f64.max(peak(&p[65..=79])).max(peak(&p[opposed - 4..=opposed + 4]));
        let amp = p[selected];
        f64::from(amp > 0.055_f64.max(down * 0.12) && down > 0.09 && amp / denom > 1.5 && corr > 0.05)
    });
    Some(uniform(&ok, 9, true).iter().filter(|v| **v > 0.62).count() * 4 >= n)
}
