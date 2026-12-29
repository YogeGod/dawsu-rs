use super::{Audio, Features};
use crate::analysis::numeric::{gaussian, half, maximum, percentile, uniform};
use std::f64::consts::{PI, SQRT_2};

const BANDS: [(f64, f64); 6] = [(30., 120.), (120., 400.), (400., 1500.), (1500., 5000.), (5000., 10000.), (10000., 15500.)];

// scipy.signal.butter(2, [lo, hi], 'band', output='sos'). Prewarp both
// edges, solve s² - bandwidth * prototype_pole * s + lo * hi = 0,
// then map each pole to (1+s)/(1-s). Conjugates give real sections.
fn butter(lo: f64, hi: f64, rate: f64) -> [f64; 6] {
    let low = (PI * lo / rate).tan();
    let high = (PI * hi / rate).tan();
    let bw = high - low;
    let center = low * high;
    let gain = bw * bw / ((1. + center).powi(2) + SQRT_2 * bw + bw * bw + SQRT_2 * bw * center);
    let u = bw / (2. * SQRT_2);
    let length = center.hypot(2. * u * u);
    let imag = ((length + center) * 0.5).sqrt();
    let real = u * u / imag;
    let section = |x: f64, y: f64| {
        let den = (1. - x).powi(2) + y * y;
        [-2. * (1. - x * x - y * y) / den, ((1. + x).powi(2) + y * y) / den]
    };
    let mut a = section(-u - real, u + imag);
    let mut b = section(-u + real, u - imag);
    if a[1] > b[1] {
        std::mem::swap(&mut a, &mut b);
    }
    // Pair the pole nearest the unit circle with the nearest zero (+1 or -1).
    let sign = if b[0] <= 0. { 2. } else { -2. };
    [gain, sign, a[0], a[1], b[0], b[1]]
}

fn levels(audio: Audio<'_>, n: usize, cancel: &dyn Fn() -> bool) -> Option<[Vec<f64>; 6]> {
    let rate = f64::from(audio.rate);
    let mut levels = std::array::from_fn(|_| vec![0.; n]);
    let ends: Vec<_> = (1..=n).map(|i| ((i as f64 * rate / 1000.).round_ties_even() as usize).min(audio.frames()) * audio.channels).collect();
    for ((lo, upper), row) in BANDS.into_iter().zip(&mut levels) {
        let hi = upper.min(rate * 0.45);
        if hi <= lo * 1.01 {
            continue;
        }
        let [gain, sign, b4, b5, c4, c5] = butter(lo, hi, rate);
        for ch in 0..audio.channels {
            let (mut a0, mut a1, mut a2, mut a3) = (0., 0., 0., 0.);
            let mut start = 0;
            for (i, &end) in ends.iter().enumerate() {
                if i % 256 == 0 && cancel() {
                    return None;
                }
                let mut energy = 0.;
                for &sample in audio.samples[start..end].iter().skip(ch).step_by(audio.channels) {
                    let v = f64::from(sample);
                    let y = gain * v + a0;
                    a0 = sign * gain * v - b4 * y + a1;
                    a1 = gain * v - b5 * y;
                    let z = y + a2;
                    a2 = -sign * y - c4 * z + a3;
                    a3 = y - c5 * z;
                    energy += z * z;
                }
                row[i] += energy;
                start = end;
            }
        }
        for value in row {
            let log = half((*value / (rate / 1000.) + 1e-12).log10());
            if !log.is_finite() {
                return None;
            }
            *value = (10f64.powf(log) - 1e-12).max(0.);
        }
    }
    Some(levels)
}

fn prefix(e: &[f64]) -> Vec<f64> {
    let mut c = Vec::with_capacity(e.len() + 1);
    c.push(0.);
    for &v in e {
        c.push(c[c.len() - 1] + v);
    }
    c
}

fn scale(x: &mut [f64], p: f64, cap: f64) {
    let sample: Vec<_> = x.iter().step_by(5).copied().collect();
    let norm = percentile(&sample, p).max(1e-6);
    for v in x {
        *v = (*v / norm).min(cap);
    }
}

