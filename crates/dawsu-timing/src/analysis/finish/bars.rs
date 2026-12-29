//! Bar evidence and the meter/phase path from barlines and downbeats.
use super::*;

const METERS: [usize; 8] = [3, 4, 5, 6, 7, 9, 11, 13];
type Columns = Vec<Vec<f64>>;

pub(super) fn normalize(mut z: Vec<f64>) -> Vec<f64> {
    let avg = mean(&z);
    for v in &mut z {
        *v -= avg
    }
    let scale = mean(&series(z.len(), |i| z[i] * z[i])).sqrt().max(0.01);
    for v in &mut z {
        *v = (*v / scale).clamp(-3., 3.)
    }
    z
}

pub(super) fn energy(q: &Features, floor: f64) -> Vec<[f64; 8]> {
    let mut avg = [0.; 8];
    for row in &q.energy {
        for (a, v) in avg.iter_mut().zip(row) {
            *a += v
        }
    }
    let scale = avg.map(|v| (v / q.energy.len() as f64).max(floor));
    q.energy.iter().map(|r| std::array::from_fn(|j| r[j] / scale[j])).collect()
}

pub(super) fn chroma(q: &Features) -> Vec<[f64; 24]> {
    let scale: [f64; 24] = std::array::from_fn(|j| median(&series(q.chroma.len(), |i| q.chroma[i][j])).max(0.0002));
    q.chroma.iter().map(|r| std::array::from_fn(|j| (r[j] / scale[j]).ln_1p())).collect()
}

pub(super) fn center<const N: usize>(r: [f64; N]) -> [f64; N] {
    let avg = mean(&r);
    r.map(|v| v - avg)
}

pub(super) struct Prefix<const N: usize>(Vec<[f64; N]>);
impl<const N: usize> Prefix<N> {
    pub(super) fn new(rows: impl IntoIterator<Item = [f64; N]>) -> Self {
        let mut total = [0.; N];
        let mut sums = vec![total];
        for row in rows {
            for (a, v) in total.iter_mut().zip(row) {
                *a += v
            }
            sums.push(total)
        }
        Self(sums)
    }
    // Integrate over windows in beat coordinates, extrapolating past the
    // first and last beat before clipping to the actual spectral frames.
    pub(super) fn change(&self, x: &[f64], i: usize, res: f64, spread: f64, guard: f64) -> ([f64; N], [f64; N]) {
        let at = |u: f64| ((interpolate(i as f64 + u, x) / res).round_ties_even() as usize).min(self.0.len() - 1);
        let avg = |a: usize, b: usize| std::array::from_fn(|j| (self.0[b][j] - self.0[a][j]) / b.saturating_sub(a).max(1) as f64);
        (avg(at(-spread), at(-guard)), avg(at(guard), at(spread)))
    }
    pub(super) fn rms(&self, x: &[f64], res: f64, scale: f64, gap: f64) -> Vec<f64> {
        series(x.len(), |i| {
            let (l, r) = self.change(x, i, res, scale, gap);
            distance(l, r)
        })
    }
}

fn distance<const N: usize>(l: [f64; N], r: [f64; N]) -> f64 {
    let sq: [f64; N] = std::array::from_fn(|j| (r[j] - l[j]).powi(2));
    mean(&sq).sqrt()
}
fn contrast<const N: usize>(l: [f64; N], r: [f64; N]) -> f64 {
    let norm = |a: [f64; N]| a.iter().map(|v| v * v).sum::<f64>().sqrt();
    1. - l.iter().zip(r).map(|(a, b)| a * b).sum::<f64>() / (norm(l) * norm(r)).max(1e-6)
}

struct Evidence {
    a: Columns,
    u: Columns,
    beat: Columns,
    flow: Vec<f64>,
    tonal: Vec<f64>,
    motion: Vec<f64>,
    contrast: Columns,
}

fn measure(q: &Features, x: &[f64]) -> (Columns, Columns) {
    let n = x.len();
    let accent: Columns = q.col[..4].iter().map(|z| maximum(z, 11)).collect();
    let mut u = vec![];
    for f in [0., 0.25, 0.5, 0.75] {
        for z in &accent {
            u.push(normalize(series(n, |i| read(z, x[i] + f * period(x, i)))))
        }
    }
    let level = series(n, |i| mean(&[u[0][i], u[1][i], u[2][i], u[3][i]]));
    let mut a = vec![level, u[1].clone()];
    for z in &q.col[4..] {
        a.push(normalize(series(n, |i| read(z, x[i]))))
    }
    a.push(a[5].clone());
    (a, u)
}

