//! Coarse chain search. Each period has one score in a rolling window and
//! one byte per frame for the winning predecessor. All settings are S1's.
use super::*;
use rhythm::STEP;

pub(super) struct Search {
    pub(super) lo: usize,
    pub(super) hi: usize,
    pub(super) scale: f64,
    pub(super) mix: f64,
    pub(super) strength: f64,
    change: f64,
    jump: f64,
    bias: f64,
    penalty: f64,
    gain: f64,
}
const FIRST: Search = Search { lo: 51, hi: 200, scale: 15000. / 190., mix: 0.20, strength: 0.46, change: 10., jump: 3., bias: 0.1, penalty: 0.35, gain: 1. };
const FREE: Search = Search { lo: 46, mix: 0., strength: 0.44, jump: 1.6, penalty: 0.22, gain: 1.16, ..FIRST };
const RIVAL: Search = Search { lo: 46, hi: 242, scale: 15000. / 172., mix: 0.12, strength: 0.39, change: 9., jump: 2.7, bias: 0.17, penalty: 0.20, gain: 1. };
const TRIO: Search = Search { mix: 0.08, strength: 0.34, jump: 2.3, ..RIVAL };

fn spread(x: &[f64], gain: f64) -> Vec<f64> {
    let smooth = gaussian(&maximum(x, 5), 6.);
    let peak = maximum(x, 9);
    // scipy.ndimage retains the input float32 dtype up to downsampling.
    let y = series(x.len().div_ceil(4), |i| (0.48_f32 * peak[i * 4] as f32 + 0.52_f32 * smooth[i * 4] as f32 * 1.48_f32) as f64);
    let local = uniform(&y, 1500, false);
    let med = percentile(&local, 70.);
    series(y.len(), |i| (y[i] - local[i] * gain) * ((med + 0.01) / (local[i] + 0.01)).clamp(0.5, 2.).powf(0.68))
}
fn lattice(a: &[f64], h: &[f64], bonus: &[Vec<f64>], cfg: &Search, cancel: &dyn Fn() -> bool) -> Option<Vec<f64>> {
    let Search { lo, hi, scale, penalty, change, jump, bias, .. } = *cfg;
    let m = hi - lo + 1;
    let roll = hi + 1;
    let mut scores = vec![0.; roll * m];
    let mut prev = vec![0_u8; a.len().checked_mul(m)?];
    let cost = series(m, |k| penalty * ((lo + k) as f64 / scale).log2().powi(2));
    let jumps = series(m, |k| change * ((lo + k) as f64 / (lo + k - 1) as f64).ln());
    let lengths = series(m, |k| ((lo + k) as f64 / scale).powf(bias));
    let (mut best, mut end, mut period) = (f64::NEG_INFINITY, 0, 0);
    for (i, pointers) in prev.chunks_exact_mut(m).enumerate() {
        if i % 1024 == 0 && cancel() {
            return None;
        }
        let offset = i % roll * m;
        let mut top = f64::NEG_INFINITY;
        let mut arg = 0;
        for k in 0..m {
            let p = lo + k;
            let v = if i < p {
                a[i] - 0.07 * (p - i) as f64 / scale
            } else {
                let j = i - p;
                let evidence =
                    a[i] + 0.5 * h[j + p / 2] + 0.255 * (h[j + p / 4] + h[j + p * 3 / 4]) + 0.14 * (h[j + p / 3] + h[j + p * 2 / 3]) + bonus[i / STEP][k];
                scores[j % roll * m + k] + lengths[k] * (evidence - cost[k])
            };
            scores[offset + k] = v;
            pointers[k] = k as u8;
            if v > top {
                top = v;
                arg = k
            }
        }
        if i + hi >= a.len() && top > best {
            (best, end, period) = (top, i, arg)
        }
        let row = &mut scores[offset..offset + m];
        // Exact max convolution with a capped absolute log-tempo cost.
        for k in 1..m {
            let v = row[k - 1] - jumps[k];
            if v > row[k] {
                row[k] = v;
                pointers[k] = pointers[k - 1]
            }
        }
        for k in (0..m - 1).rev() {
            let v = row[k + 1] - jumps[k + 1];
            if v > row[k] {
                row[k] = v;
                pointers[k] = pointers[k + 1]
            }
        }
        for k in 0..m {
            if top - jump > row[k] {
                row[k] = top - jump;
                pointers[k] = arg as u8
            }
        }
    }
    let mut out = vec![];
    loop {
        out.push((end * 4) as f64);
        let Some(j) = end.checked_sub(lo + period) else { break };
        end = j;
        period = prev[end * m + period] as usize;
    }
    out.reverse();
    Some(out)
}
fn field(q: &Features, row: &Anchor) -> Vec<f64> {
    let [o, d, _, score, sup, ..] = *row;
    let mut mass = vec![0.];
    let mut matched = vec![0.];
    for (i, (&t, &w)) in q.t.iter().zip(&q.w).enumerate() {
        let w = w.powf(1.5);
        let support = |f: f64| {
            let z = (t - o) / d * f;
            let e = (z - z.round_ties_even()) * d / f;
            (1. - (e / 9.).powi(2)).max(0.).powi(2) - 9.6 * f / d
        };
        let v = support(1.) + 0.52 * support(2.) + 0.55 * support(4.) + 0.24 * support(3.);
        mass.push(mass[i] + w);
        matched.push(matched[i] + w * v);
    }
    let n = q.n.div_ceil(4);
    let local = series(n.div_ceil(20), |i| {
        let t = (i * 80) as f64;
        let l = q.t.partition_point(|x| *x < t - 4000.);
        let r = q.t.partition_point(|x| *x < t + 4000.);
        let total = mass[r] - mass[l];
        let ratio = (matched[r] - matched[l]) / total.max(1e-8);
        unit((ratio - 0.025) / 0.24) * unit(total / 20.)
    });
    let strength = unit((sup - 0.015) / 0.11) * unit((score - 0.24) / 0.42);
    let avg = mean(&local);
    let value: Vec<_> = local.iter().map(|v| strength * (0.7 * v + (1. - 0.7) * avg)).collect();
    series(n, |i| interpolate((i as f64 / 20.).min((value.len() - 1) as f64), &value))
}
fn bell(z: f64) -> f64 {
    (-0.5 * z.powi(2)).exp()
}
fn phase(t: f64, row: &Anchor) -> f64 {
    bell(wrap(t - row[0], row[1]) / 13.) - 32. / row[1]
}
fn rate(p: f64, d: f64) -> f64 {
    bell((p / d - 1.) / 0.045) - 0.5
}

