//! S1's decimated spectrogram, tone table, and half-precision observations.
//! The twentieth (peak-time) column is unused by the count and phase searches.
use super::Audio;
use crate::analysis::numeric::{half, median};
use crate::analysis::plan::Plan;

pub(super) type Tick = [f64; 19];

pub(super) struct Spectrum {
    plan: Plan,
    win: Vec<f32>,
    re: Vec<f64>,
    im: Vec<f64>,
    power: Vec<f32>,
}

impl Spectrum {
    pub(super) fn new(n: usize, periodic: bool) -> Self {
        let length = if periodic { n } else { n - 1 };
        let win = (0..n).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / length as f64).cos()) as f32).collect();
        Self { plan: Plan::new(n), win, re: vec![0.; n], im: vec![0.; n], power: vec![0.; n / 2 + 1] }
    }

    pub(super) fn at(&mut self, x: &[f32], center: isize) -> &[f32] {
        let start = center - self.win.len() as isize / 2;
        for (i, (v, w)) in self.re.iter_mut().zip(&self.win).enumerate() {
            *v = (x.get((start + i as isize) as usize).copied().unwrap_or(0.) * w) as f64;
        }
        self.im.fill(0.);
        self.plan.run(&mut self.re, &mut self.im);
        for (i, p) in self.power.iter_mut().enumerate() {
            let a = (self.re[i] * self.re[i] + self.im[i] * self.im[i]).sqrt() as f32;
            *p = a * a;
        }
        &self.power
    }
}

fn area(u: f64) -> f64 {
    if u <= -1. {
        0.
    } else if u >= 1. {
        1.
    } else if u < 0. {
        (1. + u).powi(2) / 2.
    } else {
        1. - (1. - u).powi(2) / 2.
    }
}

// Keep only the overlapping bins of each triangular band.
fn table<const N: usize>(x: &[f32], sr: f64, hop: usize, n: usize, edge: impl Fn(usize) -> f64, cancel: &dyn Fn() -> bool) -> Option<Vec<[f32; N]>> {
    let mut fft = Spectrum::new(n, false);
    let scale = fft.win.iter().map(|&v| v as f64).sum::<f64>() as f32;
    let step = sr / n as f64;
    let weights: [Vec<(usize, f32)>; N] = std::array::from_fn(|j| {
        let (a, b) = (edge(j), edge(j + 1));
        ((a / step).floor() as usize..=((b / step).ceil() as usize).min(n / 2))
            .map(|k| {
                let f = k as f64 * sr / n as f64;
                (k, (area((b - f) / step) - area((a - f) / step)) as f32)
            })
            .collect()
    });
    let back: [f32; 256] = std::array::from_fn(|i| 10f64.powf((i as f64 / 2. - 117.) / 20.) as f32);
    let mut rows = Vec::with_capacity(x.len().div_ceil(hop));
    for center in (0..x.len()).step_by(hop) {
        if rows.len() % 64 == 0 && cancel() {
            return None;
        }
        let power = fft.at(x, center as isize);
        rows.push(std::array::from_fn(|j| {
            let power = weights[j].iter().map(|&(i, w)| power[i] * w).sum::<f32>();
            let amp = power.sqrt() * 2. / scale;
            let index = ((20. * amp.max(1e-9).log10() + 117.) * 2.).round_ties_even().clamp(0., 255.) as usize;
            back[index]
        }));
    }
    Some(rows)
}

fn edge(i: usize) -> f64 {
    30. * 350f64.powf(i as f64 / 48.)
}

fn attacks(spec: &[[f32; 48]], bands: &[f64; 48]) -> Vec<[f32; 6]> {
    let mut scale = [0f32; 48];
    for row in spec {
        for (s, v) in scale.iter_mut().zip(row) {
            *s += v
        }
    }
    for v in &mut scale {
        *v = *v / spec.len() as f32 + 1e-8
    }
    let mut history = [[0f32; 48]; 3];
    let mut out = vec![[0.; 6]; spec.len()];
    for (i, row) in spec.iter().enumerate() {
        let rise: [f32; 48] = std::array::from_fn(|j| {
            let level = (5. * (row[j] / scale[j])).ln_1p();
            let prev = std::mem::replace(&mut history[i % 3][j], level);
            (level - prev).max(0.)
        });
        if i < 3 {
            continue;
        }
        let avg = |lo: f64, hi: f64| {
            let a = bands.partition_point(|&b| b < lo);
            let b = bands.partition_point(|&b| b < hi);
            rise[a..b].iter().sum::<f32>() / (b - a) as f32
        };
        let body = avg(145., 290.);
        let mid = avg(700., 4800.);
        out[i] = [avg(0., 10500.), (body * mid).sqrt(), avg(6000., 10500.), avg(0., 125.), body, mid];
    }
    out
}

struct Integral<const N: usize> {
    sum: Vec<[f64; N]>,
    hop: f64,
}