// Only the RMS (even) vector columns participate in S1's score.
fn flow<const N: usize>(p: &Prefix<N>, x: &[f64], res: f64, weights: [f64; 4]) -> Vec<f64> {
    let mut out = vec![0.; x.len()];
    for (scale, w) in [0.45, 1.15, 2.2, 4.].into_iter().zip(weights) {
        for (a, v) in out.iter_mut().zip(normalize(p.rms(x, res, scale, 0.035))) {
            *a += w * v
        }
    }
    normalize(out)
}

fn spectral(q: &Features, x: &[f64], a: &mut Columns) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
    let n = x.len();
    if q.energy.is_empty() || q.chroma.is_empty() {
        return (a[0].clone(), a[1].clone(), normalize(a[2].clone()), normalize(a[4].clone()));
    }
    let raw = Prefix::new(q.energy.iter().copied());
    a[0] = normalize(series(n, |i| {
        let (l, r) = raw.change(x, i, 4., 0.55, 0.02);
        mean(&std::array::from_fn::<_, 8, _>(|j| r[j] - l[j]))
    }));
    drop(raw);
    let c = chroma(q);
    let raw = Prefix::new(c.iter().copied());
    a[6] = normalize(series(n, |i| {
        let (l, r) = raw.change(x, i, 16., 1.4, 0.11);
        contrast(center(l), center(r))
    }));
    drop(raw);
    let tonal = flow(&Prefix::new(c.into_iter().map(center)), x, 16., [0.10, 0.35, 0.30, 0.25]);
    let p = Prefix::new(energy(q, 0.1));
    let change = flow(&p, x, 4., [0.15, 0.35, 0.30, 0.20]);
    let mut level = Vec::with_capacity(n);
    let mut spectrum = Vec::with_capacity(n);
    for i in 0..n {
        let (l, r) = p.change(x, i, 4., 1.15, 0.04);
        let delta: [f64; 8] = std::array::from_fn(|j| r[j] - l[j]);
        level.push(mean(&delta));
        spectrum.push(mean(&delta[5..]));
    }
    (normalize(level), normalize(spectrum), change, tonal)
}

fn features(q: &Features, x: &[f64]) -> Evidence {
    let n = x.len();
    let (mut a, mut u) = measure(q, x);
    let (level, spectrum, flow, tonal) = spectral(q, x, &mut a);
    u.extend(a.iter().cloned());
    let mut hits = vec![];
    let mut contrast = vec![];
    for z in &q.col[..4] {
        let v = maximum(&normalize(z.clone()), 9);
        let hit = series(n, |i| read(&v, x[i]));
        contrast.push(normalize(series(n, |i| hit[i] - read(&v, x[i] - 0.5 * period(x, i)))));
        hits.push(hit)
    }
    let kick = normalize(series(n, |i| 0.72 * hits[1][i] + 0.28 * hits[3][i] - 0.24 * hits[2][i]));
    let snare = normalize(series(n, |i| 0.60 * hits[2][i] + 0.32 * hits[3][i] - 0.80 * hits[1][i]));
    let p = Prefix::<4>::new((0..q.col[0].len()).map(|i| std::array::from_fn(|j| q.col[j][i])));
    let motion = normalize(p.rms(x, 4., 1., 0.035));
    Evidence { a, u, beat: vec![level, spectrum, kick, snare], flow, tonal, motion, contrast }
}

fn accents(f: &Evidence) -> Vec<f64> {
    let n = f.a[0].len();
    let b = &f.beat;
    let original = normalize(series(n, |i| f.a.iter().zip([0.65, 0.23, 0.13, 0.06, 0.17, 0.24, 0.34]).map(|(z, w)| z[i] * w).sum()));
    let pulse = normalize(series(n, |i| 0.42 * b[0][i] + 0.30 * b[1][i] + 0.42 * b[2][i] + 0.12 * f.contrast[1][i] - 0.12 * b[3][i]));
    let after = normalize(series(n, |i| f.a[0][i] + 0.55 * f.contrast[0][i] - 0.65 * b[3][(i + n - 1) % n]));
    let arrival = normalize(series(n, |i| f.flow[i] + 0.2 * f.motion[i] + 0.7 * f.tonal[i]));
    let smooth = gaussian(&arrival, 1.3);
    let arrival = normalize(series(n, |i| arrival[i] - 0.62 * smooth[i]));
    normalize(series(n, |i| 0.4 * original[i] + 0.28 * arrival[i] + 0.16 * pulse[i] + 0.04 * after[i] + 0.36 * f.tonal[i]))
}

