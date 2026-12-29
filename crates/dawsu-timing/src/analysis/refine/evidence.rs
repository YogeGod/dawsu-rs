//! S1's accent, renewal and recurrence votes, and similarity by beat separation.
use super::features::{Pitch, Sound, TONES, normalize};
use crate::analysis::numeric::{mean, uniform};

pub(super) const METERS: [usize; 7] = [4, 3, 6, 5, 7, 9, 13];
const WIDTH: usize = TONES + 128;
type Pattern = [f32; WIDTH];

pub(super) fn z(mut x: Vec<f64>) -> Vec<f64> {
    let m = mean(&x);
    let deviations: Vec<_> = x.iter().map(|v| (v - m).powi(2)).collect();
    let s = mean(&deviations).sqrt().max(1e-5);
    for v in &mut x {
        *v = ((*v - m) / s).clamp(-2.5, 2.5)
    }
    let m = mean(&x);
    for v in &mut x {
        *v -= m
    }
    x
}

fn columns<const N: usize>(x: &[[f32; N]]) -> Vec<[f32; N]> {
    let means = |x: &[[f32; N]]| {
        let mut total = [0f32; N];
        for row in x {
            for (s, v) in total.iter_mut().zip(row) {
                *s += v
            }
        }
        total.map(|v| v / x.len() as f32)
    };
    let m = means(x);
    let mut rows: Vec<[f32; N]> = x.iter().map(|r| std::array::from_fn(|j| (r[j] - m[j]).powi(2))).collect();
    let s = means(&rows).map(|v| v.sqrt().max(1e-5));
    for (r, src) in rows.iter_mut().zip(x) {
        *r = std::array::from_fn(|j| ((src[j] - m[j]) / s[j]).clamp(-2.5, 2.5))
    }
    let m = means(&rows);
    for r in &mut rows {
        for (v, a) in r.iter_mut().zip(m) {
            *v -= a
        }
    }
    rows
}

fn accents(sound: &Sound) -> Vec<f64> {
    let impulse = columns(&sound.snap);
    let impact = columns(&sound.impact);
    let mut raw = Vec::new();
    for (a, b) in impulse.iter().zip(impact) {
        let bass = (a[0] + a[1]) / 2. + (b[0] + b[1]) / 2.;
        let air = (b[6] + b[7]) / 2.;
        let middle = (a[3] + a[4] + a[5]) / 3.;
        raw.push([bass + air - middle / 2.])
    }
    columns(&raw).into_iter().map(|v| v[0] as f64).collect()
}

fn renewal(tone: &[[Pitch; 4]], mean_tone: &[Pitch]) -> Vec<f64> {
    let n = tone.len();
    let mut c = Vec::with_capacity(n + 1);
    let mut sum = [0f64; TONES];
    c.push(sum);
    for &row in mean_tone {
        let mut row = row;
        normalize(&mut row);
        for (s, x) in sum.iter_mut().zip(row) {
            *s += x as f64
        }
        c.push(sum);
    }
    let mut total = vec![0.; n];
    for width in [1, 2, 4, 8] {
        let mut distance = vec![0.; n];
        for i in 1..n {
            let a = i.saturating_sub(width);
            let b = (i + width).min(n);
            distance[i] = (0..TONES)
                .map(|j| {
                    let left = (c[i][j] - c[a][j]) / (i - a) as f64;
                    let right = (c[b][j] - c[i][j]) / (b - i) as f64;
                    (right - left).powi(2)
                })
                .sum::<f64>()
                .sqrt()
        }
        for (s, v) in total.iter_mut().zip(z(distance)) {
            *s += v
        }
    }
    let mut step = vec![[0.]; n];
    for i in 1..n {
        step[i][0] = tone[i][0].iter().zip(tone[i - 1][3]).map(|(x, y)| (x - y).powi(2)).sum::<f32>().sqrt()
    }
    for (s, v) in total.iter_mut().zip(columns(&step)) {
        *s += v[0] as f64
    }
    z(total)
}