impl<const N: usize> Integral<N> {
    fn new(rows: impl Iterator<Item = [f32; N]>, hop: f64) -> Self {
        let mut sum = Vec::with_capacity(rows.size_hint().0 + 1);
        let mut total = [0.; N];
        sum.push(total);
        for row in rows {
            for (s, x) in total.iter_mut().zip(row) {
                *s += x as f64
            }
            sum.push(total)
        }
        Self { sum, hop }
    }

    fn average(&self, lo: f64, hi: f64) -> [f64; N] {
        let pos = |t: f64| (t / self.hop + 0.5).clamp(0., (self.sum.len() - 1) as f64);
        let (a, b) = (pos(lo), pos(hi));
        let at = |u: f64, j: usize| {
            let i = (u as usize).min(self.sum.len() - 2);
            let f = u - i as f64;
            self.sum[i][j] * (1. - f) + self.sum[i + 1][j] * f
        };
        std::array::from_fn(|j| (at(b, j) - at(a, j)) / (b - a).max(1e-9))
    }
}

fn turn(a: &[f64], b: &[f64]) -> f64 {
    let dot = |x: &[f64], y: &[f64]| x.iter().zip(y).map(|(x, y)| x * y).sum::<f64>();
    let q = (dot(a, a) * dot(b, b)).sqrt();
    if q > 1e-12 { 1. - dot(a, b) / q } else { 0. }
}

pub(super) fn ticks(audio: Audio<'_>, clock: &[f64], cancel: &dyn Fn() -> bool) -> Option<Vec<Tick>> {
    let dec = (audio.rate as usize / 21000).max(1);
    let sr = audio.rate as f64 / dec as f64;
    let hop = (sr * 0.01).round_ties_even() as usize;
    let n = 1usize << (sr * 0.046).log2().round_ties_even() as usize;
    let x: Vec<_> = audio.samples.chunks_exact(dec * audio.channels).map(|chunk| chunk.iter().sum::<f32>() / chunk.len() as f32).collect();
    let spec = table::<48>(&x, sr, hop, n, edge, cancel)?;
    let tone = table::<144>(&x, sr, hop * 8, n * 4, |j| 55. * 2f64.powf((j as f64 - 0.5) / 24.), cancel)?;
    drop(x);
    let hop = 1000. * hop as f64 / sr;
    let bands = std::array::from_fn(|j| (edge(j) * edge(j + 1)).sqrt());
    let ch = attacks(&spec, &bands);
    let bass = bands.partition_point(|&b| b < 150.);
    let treble = bands.partition_point(|&b| b < 6000.);
    let energy = Integral::new(
        spec.into_iter().zip(&ch).map(|(row, r)| {
            let p = row.map(|v| v * v);
            [p.iter().sum(), p[..bass].iter().sum(), p[treble..].iter().sum(), r[0]]
        }),
        hop,
    );
    let whole = energy.sum.last()?.map(|p| 10. * (p / ch.len() as f64 + 1e-12).log10());
    let tone = Integral::new(tone.into_iter(), 8. * hop);
    let db = |v: f64| 10. * (v.max(0.) + 1e-9).log10();
    let mut steps: Vec<_> = clock.windows(2).map(|p| p[1] - p[0]).collect();
    steps.push(*steps.last()?);
    let typical = median(&steps);
    let mut out = Vec::with_capacity(clock.len());
    for (i, (&c, mut d)) in clock.iter().zip(steps).enumerate() {
        if i % 128 == 0 && cancel() {
            return None;
        }
        if d > 2.5 * typical || d <= 0. {
            d = typical
        }
        let mut tick = [0f64; 19];
        let center = (c / hop).round_ties_even() as isize;
        for j in center - 2..=center + 4 {
            if let Some(frame) = ch.get(j as usize) {
                for (v, &x) in tick.iter_mut().zip(frame) {
                    *v = v.max(x as f64)
                }
            }
        }
        for (j, k) in [2, 4, 8, 16].into_iter().enumerate() {
            let w = k as f64 * d;
            let a = tone.average(c - w, c);
            let b = tone.average(c, c + w);
            tick[6 + j] = turn(&a, &b);
            if k == 4 || k == 8 {
                tick[13 + j] = turn(&a[..48], &b[..48])
            }
            if k <= 4 {
                let e = energy.average(c - w, c);
                let f = energy.average(c, c + w);
                tick[10 + j] = db(f[0]) - db(e[0]);
                if k == 4 {
                    tick[16] = db(f[1]) - db(e[1])
                }
            }
        }
        let e = energy.average(c, c + d);
        tick[12] = db(e[1]) - whole[1];
        tick[13] = db(e[2]) - whole[2];
        tick[17] = db(e[0]) - whole[0];
        tick[18] = e[3];
        out.push(tick.map(|v| half(v as f32 as f64)));
    }
    Some(out)
}
