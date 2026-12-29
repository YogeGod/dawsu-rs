use super::*;

const WIDTH: usize = 27;
const M: usize = 2 * WIDTH + 1;
const RATE: f64 = 0.008;

struct Target {
    time: f64,
    fraction: f64,
    strength: f64,
}

fn targets(x: &[f64], t: &[f64], w: &[f64]) -> Vec<Vec<Target>> {
    let n = x.len();
    let mut out: Vec<Vec<Target>> = (0..n - 1).map(|_| vec![]).collect();
    for (&time, &weight) in t.iter().zip(w) {
        if weight <= 0.23 || time < x[0] - 32. || time > x[n - 1] + 32. {
            continue;
        }
        let i = x.partition_point(|&v| v <= time).saturating_sub(1).min(n - 2);
        let u = (i as f64 + (time - x[i]) / period(x, i)).clamp(0., (n - 1) as f64);
        let (mut prior, mut support, mut beat) = (0., 0., u);
        for (den, importance) in [(1., 1.), (2., 0.98), (4., 0.85), (3., 0.66), (6., 0.35), (8., 0.30)] {
            let b = (u * den).round_ties_even() / den;
            let e = interpolate(b, x) - time;
            let value = importance / (1. + (e / 32.).powi(2));
            if e.abs() < 32. && value > prior {
                beat = b;
                prior = value;
                support = importance
            }
        }
        let strength = ((weight - 0.23) / (0.81 - 0.23)).clamp(0., 1.).powf(0.67) * (prior * support).sqrt();
        if strength > 0. {
            let j = (beat as usize).min(n - 2);
            out[j].push(Target { time, fraction: beat - j as f64, strength })
        }
    }
    for group in &mut out {
        group.sort_by(|a, b| a.fraction.total_cmp(&b.fraction))
    }
    out
}

fn score(left: f64, period: f64, k: usize, b: usize, obs: &[Target]) -> f64 {
    let l = left + k as f64 - WIDTH as f64;
    let d = period + b as f64 - k as f64;
    let mut v = -0.5 * 0.00026 * ((b as f64 - WIDTH as f64).powi(2) + (k as f64 - WIDTH as f64).powi(2));
    let err = b.abs_diff(k) as f64 / (period * 0.022);
    v -= 0.047 * (err * err + (err - 1.).max(0.).powi(2) * 2.);
    for h in obs {
        let e = (h.time - l - h.fraction * d).abs();
        if e > 22. {
            continue;
        }
        v += h.strength * (0.35 / (1. + (e / 4.55).powi(8)) + 0.57 / (1. + (e / 9.45).powi(10)) + (1. - 0.35 - 0.57) / (1. + (e / 2.8).powi(2)));
    }
    // S1 stores the local score in float32 before accumulating in float64.
    f64::from(v as f32)
}

// Two sweeps give the best predecessor after a linear change-of-period
// penalty. Store one byte per predecessor, and only two live score planes.
pub(super) fn optimize(smooth: &[f64], t: &[f64], w: &[f64], cancel: Cancel) -> Option<Vec<f64>> {
    if !valid(smooth) {
        return None;
    }
    let obs = targets(smooth, t, w);
    let n = smooth.len();
    let x = series(n, |i| smooth[i].round_ties_even());
    let mut trace = vec![[0u8; M * M]; n];
    let mut old = vec![0.; M * M];
    let mut next = old.clone();
    for i in 0..n - 1 {
        if cancel() {
            return None;
        }
        let d = x[i + 1] - x[i];
        if d <= 0. {
            return None;
        }
        for k in 0..M {
            let mut value = [0.; M];
            value.copy_from_slice(&old[k * M..(k + 1) * M]);
            let arg = argmax(&value);
            let high = value[arg];
            let mut ind: [usize; M] = std::array::from_fn(|h| h);
            for h in 1..M {
                if value[h - 1] - RATE > value[h] {
                    value[h] = value[h - 1] - RATE;
                    ind[h] = ind[h - 1]
                }
            }
            for h in (0..M - 1).rev() {
                if value[h + 1] - RATE > value[h] {
                    value[h] = value[h + 1] - RATE;
                    ind[h] = ind[h + 1]
                }
            }
            let first = if i > 0 { 2. * x[i] - x[i - 1] - x[i + 1] + 2. * k as f64 } else { 0. };
            for j in 0..M {
                let mut z = 0.;
                if i > 0 {
                    let h = first - j as f64;
                    let ix = (h as usize).min(M - 1);
                    z = value[ix] - (h - ix as f64).abs() * RATE;
                    let mut pr = ind[ix];
                    if z < high - 0.28 {
                        z = high - 0.28;
                        pr = arg
                    }
                    trace[i + 1][j * M + k] = pr as u8;
                }
                next[j * M + k] = z + score(x[i], d, k, j, &obs[i]);
            }
        }
        std::mem::swap(&mut old, &mut next);
    }
    let best = argmax(&old);
    let (mut j, mut k) = (best / M, best % M);
    let mut out = x;
    for i in (1..n).rev() {
        out[i] += j as f64 - WIDTH as f64;
        if i >= 2 {
            (j, k) = (k, trace[i][j * M + k] as usize)
        }
    }
    out[0] += k as f64 - WIDTH as f64;
    Some(out)
}
