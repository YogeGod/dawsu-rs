use crate::analysis::numeric::{half, mean, median, percentile};

fn robust(values: &mut [f64], p: f64) {
    let center = median(values);
    let range = (percentile(values, p) - center).max(1e-5);
    for v in values {
        *v = ((*v - center) / range).clamp(-0.7, 2.5);
    }
}

fn by_band(rows: &mut [[f64; 8]]) {
    for b in 0..8 {
        let mut column: Vec<_> = rows.iter().map(|x| x[b]).collect();
        robust(&mut column, 98.);
        for (row, v) in rows.iter_mut().zip(column) {
            row[b] = v;
        }
    }
}

fn prefix<const N: usize>(rows: impl Iterator<Item = [f64; N]>) -> Vec<[f64; N]> {
    let mut cumulative = vec![[0.; N]];
    let mut total = [0.; N];
    for row in rows {
        for (s, x) in total.iter_mut().zip(row) {
            *s += x;
        }
        cumulative.push(total);
    }
    cumulative
}

fn diff(c: &[[f64; 8]], i: usize, gap: usize, width: usize) -> [f64; 8] {
    let n = c.len() - 1;
    std::array::from_fn(|b| {
        let after = (c[(i + gap + width).min(n)][b] - c[(i + gap).min(n)][b]) / width as f64;
        let before = (c[i.saturating_sub(gap)][b] - c[i.saturating_sub(gap + width)][b]) / width as f64;
        after - before
    })
}

fn tonal_change(c: &[[f64; 24]], i: usize, frames: usize) -> f64 {
    let n = c.len() - 1;
    let mut change = 0.;
    for start in [0, 12] {
        let (mut ll, mut rr, mut lr) = (0., 0., 0.);
        for b in start..start + 12 {
            let l = c[i.saturating_sub(2)][b] - c[i.saturating_sub(2 + frames)][b];
            let r = c[(i + frames + 2).min(n)][b] - c[(i + 2).min(n)][b];
            ll += l * l;
            rr += r * r;
            lr += l * r;
        }
        let norm = ll.sqrt() * rr.sqrt();
        if norm > 1e-5 {
            change += 1. - lr / norm;
        }
    }
    change.max(0.)
}

pub(super) fn sound_colour(mut flux: Vec<[f64; 8]>, energy: &[[f64; 8]], chroma: &[[f64; 24]], cancel: &dyn Fn() -> bool) -> Option<[Vec<f64>; 8]> {
    let n = energy.len();
    by_band(&mut flux);
    // S1 rolls normalized novelty by one frame, including the wrap at zero.
    flux.rotate_right(1);
    let mut fields = std::array::from_fn(|_| Vec::with_capacity(n));
    let c = prefix(energy.iter().copied());
    let mut positive = Vec::with_capacity(n);
    for i in 0..n {
        if i % 4096 == 0 && cancel() {
            return None;
        }
        positive.push(diff(&c, i, 2, 15).map(|v| v.max(0.)));
        let change = diff(&c, i, 6, 43);
        fields[4].push(change.iter().map(|v| v * v).sum::<f64>().sqrt());
    }
    drop(c);
    by_band(&mut positive);
    for (p, f) in positive.into_iter().zip(flux) {
        fields[0].push(mean(&f));
        fields[1].push((p[0] + 0.35 * p[1]) * 0.74 + 0.26 * f[0]);
        fields[2].push((p[1] + p[2]) * 0.34 + mean(&f[2..6]) * 0.55);
        fields[3].push(mean(&p[6..]) * 0.40 + mean(&f[6..]) * 0.60);
    }
    let scale: [f64; 24] = std::array::from_fn(|b| {
        let column: Vec<_> = chroma.iter().map(|r| r[b]).collect();
        percentile(&column, 80.).max(1e-4)
    });
    let c = prefix(chroma.iter().map(|row| std::array::from_fn(|b| (row[b] / scale[b] * 3.).ln_1p())));
    for (out, frames) in fields[5..].iter_mut().zip([6, 15, 28]) {
        if cancel() {
            return None;
        }
        let t: Vec<_> = (0..chroma.len()).map(|i| tonal_change(&c, i, frames)).collect();
        for i in 0..n {
            let j = i / 4;
            out.push(t[j] + (t[(j + 1).min(t.len() - 1)] - t[j]) * 0.25 * (i % 4) as f64);
        }
    }
    for (b, field) in fields.iter_mut().enumerate() {
        if cancel() {
            return None;
        }
        robust(field, if b < 5 { 98. } else { 95. });
        for v in field {
            *v = half(*v);
        }
    }
    Some(fields)
}
