//! S1 reading.py. The phase search runs separately on each stretch of one count.
use super::{
    Audio, Line, Margin, best, gap,
    tables::{self, Tick},
};
use crate::analysis::numeric::{mean, median};

struct Grid {
    clock: Vec<f64>,
    step: Vec<f64>,
    factor: usize,
    origin: usize,
}

fn lattice(lines: &[Line], end: f64) -> Option<Grid> {
    let mut spans: Vec<_> = lines.iter().enumerate().map(|(i, l)| (l.beat_ms, (lines.get(i + 1).map_or(end, |v| v.time_ms) - l.time_ms).max(0.))).collect();
    let half = spans.iter().map(|v| v.1).sum::<f64>() / 2.;
    spans.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut cumulative = 0.;
    let mid = spans
        .iter()
        .find(|v| {
            cumulative += v.1;
            cumulative >= half
        })?
        .0;
    let factor = 4usize << ((mid * 0.003).log2() - 1e-8).ceil().clamp(0., 2.) as usize;
    let f = factor as f64;
    let mut loc = vec![0i64];
    for pair in lines.windows(2) {
        let beats = ((pair[1].time_ms - pair[0].time_ms) / pair[0].beat_ms).round_ties_even().max(1.) as i64;
        loc.push(loc.last()?.checked_add(beats.checked_mul(factor as i64)?)?);
    }
    let begin = ((-lines[0].time_ms - 1e-6) * f / lines[0].beat_ms).ceil() as i64;
    let last = lines.last()?;
    let stop = loc.last()?.checked_add(((end - last.time_ms) * f / last.beat_ms).ceil() as i64)?;
    let len = stop.checked_sub(begin)?;
    if len < 10 || len as f64 > (end / 99. + lines.len() as f64 + 2.) * f {
        return None;
    }
    let mut clock = Vec::with_capacity(len as usize);
    let mut step = Vec::with_capacity(len as usize);
    let mut j = 0;
    for k in begin..stop {
        while j + 1 < loc.len() && k >= loc[j + 1] {
            j += 1
        }
        let d = lines[j].beat_ms / f;
        clock.push(lines[j].time_ms + (k - loc[j]) as f64 * d);
        step.push(d);
    }
    Some(Grid { clock, step, factor, origin: (-begin.rem_euclid(factor as i64)).rem_euclid(factor as i64) as usize })
}

fn blocks(g: &Grid) -> Vec<usize> {
    let mut edges = vec![0];
    let mut a = 0;
    for b in 1..=g.step.len() {
        if b < g.step.len() && (g.step[b].ln() - g.step[b - 1].ln()).abs() <= 0.08 {
            continue;
        }
        let n = ((g.clock[b - 1] - g.clock[a]) / 16000.).round_ties_even().max(1.) as usize;
        let span = (b - a) as f64 / n as f64;
        edges.extend((1..n).map(|i| (a as f64 + i as f64 * span).round_ties_even() as usize));
        edges.push(b);
        a = b;
    }
    edges
}

// Forward and backward scores both include this block. Subtract it once for the margin.
pub(super) fn path(score: &[Vec<f64>], price: f64) -> (Vec<usize>, Vec<f64>) {
    let n = score.len();
    let mut forward = score.to_vec();
    for i in 1..n {
        let (prev, current) = forward.split_at_mut(i);
        let prev = &prev[i - 1];
        let switch = prev[best(prev)] - price;
        for (v, p) in current[0].iter_mut().zip(prev) {
            *v += p.max(switch)
        }
    }
    let mut choice = vec![0; n];
    let mut margin = vec![0.; n];
    let mut back = score[n - 1].clone();
    for i in (0..n).rev() {
        let f = &forward[i];
        let k = best(f);
        choice[i] = if i + 1 < n && f[choice[i + 1]] >= f[k] - price { choice[i + 1] } else { k };
        margin[i] = gap((0..f.len()).map(|j| f[j] + back[j] - score[i][j]));
        if i > 0 {
            let switch = back[best(&back)] - price;
            for (v, s) in back.iter_mut().zip(&score[i - 1]) {
                *v = *s + v.max(switch)
            }
        }
    }
    (choice, margin)
}

fn unit(x: &mut [f64]) {
    let m = mean(x);
    let deviations: Vec<_> = x.iter().map(|v| (v - m).powi(2)).collect();
    let scale = mean(&deviations).sqrt() + 1e-8;
    for v in x {
        *v /= scale
    }
}

fn fold(x: &[f64], a: usize, b: usize, n: usize) -> Vec<f64> {
    let mut sums = vec![0.; n];
    let mut counts = vec![0usize; n];
    for i in a..b {
        sums[i % n] += x[i];
        counts[i % n] += 1
    }
    for (v, count) in sums.iter_mut().zip(counts) {
        *v /= count.max(1) as f64
    }
    sums
}

fn difference<const N: usize>(x: &Tick, y: &Tick) -> f64 {
    mean(&std::array::from_fn::<_, N, _>(|i| (x[i] - y[i]).abs()))
}