fn patterns(f: &Sound, pitch: &[Pitch]) -> Vec<Pattern> {
    let mut out = vec![[0.; WIDTH]; pitch.len()];
    fn add<const N: usize>(out: &mut [Pattern], x: &[[f32; N]], offset: usize) {
        for (p, mut row) in out.iter_mut().zip(columns(x)) {
            normalize(&mut row);
            for (v, a) in p[offset..].iter_mut().zip(row) {
                *v = a / 3f32.sqrt()
            }
        }
    }
    add(&mut out, pitch, 0);
    add(&mut out, &f.grid, TONES);
    add(&mut out, &f.rhythm, TONES + 64);
    out
}

// Accumulate independent lanes so the compiler can vectorize the pairwise comparison.
fn similarity(a: &Pattern, b: &Pattern) -> f32 {
    let mut sums = [0f32; 8];
    for (i, (&x, &y)) in a.iter().zip(b).enumerate() {
        sums[i % 8] += x * y
    }
    ((sums[0] + sums[1]) + (sums[2] + sums[3])) + ((sums[4] + sums[5]) + (sums[6] + sums[7]))
}

// Walk one diagonal at a time instead of keeping the full beat-by-beat matrix.
fn reprise(x: &[Pattern], cancel: &dyn Fn() -> bool) -> Option<Vec<f64>> {
    let n = x.len();
    let mut result = vec![0f64; n];
    if n < 12 {
        return Some(result);
    }
    let mut c = vec![0.; n + 1];
    let mut v = vec![0f32; n];
    for lag in 4..n - 3 {
        if cancel() {
            return None;
        }
        for i in 0..n - lag {
            v[i] = similarity(&x[i], &x[i + lag]);
            c[i + 1] = c[i] + v[i] as f64;
        }
        for i in 1..n - lag - 3 {
            let after = (c[i + 4] - c[i]) / 4.;
            let before = (c[i] - c[i.saturating_sub(2)]) / i.min(2) as f64;
            let gain = after.max(0.) * (after - before).max(0.) * (1. + v[i] - v[i - 1]).max(0.) as f64;
            result[i] = result[i].max(gain);
            result[i + lag] = result[i + lag].max(gain)
        }
    }
    Some(z(result.into_iter().map(f64::sqrt).collect()))
}

fn periodicity(x: &[Pattern]) -> [Vec<f64>; 7] {
    let n = x.len();
    let mut similarities = vec![vec![0.; n]; 55];
    for (lag, row) in similarities.iter_mut().enumerate().skip(1) {
        for i in 0..n.saturating_sub(lag) {
            row[lag / 2 + i] = similarity(&x[i], &x[i + lag]) as f64
        }
    }
    METERS.map(|m| {
        let a: Vec<_> = (0..n)
            .map(|i| {
                let s = |k: usize| similarities[k][i];
                let peak = |k: usize| s(k) - (s(k - 1) + s(k + 1) + s(k - 2) + s(k + 2)) / 4.;
                let mut v = (2. * peak(m) + peak(2 * m) + peak(4 * m)) / 4.;
                if m == 6 || m == 9 {
                    v -= peak(3).max(0.) / 3.
                }
                v
            })
            .collect();
        uniform(&a, 17, true)
    })
}

pub(super) struct Votes {
    pub attack: Vec<f64>,
    pub renewal: Vec<f64>,
    pub mixed: Vec<f64>,
    pub periods: [Vec<f64>; 7],
}

pub(super) fn votes(sound: &Sound, cancel: &dyn Fn() -> bool) -> Option<Votes> {
    let pitch: Vec<Pitch> = sound.tone.iter().map(|r| std::array::from_fn(|j| r.iter().map(|x| x[j]).sum::<f32>() / 4.)).collect();
    let attack = accents(sound);
    let renewal = renewal(&sound.tone, &pitch);
    let x = patterns(sound, &pitch);
    let reprise = reprise(&x, cancel)?;
    let mixed = z(renewal.iter().zip(reprise).map(|(x, y)| x + y).collect());
    Some(Votes { attack, renewal, mixed, periods: periodicity(&x) })
}
