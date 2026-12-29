//! Evidence for a half-beat shift, including matches to distant phrases.
use super::{
    bars::{Prefix, center, chroma, energy, normalize},
    *,
};

type Row = [f32; 13];
fn dot(a: &Row, b: &Row) -> f64 {
    f64::from(a.iter().zip(b).fold(0_f32, |s, (&x, &y)| x.mul_add(y, s)))
}

// Same diagonal order and block restarts as S1. Compute each cosine
// as it enters the window and retain only the last 17 products.
fn repeats(rows: &[Row], cancel: Cancel) -> Option<(Vec<usize>, Vec<f64>)> {
    let n = rows.len();
    let mut val = vec![0.; n];
    let mut idx: Vec<_> = (0..n).collect();
    for start in (8..n.saturating_sub(8)).step_by(256) {
        let stop = (start + 256).min(n - 8);
        for lag in 60..n - start - 8 {
            if lag % 128 == 60 && cancel() {
                return None;
            }
            let top = stop.min(n - lag - 8);
            let mut ring = [0.; 17];
            let mut sum = 0.;
            for j in start - 8..top + 8 {
                let v = dot(&rows[j], &rows[j + lag]);
                ring[j % 17] = v;
                sum += v;
                if j < start + 8 {
                    continue;
                }
                let i = j - 8;
                let k = i + lag;
                if sum > val[i] {
                    val[i] = sum;
                    idx[i] = k
                }
                if sum > val[k] {
                    val[k] = sum;
                    idx[k] = i
                }
                sum -= ring[(j + 1) % 17];
            }
        }
    }
    let sw = series(n, |i| if i % 2 == idx[i] % 2 { 1. } else { -1. }).into_iter().zip(val).map(|(s, v)| s * (v / 17. - 0.62).clamp(0., 0.30) / 0.30).collect();
    Some((idx, sw))
}

fn motion(q: &Features, t: &[f64], h: &[f64]) -> Vec<Vec<f64>> {
    if q.energy.is_empty() || q.chroma.is_empty() {
        return vec![h.to_vec(); 4];
    }
    let band = Prefix::new(energy(q, 0.05));
    let c = Prefix::new(chroma(q).into_iter().map(center));
    let mut z = vec![];
    for scale in [0.6, 1.25] {
        z.push(normalize(band.rms(t, 4., scale, 0.05)));
        z.push(normalize(c.rms(t, 16., scale, 0.05)));
    }
    z
}

fn phrases(e: &[Vec<f64>], z: &[Vec<f64>]) -> Vec<Row> {
    let n = e[0].len();
    let mut used = vec![[0.; 13]; n];
    for (j, col) in e[..9].iter().chain(z).enumerate() {
        let scale = match j {
            0..=5 => 1.,
            6..=8 => 0.6,
            _ => 0.55,
        };
        let v = series(n, |i| col[i] * scale);
        let avg = uniform(&v, 17, true);
        for i in 0..n {
            used[i][j] = v[i] - avg[i]
        }
    }
    used.into_iter()
        .map(|r| {
            let norm = r.iter().map(|v| v * v).sum::<f64>().sqrt().max(0.0001);
            r.map(|v| (v / norm) as f32)
        })
        .collect()
}

pub(super) fn votes(q: &Features, x: &[f64], cancel: Cancel) -> Option<Vec<f64>> {
    let n = x.len() * 2;
    let t = series(n, |i| x[i / 2] + (i % 2) as f64 * 0.5 * period(x, i / 2));
    let e: Vec<_> = pool_grid(q).iter().map(|v| normalize(series(n, |i| read(v, t[i])))).collect();
    let hue = hue(q);
    let h = series(n, |i| read(&hue, t[i]));
    if cancel() {
        return None;
    }
    let z = motion(q, &t, &h);
    let (idx, sw) = repeats(&phrases(&e, &z), cancel)?;
    let mut clips = vec![];
    let mut sign = vec![];
    for i in 0..n {
        let mut pulse = 0.;
        for k in [4, 8, 16] {
            for j in [Some(i + k), i.checked_sub(k)].into_iter().flatten().filter(|&j| j < n) {
                pulse += e[..6].iter().map(|v| v[i].max(-1.) * v[j].max(-1.)).sum::<f64>() / 6.;
            }
        }
        let main = 0.37 * e[0][i] + 0.27 * e[1][i] + 0.36 * e[2][i];
        let bass = 0.6 * e[3][i] + 0.25 * e[4][i] + 0.15 * e[5][i];
        let delta = 0.35 * z[0][i] + 0.12 * z[2][i] + 0.32 * z[1][i] + 0.21 * z[3][i];
        let change = 0.42 * e[6][i] + 0.58 * h[i];
        clips.push([main, bass, change, delta, pulse / 6.].map(|v| v.clamp(-2., 2.)));
        sign.push(0.3 * main + 0.22 * bass + 0.28 * change + 0.20 * delta);
    }
    let signed = uniform(&series(n / 2, |i| sign[2 * i] - sign[2 * i + 1]), 21, false);
    let related = |i: usize| signed[idx[i] / 2].clamp(-0.9, 0.9) * sw[i];
    Some(series(n / 2, |i| {
        let j = i * 2;
        let direct = [0.22, 0.21, 0.23, 0.21, 0.05].iter().enumerate().map(|(c, w)| w * (clips[j + 1][c] - clips[j][c])).sum::<f64>();
        direct - 0.22 * (related(j) + related(j + 1)) * 0.5
    }))
}
