//! Find sustained disagreements in variable passages, then splice only
//! where several neighboring beats agree on the side that will be kept.
use super::*;

const STEP: f64 = 160.;
fn running(t: &[f64], v: &[f64], n: usize) -> Vec<f64> {
    let mut prefix = Vec::with_capacity(v.len() + 1);
    prefix.push(0.);
    for (i, &w) in v.iter().enumerate() {
        prefix.push(prefix[i] + w)
    }
    series(n, |i| {
        let a = i as f64 * STEP;
        prefix[t.partition_point(|x| *x < a + 3000.)] - prefix[t.partition_point(|x| *x < a - 3000.)]
    })
}
fn nearest(x: &[f64], t: f64) -> usize {
    let b = x.partition_point(|v| *v < t);
    let a = b.saturating_sub(1);
    let b = b.min(x.len() - 1);
    if (x[a] - t).abs() < (x[b] - t).abs() { a } else { b }
}
fn gradient(x: &[f64]) -> Vec<f64> {
    series(x.len(), |i| {
        let a = i.saturating_sub(1);
        let b = (i + 1).min(x.len() - 1);
        (x[b] - x[a]) / (b - a) as f64
    })
}
struct Measurement {
    rate: Vec<f64>,
    sharp: Vec<f64>,
    pulse: Vec<f64>,
    harm: Vec<f64>,
    live: Vec<f64>,
    cover: [Vec<f64>; 3],
}
fn measurements(ctx: &Context<'_>, x: &[f64], weights: &[f64], den: &[f64]) -> Measurement {
    let n = den.len();
    let t = &ctx.q.edge.0;
    let d = diff(x);
    let starts = &x[..d.len()];
    let edge: Vec<_> = t
        .iter()
        .map(|&a| {
            let k = x.partition_point(|v| *v < a).saturating_sub(1).min(d.len() - 1);
            ((a - x[k]) / d[k], d[k])
        })
        .collect();
    let cover = [1., 2., 4.].map(|div| {
        let v = series(t.len(), |i| {
            let (f, period) = edge[i];
            let z = f * div;
            let err = (z - z.round_ties_even()) * period / div;
            weights[i] * (1. / (1. + (err / 11.).powi(4)))
        });
        let sum = running(t, &v, n);
        series(n, |i| sum[i] / den[i].max(0.3))
    });
    let count = running(starts, &vec![1.; d.len()], n);
    let avg = |v: Vec<f64>| {
        let sum = running(starts, &v, n);
        series(n, |i| sum[i] / count[i].max(4.))
    };
    let at = |i: usize, r: f64| sample(&ctx.peaks, x[i] + r * d[i]);
    let live = avg(series(d.len(), |i| at(i, 0.)));
    let pulse = avg(series(d.len(), |i| at(i, 0.) - 0.5 * at(i, 0.5) - 0.4 * ((at(i, 0.25) + at(i, 0.75)) * 0.5)));
    let harm = avg(series(d.len(), |i| read(&ctx.hue, x[i]) - read(&ctx.hue, x[i] + 0.5 * d[i])));
    let sharp = avg(series(d.len(), |i| if i == 0 { 0. } else { (d[i].ln() - d[i - 1].ln()).abs().min(0.1) }));
    let g = gradient(x);
    let rate = filtered(&series(n, |i| g[nearest(x, i as f64 * STEP)]), 9, true);
    Measurement { rate, sharp, pulse, harm, live, cover }
}
fn probable(a: &Measurement, b: &Measurement, den: &[f64]) -> Vec<(usize, usize)> {
    let use_alt = series(den.len(), |i| {
        let ratio = a.rate[i] / b.rate[i];
        let altered = ratio.ln().abs() > 0.14 && ratio.log2().abs() < 0.87;
        let hard = b.cover[2][i] - a.cover[2][i] > 0.15 && b.cover[1][i] - a.cover[1][i] > 0.02 && b.cover[2][i] > 0.49;
        let evidence =
            0.55 * (b.pulse[i] - a.pulse[i]) + 0.45 * (b.harm[i] - a.harm[i]) + 0.30 * (b.cover[0][i] - a.cover[0][i]) + 0.20 * (b.live[i] - a.live[i]);
        f64::from(hard && altered && b.sharp[i] < 0.045 && evidence > -0.05 && den[i] > 1.8)
    });
    let mut spans: Vec<(usize, usize)> = vec![];
    for (i, v) in uniform(&use_alt, 9, false).into_iter().enumerate() {
        if v < 0.46 {
            continue;
        }
        if let Some((_, end)) = spans.last_mut()
            && i <= *end + 14
        {
            *end = i
        } else {
            spans.push((i, i))
        }
    }
    spans.retain(|(l, r)| r - l + 1 >= 9);
    spans
}
fn straight(segment: &[f64]) -> bool {
    let n = segment.len();
    if n < 16 {
        return false;
    }
    let mid = (n - 1) as f64 * 0.5;
    let avg = mean(segment);
    let mut dot = 0.;
    let mut norm = 0.;
    for (i, &t) in segment.iter().enumerate() {
        let v = i as f64 - mid;
        dot += v * t;
        norm += v * v
    }
    mean(&series(n, |i| (segment[i] - avg - (i as f64 - mid) * dot / norm).abs())) <= 2.
}
pub(super) fn change(ctx: &Context<'_>, x: &[f64], y: &[f64]) -> Option<Vec<f64>> {
    if x.len().min(y.len()) < 15 {
        return None;
    }
    let d = diff(x);
    let period = median(&d);
    if (d.iter().filter(|v| (**v / period - 1.).abs() > 0.075).count() as f64) < 0.085 * d.len() as f64 {
        return None;
    }
    let (t, z, _) = &ctx.q.edge;
    let norm = percentile(z, 97.).max(2.);
    let w = series(z.len(), |i| (z[i] / norm).min(1.25).powf(1.25));
    let den = running(t, &w, ctx.q.n.div_ceil(160));
    let a = measurements(ctx, x, &w, &den);
    if (ctx.cancel)() {
        return None;
    }
    let b = measurements(ctx, y, &w, &den);
    let mut accepted = vec![];
    for (i, j) in probable(&a, &b, &den) {
        let (l, r) = (i as f64 * STEP, j as f64 * STEP);
        let segment = &y[y.partition_point(|t| *t < l)..y.partition_point(|t| *t <= r)];
        if straight(segment) && median(&series(j - i + 1, |k| b.harm[i + k] - a.harm[i + k])) >= -0.08 {
            accepted.push((l, r));
        }
    }
    join(x, y, &accepted)
}
pub(super) fn join(x: &[f64], y: &[f64], spans: &[(f64, f64)]) -> Option<Vec<f64>> {
    if spans.is_empty() {
        return None;
    }
    let j: Vec<_> = x.iter().map(|&t| nearest(y, t)).collect();
    let dx = gradient(x);
    let dy = gradient(y);
    let err = series(x.len(), |i| (y[j[i]] - x[i]).abs());
    let boundary = |time: f64, side: isize| {
        let (l, r) = if side < 0 { (time - 2400., time + 240.) } else { (time - 240., time + 2400.) };
        let cost = |i: usize| {
            let mut sum = 0.;
            for k in 1..=3 {
                let h = i.saturating_add_signed(side * k).min(x.len() - 1);
                sum += (dx[h] / dy[j[h]] - 1.).abs() + err[h] / dx[h];
            }
            err[i] + 0.004 * (x[i] - time).abs() + 55. * (sum / 3.).min(0.40)
        };
        (x.partition_point(|v| *v < l)..x.partition_point(|v| *v <= r))
            .filter(|&i| err[i] <= 0.12 * dx[i].min(dy[j[i]]))
            .min_by(|&a, &b| cost(a).total_cmp(&cost(b)))
    };
    let mut out = vec![];
    let mut cursor = 0;
    for &(a, b) in spans {
        let (end, l) = match boundary(a, -1) {
            Some(i) => (i + 1, j[i] + 1),
            None if a < 2400. && cursor == 0 => (0, 0),
            _ => continue,
        };
        let (k, h) = match boundary(b, 1) {
            Some(k) => (k, j[k]),
            None if b > x[x.len() - 1] - 2400. => (x.len(), y.len()),
            _ => continue,
        };
        if end < cursor || k < end || h <= l {
            continue;
        }
        out.extend_from_slice(&x[cursor..end]);
        out.extend_from_slice(&y[l..h]);
        cursor = k;
    }
    if out.is_empty() {
        return None;
    }
    out.extend_from_slice(&x[cursor..]);
    out.windows(2).all(|w| w[1] - w[0] >= 140.).then_some(out)
}
