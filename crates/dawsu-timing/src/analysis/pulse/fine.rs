//! Millisecond fit. The previous two offsets determine the cost of the next one.
const WIDTH: i64 = 23;
const M: usize = 47;

pub(crate) fn image(n: usize, t: &[f64], w: &[f64], sigma: f64, power: f64, subtract: f64, cancel: &dyn Fn() -> bool) -> Option<Vec<f64>> {
    let mut y = vec![0_f64; n];
    for (i, (&time, &weight)) in t.iter().zip(w).enumerate() {
        if i % 512 == 0 && cancel() {
            return None;
        }
        let g = (weight - subtract).clamp(0., 1.3).powf(power);
        let start = ((time - 28.) as usize).min(n);
        let stop = ((time + 29.) as usize).min(n);
        for (i, v) in y[start..stop].iter_mut().enumerate() {
            let a = (((start + i) as f64 - time) / sigma).powi(2);
            *v = v.max(g * (0.75 * (-0.5 * a).exp() + 0.25 / (1. + a * 0.1)));
        }
    }
    Some(y)
}
pub(crate) fn fit(n: usize, t: &[f64], w: &[f64], coarse: &[f64], cancel: &dyn Fn() -> bool) -> Option<Vec<f64>> {
    optimize(coarse, &image(n, t, w, 5., 1.45, 0.22, cancel)?, false, cancel)
}

pub(super) fn optimize(coarse: &[f64], y: &[f64], free: bool, cancel: &dyn Fn() -> bool) -> Option<Vec<f64>> {
    let (rate, jump, center, w2, w4, w3, w8) = if free { (0.016, 0.35, 0.0004, 0.95, 0.9, 0.4, 0.2) } else { (0.018, 0.45, 0.00034, 1., 0.8, 0.5, 0.24) };
    let u: Vec<_> = coarse.iter().map(|t| t.round_ties_even() as i64).collect();
    let n = u.len();
    if n < 2 {
        return Some(u.into_iter().map(|t| t as f64).collect());
    }
    let mut old = [[0.; M]; M];
    let mut next = old;
    let mut trace = vec![[[0u8; M]; M]; n];
    let value = |i: usize, k: usize| {
        let offset = k as i64 - WIDTH;
        y.get((u[i] + offset) as usize).copied().unwrap_or(0.) - center * (offset * offset) as f64
    };
    for i in 0..n - 1 {
        if i % 64 == 0 && cancel() {
            return None;
        }
        for (k, &scores) in old.iter().enumerate() {
            let mut val = scores;
            let mut ind: [u8; M] = std::array::from_fn(|h| h as u8);
            let mut arg = 0;
            for h in 1..M {
                if scores[h] > scores[arg] {
                    arg = h
                }
                if val[h - 1] - rate > val[h] {
                    val[h] = val[h - 1] - rate;
                    ind[h] = ind[h - 1];
                }
            }
            for h in (0..M - 1).rev() {
                if val[h + 1] - rate > val[h] {
                    val[h] = val[h + 1] - rate;
                    ind[h] = ind[h + 1];
                }
            }
            let first = if i > 0 { 2 * u[i] - u[i - 1] - u[i + 1] + 2 * k as i64 } else { 0 };
            let l = u[i] + k as i64 - WIDTH;
            let g = value(i, k);
            for (j, row) in next.iter_mut().enumerate() {
                let r = u[i + 1] + j as i64 - WIDTH;
                let mut z = 0.;
                if i > 0 {
                    let h = first - j as i64;
                    let ix = h.clamp(0, M as i64 - 1) as usize;
                    z = val[ix] - (h - ix as i64).abs() as f64 * rate;
                    let mut prev = ind[ix];
                    if z < scores[arg] - jump {
                        z = scores[arg] - jump;
                        prev = arg as u8
                    }
                    trace[i + 1][j][k] = prev;
                }
                if l >= 0 && r >= l && r < y.len() as i64 {
                    let (l, r) = (l as usize, r as usize);
                    z += w2 * y[(l + r) / 2] + w4 * (y[(3 * l + r) / 4] + y[(l + 3 * r) / 4]);
                    z += w3 * (y[(2 * l + r) / 3] + y[(l + 2 * r) / 3]);
                    z += w8 * (y[(7 * l + r) / 8] + y[(5 * l + 3 * r) / 8] + y[(3 * l + 5 * r) / 8] + y[(l + 7 * r) / 8]);
                }
                row[k] = z + g - 0.0002 * (j as f64 - k as f64).powi(2);
            }
        }
        std::mem::swap(&mut old, &mut next);
    }
    let (mut best, mut j, mut k) = (f64::NEG_INFINITY, 0, 0);
    for (a, row) in old.iter().enumerate() {
        let g = value(n - 1, a);
        for (b, &z) in row.iter().enumerate() {
            if z + g > best {
                (best, j, k) = (z + g, a, b)
            }
        }
    }
    let mut out = vec![0.; n];
    for i in (1..n).rev() {
        out[i] = (u[i] + j as i64 - WIDTH) as f64;
        if i > 1 {
            (j, k) = (k, trace[i][j][k] as usize)
        }
    }
    out[0] = (u[0] + k as i64 - WIDTH) as f64;
    Some(out)
}
