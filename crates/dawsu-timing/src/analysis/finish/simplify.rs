use super::*;

pub(super) fn straight(image: &[f64], x: &[f64], anchor: Option<&Anchor>) -> (Vec<f64>, Vec<f64>, Vec<f64>, bool) {
    let query = |t: f64| image[(t.round_ties_even() as usize).min(image.len() - 1)];
    let n = x.len();
    let mut p: Vec<_> = x.iter().copied().map(query).collect();
    for (u, g) in [(0.25, 0.42), (0.5, 0.64), (0.75, 0.42), (1. / 3., 0.18), (2. / 3., 0.18)] {
        let e = series(n - 1, |i| g * query(x[i] + u * period(x, i)));
        for i in 0..n - 1 {
            p[i] += (1. - u) * e[i]
        }
        for i in 0..n - 1 {
            p[i + 1] += u * e[i]
        }
    }
    let scale = mean(&p) + 1e-6;
    let w = series(n, |i| (p[i] / scale).clamp(0.18, 2.));
    let Some(a) = anchor.filter(|a| a[4] >= 0.025) else { return (x.to_vec(), w, x.to_vec(), false) };
    let idx = series(n, |i| ((x[i] - a[0]) / a[1]).round_ties_even());
    let guide = series(n, |i| a[0] + idx[i] * a[1]);
    let e = series(n, |i| x[i] - guide[i]);
    let invalid = |i: usize| e[i].abs() > 0.16 * a[1] || (i > 0 && idx[i] - idx[i - 1] != 1.);
    let v = uniform(&series(n, |i| e[i].powi(2).min(625.)), 9, true);
    let contested = uniform(&series(n, |i| if e[i].abs() / 10. > 0.75 { w[i] } else { 0. }), 9, true);
    let shift = uniform(&series(n, |i| e[i].clamp(-25., 25.)), 7, true);
    let quiet = mean(&series(n, |i| e[i].powi(2).min(900.))).sqrt() < 4.7 * 1.36
        && !(0..n).any(invalid)
        && peak(&contested) < 0.72 * 1.36
        && shift.iter().all(|z| z.abs() < 8. * 1.36);
    let force = maximum(&series(n, |i| f64::from(invalid(i) || e[i].abs() > 20.)), 5);
    let y = series(n, |i| {
        let bend = (v[i].sqrt() / 7.).max(shift[i].abs() / 5.).max(contested[i] / 0.46) / 1.36;
        guide[i] + ((bend - 0.55) * 1.5).clamp(0., 1.).max(force[i]) * e[i]
    });
    (y, w, guide, quiet)
}

fn endpoints(x: &[f64], guide: &[f64]) -> Vec<[f64; 3]> {
    let step = median(&diff(x));
    let center = |i: usize| x[0] + step * i as f64;
    // Pad to the larger kernel radius to get nearest-edge Gaussian filtering.
    let y = series(x.len() + 20, |j| {
        let i = j.saturating_sub(10).min(x.len() - 1);
        x[i] - center(i)
    });
    let h = gaussian(&y, 1.);
    let h2 = gaussian(&y, 2.4);
    (0..x.len())
        .map(|i| {
            let a = if (guide[i] - x[i]).abs() < 20. { guide[i] } else { h2[i + 10] + center(i) };
            [x[i], h[i + 10] + center(i), a].map(f64::round_ties_even)
        })
        .collect()
}

// Accumulate the six moments of the detrended samples backwards. The
// unconstrained least-squares loss bounds every longer segment from below.
fn reduce_clock(x: &[f64], w: &[f64], cand: &[[f64; 3]], price: f64, cancel: Cancel) -> Option<(Vec<f64>, Vec<usize>)> {
    let n = x.len();
    let mut costs = vec![[f64::INFINITY; 3]; n];
    let mut back = vec![[(0, 0); 3]; n];
    costs[0] = cand[0].map(|v| w[0] * (x[0] - v).powi(2));
    for j in 1..n {
        if j % 16 == 1 && cancel() {
            return None;
        }
        let (mut mass, mut k, mut y, mut kk, mut ky, mut yy) = (0., 0., 0., 0., 0., 0.);
        let off = x[j];
        let trend = (off - x[0]) / j as f64;
        let mut bound = 1e200;
        for i in (0..j).rev() {
            let t = i + 1;
            let u = t as f64 - j as f64;
            let v = x[t] - off - u * trend;
            let wt = w[t];
            mass += wt;
            k += wt * u;
            y += wt * v;
            kk += wt * u * u;
            ky += wt * u * v;
            yy += wt * v * v;
            let det = kk * mass - k * k;
            if det > 1e-10 && yy - (mass * ky * ky - 2. * k * y * ky + kk * y * y) / det + price > bound + 1e-4 {
                break;
            }
            for h in 0..3 {
                let f = costs[i][h] + price;
                if f > bound {
                    continue;
                }
                for l in 0..3 {
                    if f > costs[j][l] {
                        continue;
                    }
                    let a = cand[j][l] - off;
                    let b = (cand[j][l] - cand[i][h]) / (j - i) as f64 - trend;
                    let value = f + (yy + mass * a * a + kk * b * b + 2. * k * a * b - 2. * y * a - 2. * ky * b).max(0.);
                    if value < costs[j][l] {
                        costs[j][l] = value;
                        back[j][l] = (i, h)
                    }
                }
            }
            if i + 2 >= j || i % 16 == 0 {
                bound = peak(&costs[j])
            }
        }
    }
    let mut j = n - 1;
    let mut l = argmax(&costs[j].map(|c| -c));
    let mut out = vec![0.; n];
    let mut run = vec![0; n];
    while j > 0 {
        let (i, h) = back[j][l];
        let slope = (cand[j][l] - cand[i][h]) / (j - i) as f64;
        for t in i..j {
            out[t] = cand[i][h] + slope * (t - i) as f64;
            run[t] = j - i
        }
        out[j] = cand[j][l];
        if j == n - 1 {
            run[j] = j - i
        }
        (j, l) = (i, h);
    }
    Some((out, run))
}

pub(super) fn reduce(x: &[f64], w: &[f64], guide: &[f64], price: f64, cancel: Cancel) -> Option<Vec<f64>> {
    reduce_clock(x, w, &endpoints(x, guide), price, cancel).map(|p| p.0)
}

pub(super) fn regularize(x: &[f64], w: &[f64], guide: &[f64], cancel: Cancel) -> Option<Vec<f64>> {
    let n = x.len();
    let cand = endpoints(x, guide);
    let weights = series(n, |i| w[i].clamp(0.24, 1.8));
    let (y, _) = reduce_clock(x, &weights, &cand, 1200., cancel)?;
    let weights = series(n, |i| w[i] / (1. + ((x[i] - y[i]) / 7.).powi(2)).sqrt());
    let (y, run) = reduce_clock(x, &weights, &cand, 1200., cancel)?;
    let slow = uniform(&series(n, |i| (x[i] - y[i]).clamp(-18., 18.)), 9, false);
    let big = uniform(&series(n, |i| (x[i] - y[i]).powi(2).min(1600.)), 13, false);
    Some(series(n, |i| {
        let dur = ((run[i] as f64 - 17. * 0.55) / (17. * 0.45)).clamp(0., 1.);
        let shape = (slow[i].abs() / 6.).max(big[i].max(0.).sqrt() / (6. * 1.85));
        let f = (1. - (shape - 0.78) * 1.5).clamp(0., 1.) * dur * 0.92;
        y[i] * f + (1. - f) * x[i]
    }))
}