fn repetition(y: &[Tick], edges: &[usize]) -> Vec<[f64; 3]> {
    let mut logs = vec![[0.; 5]; edges.len() - 1];
    for (k, n) in [1, 2, 4, 8, 16].into_iter().enumerate() {
        let mut p = vec![0.; y.len().saturating_sub(n) + 1];
        for i in 1..p.len() {
            p[i] = p[i - 1] + difference::<19>(&y[i - 1 + n], &y[i - 1])
        }
        for (log, pair) in logs.iter_mut().zip(edges.windows(2)) {
            let a = pair[0].min(p.len() - 1);
            let b = pair[1].saturating_sub(n).max(a);
            log[k] = ((p[b] - p[a]) / (b - a).max(1) as f64 + 1e-7).ln()
        }
    }
    logs.iter()
        .zip(edges.windows(2))
        .map(|(row, pair)| {
            let ratio = |i: usize| (row[i] - row[i + 1]) * (1. - (2 << i) as f64 / (pair[1] - pair[0]) as f64).max(0.);
            [ratio(1), ratio(2) - ratio(0), ratio(3) - ratio(1)]
        })
        .collect()
}

fn phases(y: &[Tick], n: usize) -> Vec<f64> {
    let mut strength: Vec<_> = y.iter().map(|r| (r[1] + r[5]) * mean(&r[7..10])).collect();
    let mut novelty = vec![0.; y.len()];
    for i in n..y.len() {
        let diff = difference::<6>(&y[i], &y[i - n]);
        novelty[i] += diff;
        novelty[i - n] += diff;
    }
    unit(&mut strength);
    unit(&mut novelty);
    for (v, z) in strength.iter_mut().zip(novelty) {
        *v += 0.5 * z
    }
    strength
}

pub(super) fn choose(audio: Audio<'_>, lines: &[Line], cancel: &dyn Fn() -> bool) -> Option<(Vec<f64>, bool, Vec<Margin>)> {
    let end = audio.duration_ms();
    let g = lattice(lines, end)?;
    let mut y = tables::ticks(audio, &g.clock, cancel)?;
    let edges = blocks(&g);
    let mut column = Vec::with_capacity(y.len());
    for j in 0..19 {
        column.clear();
        column.extend(y.iter().map(|r| r[j]));
        unit(&mut column);
        for (row, &v) in y.iter_mut().zip(&column) {
            row[j] = v
        }
    }
    if cancel() {
        return None;
    }
    let attack: Vec<_> = y.iter().map(|r| r[0]).collect();
    let rhythm = repetition(&y, &edges);
    let mut seconds = Vec::new();
    let mut scores = Vec::new();
    for (i, pair) in edges.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let duration = (g.clock.get(b).copied().unwrap_or(g.clock[b - 1] + g.step[b - 1]) - g.clock[a]) / 1000.;
        seconds.push(duration);
        let rate = 60000. / median(&g.step[a..b]);
        let center = (a + b) / 2;
        let radius = (rate / 40.) as usize;
        let amp = fold(&attack, a.min(center.saturating_sub(radius)), y.len().min(b.max(center + radius)), 4);
        let k = best(&amp);
        let half = amp[(k + 2) % 4] / (amp[k] + 1e-8);
        let hold = 4. * (135. * g.factor as f64 / rate).ln().max(0.) * ((0.8 - half) * 6.).clamp(0., 1.);
        let mut score = vec![0.; 4];
        for (j, prior) in [4. * 186., 8. * 227., 16. * 227.].into_iter().enumerate() {
            let tempo = (rate * std::f64::consts::SQRT_2 / prior).ln();
            score[j + 1] = score[j] + (tempo + rhythm[i][j]).clamp(-1., 1.);
        }
        score[g.factor.ilog2() as usize - 1] += hold;
        for v in &mut score {
            *v *= duration
        }
        scores.push(score);
    }
    let (level, count) = path(&scores, 8.);
    let mut beats = Vec::new();
    let mut margins = Vec::new();
    let mut start = 0;
    let mut constant = lines.len() == 1;
    let mut cached: [Option<Vec<f64>>; 4] = Default::default();
    let mut start_ms = 0.;
    while start < level.len() {
        if cancel() {
            return None;
        }
        let mut stop = start + 1;
        while stop < level.len() && level[stop] == level[start] {
            stop += 1
        }
        let h = 2usize << level[start];
        let z = cached[level[start]].get_or_insert_with(|| phases(&y, h));
        let modulus = g.factor.min(h);
        let votes: Vec<_> = (start..stop)
            .map(|i| {
                let mut v = fold(z, edges[i], edges[i + 1], h);
                for (j, s) in v.iter_mut().enumerate() {
                    if j % modulus == g.origin % modulus {
                        *s += 0.16
                    }
                    *s *= seconds[i]
                }
                v
            })
            .collect();
        let (p, phase) = path(&votes, 48.);
        constant &= start == 0 && p.iter().all(|&v| v == p[0]);
        for i in start..stop {
            let b = edges[i + 1];
            beats.extend((edges[i]..b).filter(|k| k % h == p[i - start]).map(|k| g.clock[k]));
            let end_ms = g.clock.get(b).map_or(end.ceil(), |x| x.round_ties_even());
            margins.push(Margin { start_ms, end_ms, count: count[i], phase: phase[i - start] });
            start_ms = end_ms;
        }
        start = stop;
    }
    Some((beats, constant, margins))
}
