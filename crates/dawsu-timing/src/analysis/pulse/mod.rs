//! S1's compact clock through the switch to a freer pulse in disputed passages.
mod anchors;
mod fine;
mod meter;
mod rhythm;
mod search;
mod switches;
#[cfg(test)]
mod tests;
mod trios;

use crate::analysis::{
    Anchor, Features, Path, front,
    numeric::{gaussian, hue, interpolate, maximum, mean, median, percentile, pool_grid, read, uniform},
};
pub(crate) use fine::{fit, image};
use search::{Direction, Search};
use std::f64::consts::TAU;

fn series(n: usize, f: impl FnMut(usize) -> f64) -> Vec<f64> {
    (0..n).map(f).collect()
}
fn diff(x: &[f64]) -> Vec<f64> {
    x.windows(2).map(|w| w[1] - w[0]).collect()
}
fn unit(v: f64) -> f64 {
    v.clamp(0., 1.)
}
fn wrap(v: f64, period: f64) -> f64 {
    (v + 0.5 * period).rem_euclid(period) - 0.5 * period
}
fn sample(y: &[f64], t: f64) -> f64 {
    y[(t.round_ties_even() as usize).min(y.len() - 1)]
}
fn deviation(x: &[f64]) -> f64 {
    let avg = mean(x);
    mean(&series(x.len(), |i| (x[i] - avg).powi(2))).sqrt()
}
fn position(x: &[f64], t: f64) -> f64 {
    let j = x.partition_point(|v| *v <= t);
    if j == 0 {
        return 0.;
    }
    if j == x.len() {
        return (j - 1) as f64;
    }
    (j - 1) as f64 + (t - x[j - 1]) / (x[j] - x[j - 1])
}
fn filtered(x: &[f64], width: usize, nearest: bool) -> Vec<f64> {
    let n = x.len() as isize;
    series(x.len(), |i| {
        let mut values = [0.; 9];
        for (k, v) in values[..width].iter_mut().enumerate() {
            let j = (i + k) as isize - (width / 2) as isize;
            let index = if nearest {
                j.clamp(0, n - 1)
            } else {
                let a = j.rem_euclid(n * 2);
                a.min(n * 2 - 1 - a)
            };
            *v = x[index as usize];
        }
        *values[..width].select_nth_unstable_by(width / 2, f64::total_cmp).1
    })
}
struct Context<'a> {
    q: &'a Features,
    cancel: &'a dyn Fn() -> bool,
    hue: Vec<f64>,
    grid: [Vec<f64>; 10],
    peaks: Vec<f64>,
    response: Vec<f64>,
}
impl Context<'_> {
    fn fit(&self, x: &[f64]) -> Option<Vec<f64>> {
        fine::optimize(x, &self.response, false, self.cancel)
    }
    fn infer(&self, anchors: Vec<Anchor>) -> Option<(Path, Vec<f64>)> {
        let mut coarse = self.search(&[], Direction::Guided(anchors.first()), &[])?;
        let delta = meter::phase_vote(self, &coarse);
        if delta.iter().any(|v| v.abs() > 1e-5) {
            coarse = self.search(&[], Direction::Guided(anchors.first()), &delta)?;
        }
        let mut path = Path { coarse, anchors };
        let mut x = self.fit(&path.coarse)?;
        if x.len() >= 20
            && let Some(row) = meter::metrics(self, &x).octave()
            && let Some(next) = meter::retime(&x, &path.anchors, row)
        {
            path = next;
            x = self.fit(&path.coarse)?;
        }
        Some((path, x))
    }
    fn choose(&self, path: Path, x: &[f64]) -> Option<Path> {
        if x.len() < 24 {
            return Some(path);
        }
        if let Some(vote) = trios::regroup(self, x) {
            return Some(Path { coarse: self.search(x, Direction::Triple(&vote), &[])?, anchors: vec![] });
        }
        if let Some(row) = meter::related(x, &path.anchors) {
            return Some(Path { coarse: self.search(x, Direction::Global(&row), &[])?, anchors: vec![row] });
        }
        let rows = meter::metrics(self, x);
        let first = rows.first;
        if first.low < -0.95 && first.half > 0.9 {
            return Some(Path { coarse: self.search(x, Direction::Local { ratio: 1., phase: 0.5, amp: 0.49 }, &[])?, anchors: vec![] });
        }
        let sparse = rows.sparse();
        let bass = rows.at(2.).filter(|b| b.low > 1.8 && b.contrast > 0.25 && first.half < 0.1);
        let Some(row) = sparse.or(bass) else { return Some(path) };
        let veto = trios::protect(self, x)?;
        // rival.choose(rerun=True) repeats the same related-rate test and
        // redirect on this exact x. Only a genuine sparse vote restores anchors.
        let anchors = sparse.and_then(|r| meter::retime(x, &path.anchors, r)).map(|p| p.anchors).unwrap_or_default();
        if veto && !anchors.first().is_some_and(|a| a[4] >= 0.18 && a[5] < 2.8) {
            return Some(path);
        }
        let coarse = self.search(x, Direction::Local { ratio: row.ratio, phase: row.phase, amp: 0.12 }, &[])?;
        Some(Path { coarse, anchors })
    }
}
pub(crate) fn track(q: &Features, cancel: &dyn Fn() -> bool) -> Option<Path> {
    let (edges, z, _) = &q.edge;
    if cancel() || q.n < 2000 || q.t.len() < 8 || edges.len() < 5 || q.s.len() != q.n || q.a.len() != q.n || edges.len() != z.len() {
        return None;
    }
    let high = percentile(z, 99.);
    if high < 4.2 && high < 3.25 * median(z) && edges.len() as f64 / q.n as f64 > 0.023 {
        return None;
    }
    let hue = hue(q);
    let anchors = anchors::find(q, &hue, cancel)?;
    if cancel() {
        return None;
    }
    let (t, w) = front::combine(q);
    let ctx = Context { q, cancel, hue, grid: pool_grid(q), peaks: maximum(&q.s, 23), response: image(q.n, &t, &w, 5., 1.45, 0.22, cancel)? };
    let (path, x) = ctx.infer(anchors)?;
    let original = path.coarse.clone();
    let mut path = ctx.choose(path, &x)?;
    if path.coarse.len() < 4 || cancel() {
        return None;
    }
    let free = ctx.search(&[], Direction::Free, &[])?;
    let y = image(q.n, &q.t, &q.w, 4., 1.55, 0.12, cancel)?;
    let alt = fine::optimize(&free, &y, true, cancel)?;
    let primary = if original == path.coarse { x } else { ctx.fit(&path.coarse)? };
    if let Some(joined) = switches::change(&ctx, &primary, &alt) {
        path.coarse = joined
    }
    (!cancel()).then_some(path)
}
