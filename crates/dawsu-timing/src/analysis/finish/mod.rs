//! S1 compact clock, from the final dense fit to whole-millisecond timing lines.
mod bars;
mod excursion;
mod parity;
mod sheet;
mod simplify;
mod slotfit;
mod steady;
#[cfg(test)]
mod tests;

use crate::Line;
use crate::analysis::{
    Anchor, Features, Path, front,
    numeric::{gaussian, hue, interpolate, maximum, mean, median, percentile, pool_grid, read, uniform},
    pulse,
};

type Bar = (usize, u8);
type Cancel<'a> = &'a dyn Fn() -> bool;
fn series(n: usize, f: impl FnMut(usize) -> f64) -> Vec<f64> {
    (0..n).map(f).collect()
}
fn diff(x: &[f64]) -> Vec<f64> {
    x.windows(2).map(|p| p[1] - p[0]).collect()
}
fn period(x: &[f64], i: usize) -> f64 {
    let k = i.min(x.len() - 2);
    x[k + 1] - x[k]
}
fn peak(x: &[f64]) -> f64 {
    x.iter().copied().fold(f64::NEG_INFINITY, f64::max)
}
fn argmax(x: &[f64]) -> usize {
    (1..x.len()).fold(0, |a, b| if x[b] > x[a] { b } else { a })
}
fn valid(x: &[f64]) -> bool {
    x.len() >= 4 && x.iter().all(|v| v.is_finite()) && x.windows(2).all(|p| p[1] > p[0])
}

struct Fit {
    x: Vec<f64>,
    y: Vec<f64>,
    weights: Vec<f64>,
    guide: Vec<f64>,
    stable: bool,
}

fn fixed(q: &Features, eq: &(Vec<f64>, Vec<f64>), coarse: &[f64], anchor: Option<&Anchor>, cancel: Cancel) -> Option<Fit> {
    if cancel() || !valid(coarse) {
        return None;
    }
    let x = pulse::fit(q.n, &eq.0, &eq.1, coarse, cancel)?;
    if cancel() || !valid(&x) {
        return None;
    }
    let image = pulse::image(q.n, &eq.0, &eq.1, 4., 1.35, 0.15, cancel)?;
    if image.is_empty() {
        return None;
    }
    let (y, weights, guide, quiet) = simplify::straight(&image, &x, anchor);
    let stable = quiet || anchor.is_some_and(|a| steady::stay(&x, a) || steady::settle(q, &x, a) || steady::allow(q, &x, a));
    Some(Fit { x, y, weights, guide, stable })
}

pub(crate) fn compact(q: &Features, path: Path, cancel: Cancel) -> Vec<Line> {
    if cancel() || q.n == 0 || !valid(&path.coarse) {
        return vec![];
    }
    finish(q, path, cancel).unwrap_or_default()
}

fn finish(q: &Features, path: Path, cancel: Cancel) -> Option<Vec<Line>> {
    let anchor = path.anchors.first().filter(|a| a.iter().all(|v| v.is_finite()) && a[1] >= 1.);
    let eq = front::combine(q);
    let mut fit = fixed(q, &eq, &path.coarse, anchor, cancel)?;
    let mut smooth = None;
    if !fit.stable {
        let reduced = simplify::reduce(&fit.y, &fit.weights, &fit.guide, 155., cancel)?;
        if let Some(coarse) = excursion::correct(q, &reduced, cancel) {
            fit = fixed(q, &eq, &coarse, anchor, cancel)?;
        } else {
            smooth = Some(reduced)
        }
    }
    if cancel() {
        return None;
    }
    let bars = bars::suggest(q, &fit.x, cancel);
    if cancel() {
        return None;
    }
    if fit.stable {
        return Some(vec![steady::candidate(q, anchor?, &fit.x, &bars)]);
    }
    let w = &fit.weights;
    let smooth = match smooth {
        Some(x) => x,
        None => simplify::reduce(&fit.y, w, &fit.guide, 155., cancel)?,
    };
    let (times, weights) = if q.edge.0.is_empty() { eq } else { front::focus(q) };
    let t = slotfit::optimize(&smooth, &times, &weights, cancel)?;
    let local = simplify::regularize(&t, w, &fit.guide, cancel)?;
    let mut x = simplify::reduce(&local, w, &fit.guide, 70., cancel)?;
    if x.len() < 3 {
        return None;
    }
    let tail = diff(&x[x.len().saturating_sub(5)..]);
    x.push(x.last()? + median(&tail).round_ties_even());
    let mut w = fit.weights;
    w.push(0.20);
    Some(sheet::layout(&x, &w, &bars, cancel))
}