fn support(u: Columns) -> Columns {
    let n = u[0].len();
    let z: Columns = u.into_iter().map(normalize).collect();
    let mut memo: Columns = vec![vec![]; 53];
    let mut result = vec![];
    for m in METERS {
        for lag in [m, 2 * m, 4 * m, m / 2, m / 3] {
            if !memo[lag].is_empty() {
                continue;
            }
            let mut out = vec![0.; n];
            for i in 0..n.saturating_sub(lag) {
                let r = z.iter().map(|v| v[i] * v[i + lag]).sum::<f64>() / z.len() as f64;
                out[i + lag] += 0.5 * r;
                out[i] += 0.5 * r;
            }
            memo[lag] = uniform(&out, 60.min(n), false);
        }
        result.push(series(n, |i| {
            let mut v = memo[m][i] + 0.5 * memo[2 * m][i] + 0.24 * memo[4 * m][i];
            if m % 2 == 0 {
                v -= 0.55 * memo[m / 2][i]
            }
            if m % 3 == 0 && m > 3 {
                v -= 0.42 * memo[m / 3][i]
            }
            v - 0.16
                * match m {
                    4 => 0.,
                    3 => 1.,
                    5..=7 => 1.65,
                    _ => 2.5,
                }
        }))
    }
    center_columns(&mut result);
    result
}

fn center_columns(v: &mut Columns) {
    for i in 0..v[0].len() {
        let avg = v.iter().map(|z| z[i]).sum::<f64>() / v.len() as f64;
        for col in &mut *v {
            col[i] -= avg
        }
    }
}

fn cyclic(f: &Evidence) -> Columns {
    let n = f.a[0].len();
    let z: Columns = f.a.iter().chain(&f.u[..4]).chain(&f.beat).cloned().map(normalize).collect();
    let mut result = vec![];
    for m in METERS {
        let span = 30 / m;
        let count = series(n, |i| (1 + span.min(i / m) + span.min((n - 1 - i) / m)) as f64);
        let mut ss = vec![0.; n];
        for col in &z {
            let avg = series(n, |i| {
                let first = i - span.min(i / m) * m;
                let last = i + span.min((n - 1 - i) / m) * m;
                (first..=last).step_by(m).map(|j| col[j]).sum::<f64>() / count[i]
            });
            let local = uniform(&avg, m * 3, false);
            for i in 0..n {
                ss[i] += (avg[i] - local[i]).powi(2)
            }
        }
        for v in &mut ss {
            *v /= z.len() as f64
        }
        let smooth = uniform(&ss, 2 * m, false);
        result.push(series(n, |i| smooth[i] * count[i] - 1.));
    }
    center_columns(&mut result);
    result
}

fn route(accent: &[f64], w: Columns) -> Vec<Bar> {
    let n = accent.len();
    let mut prefix = vec![[0.; 8]; n + 1];
    for i in 0..n {
        for (m, col) in w.iter().enumerate() {
            prefix[i + 1][m] = prefix[i][m] + col[i]
        }
    }
    let mut values = vec![[-1e30; 8]; n];
    let mut back = vec![[None; 8]; n];
    let mut top = -1e30;
    let mut end = None;
    for i in 0..n {
        for (m, &d) in METERS.iter().enumerate() {
            let mut best = if i < d { prefix[i][m] } else { -1e30 };
            for (f, &length) in METERS.iter().enumerate() {
                for at in i.saturating_sub(length)..i {
                    let cost = if f != m { 7. } else { 0. } + if i - at != length { 16. } else { 0. };
                    let v = values[at][f] - cost + prefix[i][f] - prefix[at][f];
                    if v > best {
                        best = v;
                        back[i][m] = Some((at, f))
                    }
                }
            }
            values[i][m] = best + accent[i];
            let v = values[i][m] + prefix[n][m] - prefix[i][m];
            if i + d >= n && v > top {
                top = v;
                end = Some((i, m))
            }
        }
    }
    let mut out = vec![];
    while let Some((i, m)) = end {
        out.push((i, METERS[m] as u8));
        end = back[i][m]
    }
    out.reverse();
    out
}

pub(super) fn suggest(q: &Features, x: &[f64], cancel: Cancel) -> Vec<Bar> {
    if x.len() < 16 || cancel() {
        return vec![];
    }
    let f = features(q, x);
    if cancel() {
        return vec![];
    }
    let accent = accents(&f);
    let cycle = cyclic(&f);
    if cancel() {
        return vec![];
    }
    let mut w = support(f.u);
    for (col, c) in w.iter_mut().zip(cycle) {
        for (v, z) in col.iter_mut().zip(c) {
            *v += 0.13 * z.clamp(-0.65, 1.3)
        }
    }
    route(&accent, w)
}
