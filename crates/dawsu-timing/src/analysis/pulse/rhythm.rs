//! Hann-weighted autocovariance and the local tempo prior, every 320 ms.
use super::*;
use dawsu_foundation::fft::fft;

pub(super) const STEP: usize = 80;
fn covariance(x: &[f64], tail: usize, wrap: bool) -> Vec<f64> {
    let n = (x.len() * 2).next_power_of_two();
    let mut re = vec![0.; n];
    let mut im = vec![0.; n];
    re[..x.len()].copy_from_slice(x);
    fft(&mut re, &mut im);
    for (v, b) in re.iter_mut().zip(&mut im) {
        *v = *v * *v + *b * *b;
        *b = 0.;
    }
    fft(&mut re, &mut im);
    series(tail, |i| (re[i] + if wrap && i > 0 { re[x.len() - i] } else { 0. }) / n as f64)
}
fn score(z: &[f64], lo: usize, hi: usize) -> Vec<f64> {
    let mut scores = vec![0.; hi - lo + 1];
    for (mult, w) in [(1_f64, 1.), (2., 0.85), (4., 0.5), (3., 0.18), (0.5, -0.22)] {
        let radius = (mult.round_ties_even() as usize).max(1);
        let peaks = maximum(z, 2 * radius + 1);
        for (k, v) in scores.iter_mut().enumerate() {
            *v += w * peaks[((lo + k) as f64 * mult).round_ties_even() as usize]
        }
    }
    scores
}
pub(super) fn rhythm(z: &[f64], search: &Search, cancel: &dyn Fn() -> bool) -> Option<Vec<Vec<f64>>> {
    let Search { lo, hi, scale, mix, strength, .. } = *search;
    let tail = hi * 4 + 10;
    let count = z.len().div_ceil(STEP);
    if z.len() < tail + 32 {
        return Some(vec![vec![0.; hi - lo + 1]; count]);
    }
    let mut global = vec![0.; hi - lo + 1];
    if mix > 0. {
        // S1's 1000-second context truncates the transform after its padded length.
        let limit = anchors::fast_len(z.len().min(250000) * 2);
        let avg = mean(z);
        let mut x = series(z.len().min(limit), |i| z[i] - avg);
        if x.len() + tail > limit {
            x.resize(limit, 0.);
        }
        let mut v = covariance(&x, tail, x.len() == limit);
        let norm = v[0].max(1e-8);
        for y in &mut v {
            *y /= norm
        }
        global = score(&v, lo, hi);
    }
    let width = z.len().min(2500);
    let win = series(width, |i| 0.5 - 0.5 * (TAU * i as f64 / (width - 1) as f64).cos());
    let norm = covariance(&win, tail, false);
    let corr = series(tail, |i| (norm[0] / norm[i].max(1e-6)).min(2.));
    let mut out = Vec::with_capacity(count);
    let bias = series(hi - lo + 1, |i| ((lo + i) as f64 / scale).powf(0.9));
    for start in (0..z.len()).step_by(STEP) {
        if start.is_multiple_of(STEP * 16) && cancel() {
            return None;
        }
        let mut x = series(width, |i| (start + i).checked_sub(width / 2).and_then(|k| z.get(k)).copied().unwrap_or(0.));
        let avg = mean(&x);
        for (a, b) in x.iter_mut().zip(&win) {
            *a = (*a - avg) * b
        }
        let mut v = covariance(&x, tail, false);
        let energy = v[0].max(1e-9);
        for (a, c) in v.iter_mut().zip(&corr) {
            *a = *a / energy * c
        }
        let mut row = score(&v, lo, hi);
        for (a, b) in row.iter_mut().zip(&global) {
            *a = (1. - mix) * *a + mix * b
        }
        let med = median(&row);
        let top = row.iter().copied().fold(f64::NEG_INFINITY, f64::max) - med;
        for (a, b) in row.iter_mut().zip(&bias) {
            *a = (*a - med - 0.45 * top) * strength * b
        }
        out.push(row);
    }
    Some(out)
}