pub(super) enum Direction<'a> {
    Guided(Option<&'a Anchor>),
    Free,
    Global(&'a Anchor),
    Local { ratio: f64, phase: f64, amp: f64 },
    Triple(&'a trios::Vote),
}
impl Context<'_> {
    pub(super) fn search(&self, x: &[f64], dir: Direction<'_>, delta: &[f64]) -> Option<Vec<f64>> {
        use Direction::*;
        let cfg = match dir {
            Guided(_) => FIRST,
            Free => FREE,
            Triple(_) => TRIO,
            _ => RIVAL,
        };
        let q = self.q;
        if (self.cancel)() {
            return None;
        }
        let h = spread(&q.s, cfg.gain);
        let mut a = spread(&q.a, cfg.gain);
        let weight = if let Guided(Some(row)) = dir { field(q, row) } else { vec![] };
        let periods = if x.len() > 1 { filtered(&diff(x), 7, true) } else { vec![] };
        let mut extra = Vec::with_capacity(a.len().div_ceil(STEP));
        for (i, v) in a.iter_mut().enumerate() {
            let t = (i * 4) as f64;
            let mut cue = 0.06 * read(&self.hue, t);
            let mut prior = None;
            match dir {
                Guided(Some(row)) => {
                    cue += phase(t, row) * weight[i] * 0.48;
                    prior = Some((weight[i], row[1], 0.));
                }
                Global(row) => {
                    cue += 0.12 * phase(t, row);
                    prior = Some((1., row[1], 0.))
                }
                Local { ratio, phase, amp } => {
                    let theta = position(x, t);
                    let d = interpolate(theta.min((periods.len() - 1) as f64), &periods);
                    let outside = ratio != 1. && !(184. ..=930.).contains(&(d * ratio));
                    if !outside {
                        cue += amp * (TAU * (theta - phase) / ratio).cos()
                    }
                    prior = Some((1., if outside { d } else { d * ratio }, 0.));
                }
                Triple(z) => {
                    let theta = position(x, t);
                    let k = (theta as usize).min(periods.len() - 1);
                    let d = periods[k];
                    let d3 = d * 3. / z.mult;
                    let b = z.strength[k] * unit((930. - d3) / 50.);
                    let angle = (z.mult * theta - z.phase[k]) * TAU / 3.;
                    cue += 0.26 * b * angle.cos() + 0.24 * (1. - b) * (TAU * theta).cos();
                    prior = Some((b, d3, d));
                }
                _ => {}
            }
            *v = *v * (1. - 0.9) + h[i] * 0.9 + (cue + delta.get(i).copied().unwrap_or(0.));
            if i % STEP == 0 {
                extra.push(prior)
            }
        }
        let z = series(a.len(), |i| 0.5 * a[i] + 0.5 * h[i]);
        let mut bonus = rhythm::rhythm(&z, &cfg, self.cancel)?;
        for (row, prior) in bonus.iter_mut().zip(extra) {
            let Some((b, d, orig)) = prior else { continue };
            for (k, v) in row.iter_mut().enumerate() {
                let p = ((cfg.lo + k) * 4) as f64;
                *v += match dir {
                    Guided(_) => b * 0.2 * (bell((p / d - 1.) / 0.02) - 0.08),
                    Triple(_) => 0.99 * b * rate(p, d) + 0.24 * (1. - b) * rate(p, orig),
                    _ => 0.7 * rate(p, d),
                }
            }
        }
        lattice(&a, &h, &bonus, &cfg, self.cancel)
    }
}