pub(super) fn measure(audio: Audio<'_>, q: &mut Features, cancel: &dyn Fn() -> bool) -> Option<()> {
    let n = q.n;
    let bands = levels(audio, n, cancel)?;
    if !bands.iter().flatten().any(|&v| v >= 1e-10 - 1e-12) {
        return Some(());
    }
    let mut contrast = vec![0f32; n];
    for (b, e) in bands.iter().enumerate() {
        if cancel() {
            return None;
        }
        let width = [14, 12, 8, 6, 6, 6][b];
        let lag = [8, 3, -1, -1, -1, -1][b];
        let sample: Vec<_> = e.iter().step_by(7).copied().collect();
        let reference = percentile(&sample, 95.).max(1e-10);
        let eps = reference * 0.0032;
        let c = prefix(e);
        let mut aligned = vec![0.; n];
        let mut after = vec![0.; n];
        for (i, d) in aligned.iter_mut().enumerate() {
            let Some(j) = i.checked_add_signed(lag).filter(|&j| j < n) else { continue };
            after[i] = (c[(j + width).min(n)] - c[j]) / width as f64;
            let before = (c[j] - c[j.saturating_sub(width)]) / width as f64;
            *d = ((after[i] + eps) / (before + eps)).log10().max(0.);
            contrast[i] += *d as f32;
        }
        scale(&mut aligned, 99.5, 1.6);
        for i in 0..n {
            let y = aligned[i] * (0.5 + 0.75 * (after[i] / reference).powf(0.35)).min(1.35);
            q.s[i] += [0.17, 0.14, 0.18, 0.21, 0.17, 0.13][b] * y;
            q.a[i] += [0.37, 0.19, 0.12, 0.17, 0.09, 0.06][b] * y;
        }
    }
    for (s, x) in q.s.iter_mut().zip(contrast) {
        *s = 0.72 * *s + f64::from(0.28f32 * (x / 6.));
    }
    scale(&mut q.s, 99.6, 2.1);
    scale(&mut q.a, 99.6, 2.1);
    // Interpolate events before converting the two dense curves to float32 then float16.
    for (k, peak) in maximum(&q.s, 25).into_iter().enumerate() {
        if k > 1 && k < n - 2 && peak == q.s[k] && peak > 0.048 {
            let (l, r) = (q.s[k - 1], q.s[k + 1]);
            let dt = 0.5 * (l - r) / (l - 2. * peak + r).min(-1e-9);
            q.t.push(k as f64 + dt.clamp(-0.5, 0.5));
            q.w.push(peak);
        }
    }
    for (s, a) in q.s.iter_mut().zip(&mut q.a) {
        *a = half(f64::from((0.42 * *s + 0.58 * *a) as f32));
        *s = half(f64::from(*s as f32));
    }
    if n >= 200 {
        edges(q, &bands, cancel)?;
    }
    Some(())
}

fn rise_curve(e: &[f64], lag: usize, rise: usize) -> Vec<f64> {
    let local = uniform(e, 960, true);
    let sample: Vec<_> = local.iter().step_by(50).copied().collect();
    let base = (percentile(&sample, 70.) * 0.04).max(1e-12);
    let c = prefix(e);
    let mut out = vec![0.; e.len()];
    for (i, v) in out.iter_mut().enumerate().take(e.len() - 24).skip(24) {
        let r = i + lag;
        let env = local[r] + base + 1e-12;
        let floor = 0.012 * env;
        let tail = (c[r] - c[r - 2 * rise]) / (2 * rise) as f64;
        let head = (c[r + rise] - c[r]) / rise as f64;
        let ratio = (head + floor) / (tail + floor);
        if ratio < 1.10 {
            continue;
        }
        let core = (c[r] - c[r - 2]) / 2.;
        let soon = (c[r + 2] - c[r]) / 2.;
        let slope = ((soon + floor) / (core + floor)).ln().clamp(0., 3.);
        let ampl = (head / env).clamp(0., 4.).sqrt();
        *v = ratio.ln().min(3.).powf(1.25) * (0.72 + 0.28 * slope) * ampl.max(0.02).powf(0.75);
    }
    out
}

