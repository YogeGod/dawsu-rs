use super::*;

struct Hint {
    left: usize,
    right: usize,
    delta: f64,
    cost: f64,
}

fn boundaries(x: &[f64]) -> Vec<Hint> {
    let d = diff(x);
    let n = d.len();
    if n < 12 {
        return vec![];
    }
    let context: Vec<_> = d
        .windows(5)
        .map(|s| {
            let center = median(s);
            let err = series(5, |j| (s[j] / center - 1.).abs());
            (center, mean(&err).max(0.5 * peak(&err)))
        })
        .collect();
    let mut seq = vec![];
    for width in 1..=8 {
        for i in 5..(n - 4).saturating_sub(width) {
            let j = i + width;
            let (p, a) = context[i - 5];
            let (q, b) = context[j];
            let u = 0.5 * (p + q);
            let delta = (x[j] - x[i]) / u - width as f64;
            let change = (q / p - 1.).abs();
            let dirt = a + b;
            let offset = (delta.abs() - 0.5).abs();
            let signed = |v: f64| (v / u - 1.) * delta.signum();
            if offset > 0.147 || change > 0.078 || dirt > 0.08 || signed(d[i]).min(signed(d[j - 1])) < 0.021 {
                continue;
            }
            let excess = d[i..j].iter().map(|v| (v / u - 1.).abs()).sum::<f64>() - delta.abs();
            if excess > 0.16 {
                continue;
            }
            seq.push(Hint { left: i, right: j, delta, cost: offset + 1.5 * change + 2. * dirt + excess + 0.003 * width as f64 });
        }
    }
    seq.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    let mut blocked = vec![false; x.len()];
    let mut chosen = vec![];
    for h in seq {
        if blocked[h.left..=h.right].iter().any(|b| *b) {
            continue;
        }
        blocked[h.left - 3..=h.right + 3].fill(true);
        chosen.push(h);
    }
    chosen.sort_by_key(|h| h.left);
    chosen
}

fn decide(hints: &[Hint], v: &[f64]) -> Vec<bool> {
    let mut prev = [0., -0.4];
    let mut path = vec![];
    let mut left = 0;
    for i in 0..=hints.len() {
        let right = hints.get(i).map_or(v.len(), |h| h.left);
        let m = if left < right { mean(&v[left..right]) } else { -1. };
        let mut support = m - 0.045;
        if i > 0 && i < hints.len() {
            support = support.min(0.)
        }
        if i == 0 && m < 0.08 {
            support = -1e6
        }
        if i > 0 {
            let bonus = 1.42 * (1. - hints[i - 1].cost / 0.23);
            let z = [[prev[0], prev[1] + bonus], [prev[0] + bonus, prev[1]]];
            path.push(z.map(|row| argmax(&row)));
            prev = z.map(|row| peak(&row));
        }
        prev[1] += support * (right.saturating_sub(left).clamp(1, 160) as f64).sqrt() - 0.05;
        if let Some(h) = hints.get(i) {
            left = h.right
        }
    }
    let mut state = usize::from(prev[1] - 0.4 > prev[0]);
    let mut result = vec![state != 0];
    for back in path.iter().rev() {
        state = back[state];
        result.push(state != 0)
    }
    result.reverse();
    result
}

fn rotate(x: &[f64], hints: &[Hint], states: &[bool]) -> Vec<f64> {
    let mut out = vec![];
    let append = |out: &mut Vec<f64>, i: usize, j: usize, shift: bool| {
        if shift { out.extend(x[i..=j].windows(2).map(|p| 0.5 * (p[0] + p[1]))) } else { out.extend_from_slice(&x[i..=j]) }
    };
    let mut prev = states[0];
    let mut i = 0;
    for (h, &new) in hints.iter().zip(&states[1..]) {
        if prev == new {
            continue;
        }
        append(&mut out, i, h.left, prev);
        let left = out[out.len() - 1];
        let right = if new { (x[h.right] + x[h.right + 1]) * 0.5 } else { x[h.right] };
        let n = h.right - h.left + usize::from(h.delta > 0.);
        let step = (right - left) / n as f64;
        out.extend((1..n).map(|k| left + step * k as f64));
        i = h.right;
        prev = new;
    }
    append(&mut out, i, x.len() - 1, prev);
    out
}

pub(super) fn correct(q: &Features, x: &[f64], cancel: Cancel) -> Option<Vec<f64>> {
    let hints = boundaries(x);
    if hints.is_empty() || cancel() {
        return None;
    }
    let votes = parity::votes(q, x, cancel)?;
    let states = decide(&hints, &votes);
    if !states.iter().any(|b| *b) {
        return None;
    }
    let y = rotate(x, &hints, &states);
    (y.len() >= 4 && y.windows(2).all(|p| p[1] - p[0] >= 135.)).then_some(y)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn half_phase_can_restore_a_beat() {
        let x = series(32, |i| i as f64 * 400. + if (9..21).contains(&i) { 200. } else { 0. });
        let hints = boundaries(&x);
        assert_eq!(hints.len(), 2);
        let states = decide(&hints, &[0.; 32]);
        assert_eq!(states, [false, true, false]);
        assert_eq!(rotate(&x, &hints, &states), series(32, |i| i as f64 * 400.));
    }
}
