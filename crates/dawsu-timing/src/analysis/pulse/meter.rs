//! Compare side and octave on the pulse, retaining the best phase of each count.
use super::*;

pub(super) fn phase_vote(ctx: &Context<'_>, x: &[f64]) -> Vec<f64> {
    if x.len() < 20 {
        return vec![];
    }
    let n = ctx.grid[0].len().min(ctx.hue.len());
    let rows = [&ctx.hue[..n], &ctx.grid[0][..n], &ctx.grid[3][..n]];
    let scales = rows.map(|r| deviation(r).max(0.08));
    let c = series(n, |i| rows[0][i] / scales[0] + 0.28 * (rows[1][i] / scales[1]) + 0.12 * (rows[2][i] / scales[2]));
    let off = series(x.len() - 1, |i| read(&c, 0.5 * (x[i] + x[i + 1])));
    let delta = series(x.len(), |i| read(&c, x[i]) - 0.5 * (off[i.min(x.len() - 2)] + off[i.saturating_sub(1)]));
    let value: Vec<_> = uniform(&delta, 96, false).iter().map(|s| ((s + 0.18) / 0.24).clamp(-1., 0.) + 0.13 * unit((s - 0.18) / 0.3)).collect();
    if value.iter().all(|v| *v == 0.) {
        return vec![];
    }
    series(ctx.q.n.div_ceil(4), |i| {
        let z = position(x, (4 * i) as f64);
        0.25 * (interpolate(z, &value) * (TAU * z).cos())
    })
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Row {
    pub ratio: f64,
    pub phase: f64,
    pub bpm: f64,
    pub contrast: f64,
    pub half: f64,
    pub harm: f64,
    pub low: f64,
    long: f64,
    al4: f64,
    bar4: f64,
}
impl Row {
    fn orientation(self) -> f64 {
        self.harm + 0.16 * self.contrast + 0.06 * self.low + 0.05 * self.bar4
    }
}
pub(super) struct Metrics {
    pub first: Row,
    pub choices: Vec<Row>,
}
impl Metrics {
    pub fn at(&self, d: f64) -> Option<Row> {
        self.choices.iter().find(|r| r.ratio == d).copied()
    }
    pub fn octave(&self) -> Option<Row> {
        let a = self.at(1.)?;
        let mut best = 0.;
        let mut answer = None;
        for &b in &self.choices {
            if b.ratio == 1. || !(73. ..=300.).contains(&b.bpm) || b.harm < 0.1 || b.contrast < 0.2 || b.half < 0.2 {
                continue;
            }
            let r = (b.bar4 + 0.1) / (a.bar4 + 0.1);
            let s = (b.al4 + 0.1) / (a.al4 + 0.1);
            let broader = b.ratio == 2. && a.bpm >= 200. && b.long > a.long + 0.2 && b.harm > a.harm + 0.2 && b.contrast.min(b.half) > 0.35;
            if (broader || (r.min(s) > 1.2 && r * s > 2.2)) && r * s > best {
                best = r * s;
                answer = Some(b)
            }
        }
        answer
    }
    pub fn sparse(&self) -> Option<Row> {
        let a = self.at(1.)?;
        let b = self.at(2.)?;
        (b.bpm >= 73. && a.half < 0.25 * a.contrast.max(0.) && b.harm > 0.10 && b.contrast > 0.35 && b.half > 0.3).then_some(b)
    }
}
fn alternation(b: &[f64]) -> f64 {
    let g = (b.len() / 4).min(4);
    let mut sum = 0.;
    for block in b.chunks_exact(4 * g) {
        let mut v = [0.; 4];
        for (i, &x) in block.iter().enumerate() {
            v[i % 4] += x
        }
        let v = v.map(|x| x / g as f64);
        let avg = mean(&v);
        sum += mean(&v.map(|x| (x - avg).powi(2)));
    }
    sum / (b.len() / (g * 4)) as f64
}
pub(super) fn metrics(ctx: &Context<'_>, x: &[f64]) -> Metrics {
    let times = series((x.len() - 1) * 16, |i| interpolate(i as f64 / 16., x));
    let mut curves: [Vec<f64>; 10] = std::array::from_fn(|r| {
        let mut a = series(times.len(), |i| read(&ctx.grid[r], times[i]));
        let avg = mean(&a);
        let d = deviation(&a).max(0.08);
        for v in &mut a {
            *v = (*v - avg) / d
        }
        a
    });
    for i in 0..times.len() {
        curves[0][i] = (curves[0][i] + curves[2][i] + curves[3][i] * 0.5 + curves[4][i] * 0.4 + curves[5][i] * 0.3) / 3.2;
        curves[1][i] = (curves[6][i] * 0.3 + curves[7][i] + curves[8][i] * 0.8) / 2.1;
    }
    let mut choices = vec![];
    let mut first = None;
    let bpm = 60000. / median(&diff(x));
    for len in [16, 8, 32] {
        let n = times.len() / len;
        if n < 10 {
            continue;
        }
        let ratio = len as f64 / 16.;
        let mut picked: Option<Row> = None;
        for m in [0, len / 2] {
            let average = |row: usize, phase: usize| curves[row].iter().skip(phase % len).step_by(len).take(n).sum::<f64>() / n as f64;
            let peak = |row| average(row, m) - average(row, m + len / 2);
            let half = average(0, m + len / 2) - 0.5 * (average(0, m + len / 4) + average(0, m + 3 * len / 4));
            let al4 = mean(&series(4, |r| alternation(&series(n, |i| curves[r + 2][i * len + m]))));
            let h = series(n, |i| {
                let k = i * len + m;
                curves[1][k] + 0.45 * curves[3][k] + 0.15 * curves[0][k]
            });
            let bars = series(4, |j| mean(&h.iter().skip(j).step_by(4).copied().collect::<Vec<_>>()));
            let bar4 = bars.iter().copied().fold(f64::NEG_INFINITY, f64::max) - mean(&bars);
            let row = Row { ratio, phase: m as f64 / 16., bpm: bpm / ratio, contrast: peak(0), half, harm: peak(1), low: peak(3), long: peak(9), al4, bar4 };
            first.get_or_insert(row);
            if (62. ..=315.).contains(&row.bpm) && picked.is_none_or(|a| a.orientation() < row.orientation()) {
                picked = Some(row)
            }
        }
        choices.extend(picked);
    }
    Metrics { first: first.expect("metrics require at least twenty beats"), choices }
}
pub(super) fn retime(x: &[f64], anchors: &[Anchor], row: Row) -> Option<Path> {
    let d = row.ratio;
    let p = row.phase;
    let mut start = p.rem_euclid(d);
    if start > 0.5 * d {
        start -= d
    }
    let n = ((x.len() as f64 - 1. + 0.00001 - start) / d).ceil() as usize;
    let coarse = series(n, |i| interpolate(start + i as f64 * d, x));
    if n < 4 || coarse.windows(2).any(|w| !(148. ..=1050.).contains(&(w[1] - w[0]))) {
        return None;
    }
    let mut path = Path { coarse, anchors: vec![] };
    if let Some(&a) = anchors.first().filter(|a| (a[1] / median(&diff(x)) - 1.).abs() <= 0.05) {
        let period = a[1] * d;
        let mut best = f64::INFINITY;
        for i in 0..(d.max(1.) as usize) {
            let t = a[0] + (p + i as f64) * a[1];
            let err = median(&series(n, |j| wrap(path.coarse[j] - t, period).abs()));
            if err <= 15. && err < best {
                best = err;
                let mut new = a;
                new[0] = t.rem_euclid(period);
                new[1] = period;
                path.anchors = vec![new];
            }
        }
    }
    Some(path)
}
pub(super) fn related(x: &[f64], anchors: &[Anchor]) -> Option<Anchor> {
    if anchors.len() < 2 || x.len() < 25 {
        return None;
    }
    let d = filtered(&diff(x), 9, false);
    let total = d.iter().sum::<f64>();
    let first = anchors[0];
    let support = |a: Anchor, b: Anchor| d.iter().filter(|&&v| (v / a[1] - 1.).abs() < 0.021 || (v / b[1] - 1.).abs() < 0.021).sum::<f64>();
    if support(first, first) < 0.15 * total {
        return None;
    }
    for &a in &anchors[1..] {
        let ratio = (first[1] / a[1]).max(a[1] / first[1]);
        if (ratio - 1.5).abs().min((ratio - 2.).abs()) > 0.008 {
            continue;
        }
        if support(a, a) >= 0.15 * total && support(first, a) >= 0.86 * total {
            return Some(if a[3] > first[3] { a } else { first });
        }
    }
    None
}