fn edges(q: &mut Features, bands: &[Vec<f64>; 6], cancel: &dyn Fn() -> bool) -> Option<()> {
    let mut fused = vec![[0f64; 3]; q.n];
    let mut support = vec![0.; q.n];
    for (b, e) in bands.iter().enumerate() {
        if cancel() {
            return None;
        }
        let curve = rise_curve(e, [9, 4, 1, 0, 0, 0][b], [11, 9, 6, 5, 4, 4][b]);
        if b >= 2 {
            for (s, peak) in support.iter_mut().zip(maximum(&curve, 5)) {
                *s += (peak / 1.25).min(1.);
            }
        }
        for ([sum, squares, largest], v) in fused.iter_mut().zip(curve) {
            let w = if b < 2 { v * 0.4 } else { v };
            *sum += w;
            *squares += w * w;
            *largest = largest.max(w);
        }
    }
    let s: Vec<_> = fused.into_iter().map(|[sum, squares, largest]| 0.6 * sum + 0.28 * squares.sqrt() + 0.12 * largest).collect();
    let z = gaussian(&s, 0.92);
    for (i, peak) in maximum(&z, 25).into_iter().enumerate() {
        if z[i] != peak || peak <= 0.3 {
            continue;
        }
        let (mut x, mut y) = (0., 0f64);
        for (j, &v) in s.iter().enumerate().take(i + 4).skip(i.saturating_sub(3)) {
            let w = v.powi(3);
            x += w * j as f64;
            y += w;
        }
        q.edge.0.push(x / y.max(1e-14) + 0.55);
        q.edge.1.push(peak);
        q.edge.2.push(support[i]);
    }
    if q.edge.0.is_empty() {
        return Some(());
    }
    let mut profile = vec![[0f64, 1., 0., 0.]; q.edge.0.len()];
    for (band, delay) in bands[2..].iter().zip([1.2, 0.3, 0.2, 0.1]) {
        if cancel() {
            return None;
        }
        let c = prefix(band);
        for (&t, [best, miss, offset, total]) in q.edge.0.iter().zip(&mut profile) {
            let (a, loc) = pick(&c, t, delay);
            *best = best.max(a);
            *miss *= 1. - a;
            *offset += a.powi(3) * (loc - t).clamp(-3., 3.);
            *total += a.powi(3);
        }
    }
    for (&t, [best, miss, offset, total]) in q.edge.0.iter().zip(profile) {
        q.crisp.0.push(0.66 * best + 0.34 * (1. - miss));
        q.crisp.1.push(t + 0.66 * (offset / total.max(0.05)) + 0.15);
    }
    Some(())
}

fn pick(p: &[f64], t: f64, delay: f64) -> (f64, f64) {
    let n = p.len() - 1;
    let m = (t + delay).round_ties_even() as usize;
    if m < 28 || m >= n - 28 {
        return (0., 0.);
    }
    let (lo, hi) = (m.saturating_sub(680), (m + 680).min(n));
    let avg = (p[hi] - p[lo]) / (hi - lo) as f64;
    if avg < 1e-10 {
        return (0., 0.);
    }
    let mut best = (0., 0.);
    for j in m - 3..m + 5 {
        let h = (p[j + 4] - p[j]) * 0.25;
        let base = (p[j] - p[j - 13]) / 13.;
        let short = (p[j + 2] - p[j]) * 0.5;
        let old = (p[j] - p[j - 3]) / 3.;
        let log_ratio = |a: f64, b: f64| ((a + 0.045 * avg) / (b + 0.045 * avg)).ln().max(0.);
        let prominence = (h / avg).powf(1.25);
        let impact = prominence / (0.57 + prominence);
        let attack = 1. - (-(0.60 * log_ratio(h, base) + 0.20 * log_ratio(short, old)).powi(3)).exp();
        let z = impact * attack / (1. + 0.025 * (j as f64 - m as f64).powi(2));
        if z > best.0 {
            best = (z, j as f64 - delay);
        }
    }
    best
}
