//! Spectral modes and robust straight-line fits of the subdivision grid.
use super::*;
use dawsu_foundation::fft::fft;

// SciPy's complex next_fast_len. The exact length matters for peak ranking.
pub(super) fn fast_len(target: usize) -> usize {
    (target..)
        .find(|&n| {
            let mut rest = n;
            for p in [2, 3, 5, 7, 11] {
                while rest.is_multiple_of(p) {
                    rest /= p
                }
            }
            rest == 1
        })
        .unwrap()
}

// Split the odd factors first, leaving radix-two transforms to foundation.
// Combine in place with one small butterfly buffer per recursion level.
fn spectrum(x: &[f64], stride: usize, re: &mut [f64], im: &mut [f64], roots: &[(f64, f64)], cancel: &dyn Fn() -> bool) -> Option<()> {
    let n = re.len();
    if n >= 4096 && cancel() {
        return None;
    }
    if n.is_power_of_two() {
        for (v, &a) in re.iter_mut().zip(x.iter().step_by(stride)) {
            *v = a
        }
        fft(re, im);
        return Some(());
    }
    let radix = [3, 5, 7, 11].into_iter().find(|p| n.is_multiple_of(*p))?;
    let m = n / radix;
    for j in 0..radix {
        spectrum(&x[j * stride..], stride * radix, &mut re[j * m..][..m], &mut im[j * m..][..m], roots, cancel)?;
    }
    let mut tmp = [(0., 0.); 11];
    for i in 0..m {
        if i.is_multiple_of(8192) && n >= 65536 && cancel() {
            return None;
        }
        for (j, a) in tmp[..radix].iter_mut().enumerate() {
            *a = (re[i + j * m], im[i + j * m])
        }
        for k in (i..n).step_by(m) {
            let (mut a, mut b) = tmp[0];
            for (j, &(r, s)) in tmp[1..radix].iter().enumerate() {
                let (c, d) = roots[((j + 1) * k % n) * stride];
                a += c * r - d * s;
                b += c * s + d * r;
            }
            re[k] = a;
            im[k] = b;
        }
    }
    Some(())
}
fn modes(t: &[f64], w: &[f64], span: usize, cancel: &dyn Fn() -> bool) -> Option<Vec<(f64, f64)>> {
    if t.len() < 10 || span < 3500 {
        return Some(vec![]);
    }
    let size = fast_len(8192.max(span * 9 / 4));
    let mut x = vec![0.; size];
    for (&time, &amp) in t.iter().zip(w) {
        let u = time / 2.;
        let k = u as usize;
        x[k] += amp * (1. - u.fract());
        x[k + 1] += amp * u.fract();
    }
    let mut re = vec![0.; size];
    let mut im = vec![0.; size];
    let roots: Vec<_> = (0..size)
        .map(|k| {
            let (s, c) = (-TAU * k as f64 / size as f64).sin_cos();
            (c, s)
        })
        .collect();
    spectrum(&x, 1, &mut re, &mut im, &roots, cancel)?;
    drop(roots);
    drop(x);
    let scale = 30000. / size as f64;
    let norm = w.iter().sum::<f64>().max(1e-6);
    let a: Vec<_> = re.iter().zip(&im).take(size / 2 + 1).map(|(r, i)| r.hypot(*i) / norm).collect();
    drop(re);
    drop(im);
    let maxima = maximum(&a, 7);
    let mut peaks: Vec<_> = (0..(2480. / scale).ceil() as usize).filter(|&i| a[i] > 0. && a[i] == maxima[i]).collect();
    peaks.sort_by(|&i, &j| a[j].total_cmp(&a[i]));
    let bands = [1., 2., 3., 4., 6., 8.];
    let mut candidates = vec![];
    for i in peaks.into_iter().take(130) {
        let prev = a[if i == 0 { a.len() - 1 } else { i - 1 }];
        let df = 0.5 * (prev - a[i + 1]) / (prev - 2. * a[i] + a[i + 1]).min(-1e-14);
        for band in bands {
            let f = (i as f64 + df.clamp(-0.5, 0.5)) / band;
            let bpm = f * scale;
            if !(65. ..=310.).contains(&bpm) {
                continue;
            }
            let [a, b, c, d, e, g] = bands.map(|v| interpolate(f * v, &a));
            let score = a + 0.9 * b + 0.95 * c.max(d) + 0.36 * e.max(g) + 0.12 * c.min(d);
            candidates.push((bpm, score));
        }
    }
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut out: Vec<(f64, f64)> = vec![];
    for (b, s) in candidates {
        if !out.iter().any(|q| (q.0 / b - 1.).abs() < 0.001) {
            out.push((b, s))
        }
        if out.len() == 13 {
            break;
        }
    }
    Some(out)
}
fn linefit(t: &[f64], w: &[f64], period: f64, d: f64, mid: f64) -> Option<(f64, f64, f64, f64)> {
    let mut u = period / d;
    let (mut x, mut y) = (0., 0.);
    for (&a, &b) in t.iter().zip(w) {
        let (s, c) = (TAU * (a - mid) / u).sin_cos();
        x += b * c;
        y += b * s;
    }
    let mut origin = y.atan2(x) / TAU * u + mid;
    let mut spread = 0.;
    let mut good = 0.;
    for width in [21_f64, 14., 10., 7., 6., 6.] {
        let width = width.min(0.3 * u);
        let [mut mass, mut k, mut r, mut kr, mut kk, mut rr] = [0.; 6];
        for (&time, &weight) in t.iter().zip(w) {
            let tick = ((time - origin) / u).round_ties_even();
            let err = time - origin - u * tick;
            if err.abs() >= width {
                continue;
            }
            let v = weight * (1. - (err / width).powi(2)).powi(2);
            mass += v;
            k += v * tick;
            r += v * err;
            kr += v * tick * err;
            kk += v * tick * tick;
            rr += v * err * err;
        }
        if mass < 1e-8 || kk - k * k / mass < 1e-8 {
            return None;
        }
        let slope = (kr - k * r / mass) / (kk - k * k / mass);
        u += slope;
        origin += r / mass - slope * k / mass;
        spread = (rr / mass - (r / mass).powi(2)).max(0.).sqrt();
        good = mass;
    }
    Some((u * d, origin, good / w.iter().sum::<f64>().max(1e-8) - 6.4 / u, spread))
}
fn folded(y: &[f64], period: f64, origin: f64) -> [f64; 4] {
    let at = |t: f64| {
        let i = t.trunc();
        if i < 0. || i + 1. >= y.len() as f64 {
            return 0.;
        }
        let k = i as usize;
        y[k] + (t - i) * (y[k + 1] - y[k])
    };
    let mut time = origin + (-origin / period).ceil() * period;
    let mut s = [0.; 4];
    let mut n = 0usize;
    while time < y.len() as f64 {
        s[0] += at(time);
        s[1] += at(time + period * 0.5);
        s[2] += 0.5 * (at(time + 0.25 * period) + at(time + 0.75 * period));
        s[3] += 0.5 * (at(time + period / 3.) + at(time + period * 2. / 3.));
        time += period;
        n += 1;
    }
    s.map(|x| x / n.max(1) as f64)
}
pub(super) fn find(q: &Features, h: &[f64], cancel: &dyn Fn() -> bool) -> Option<Vec<Anchor>> {
    let (t, w): (Vec<_>, Vec<_>) = q.t.iter().zip(&q.w).filter(|&(_, w)| *w > 0.15).map(|(&t, &w)| (t, w.powf(1.6))).unzip();
    let modes = modes(&t, &w, q.n, cancel)?;
    if modes.is_empty() {
        return Some(vec![]);
    }
    let y = image(q.n, &q.t, &q.w, 5., 1.4, 0.08, cancel)?;
    let mut rows = vec![];
    for (bpm, coh) in modes {
        if cancel() {
            return None;
        }
        for d in [4, 3] {
            let Some((period, o, sup, spread)) = linefit(&t, &w, 60000. / bpm, d as f64, q.n as f64 * 0.5) else { continue };
            if !(period > 188. && period < 950. && o.is_finite() && sup >= 0.008) {
                continue;
            }
            for j in 0..d {
                let origin = o + j as f64 * period / d as f64;
                let [on, l, z, r] = folded(&y, period, origin);
                let contrast = on + 0.8 * (on - z.max(0.65 * r)) + 0.26 * (l - z);
                let score = contrast + 0.18 * coh + 0.26 * sup - 0.36 * (60000. / period / 186.).log2().powi(2);
                rows.push([origin.rem_euclid(period), period, 4., score, sup, spread, on, l, z, r]);
            }
        }
    }
    rows.sort_by(|a, b| b[3].total_cmp(&a[3]));
    let mut best: Vec<(f64, Anchor)> = vec![];
    for row in rows {
        let (o, d) = (row[0], row[1]);
        if best.iter().any(|(_, a)| (d / a[1] - 1.).abs() <= 0.0005 && wrap(o - a[0], d).abs() <= d * 0.16) {
            continue;
        }
        let n = ((q.n as f64 - o) / d).ceil() as usize;
        let contrast = mean(&series(n, |i| {
            let a = o + i as f64 * ((o + d) - o);
            (read(h, a) - read(h, a + 0.5 * d)).clamp(-2., 2.)
        }));
        best.push((row[3] + 0.65 * contrast.clamp(-0.55, 0.55), row));
        if best.len() == 8 {
            break;
        }
    }
    best.sort_by(|a, b| b.0.total_cmp(&a.0));
    Some(best.into_iter().map(|(_, a)| a).collect())
}
