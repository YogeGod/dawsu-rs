//! S1's conservative grouping pass, with tempo-dependent reset penalties.
use super::{
    best,
    evidence::{self, METERS, Votes},
    features::Sound,
    gap,
};
use crate::analysis::numeric::median;

const STATES: usize = 47;
const BIAS: [f64; 7] = [0., 0.05, 0.08, 0.10, 0.10, 0.13, 0.13];

#[derive(Default, Clone, Copy)]
struct State {
    meter: usize,
    phase: usize,
    group: usize,
}
impl State {
    fn penalty(self, target: usize) -> f64 {
        let reset = if self.group == target { 10. } else { 8. };
        if self.phase + 1 == self.meter { reset } else { reset + 2. }
    }
    fn template(self) -> f64 {
        let m = self.meter as f64;
        (f64::from(self.phase == 0) - 1. / m) * ((3f64 / 16.).sqrt() * m / (m - 1.).sqrt())
    }
}

#[derive(Clone, Copy, Default)]
struct Label {
    phase: usize,
    meter: usize,
    delta: f64,
}

fn decode(t: &[f64], v: &Votes, cancel: &dyn Fn() -> bool) -> Option<Vec<Label>> {
    let n = t.len();
    let mut states = [State::default(); STATES];
    let mut starts = [0; 7];
    let mut prev = [0; STATES];
    let mut next = [0; STATES];
    let mut offset = 0;
    for (group, &meter) in METERS.iter().enumerate() {
        starts[group] = offset;
        for phase in 0..meter {
            let j = offset + phase;
            states[j] = State { meter, phase, group };
            prev[j] = offset + (phase + meter - 1) % meter;
            next[prev[j]] = j;
        }
        offset += meter
    }
    let mut clock = vec![1.; n];
    for (i, p) in t.windows(3).enumerate() {
        let jump = ((p[2] - p[1]).log2() - (p[1] - p[0]).log2()).abs() * 12.;
        clock[i + 1] = 1. - 0.5 * ((jump - 1.) / 2.).clamp(0., 1.);
    }
    let template = states.map(State::template);
    let emit = |i: usize, j: usize| {
        let g = states[j].group;
        v.periods[g][i] - BIAS[g] - v.periods[0][i] + v.mixed[i] * template[j]
    };
    let mut forward = vec![[0.; STATES]; n];
    let mut back = vec![[0u8; 7]; n];
    forward[0] = std::array::from_fn(|j| emit(0, j));
    for i in 1..n {
        if i % 128 == 0 && cancel() {
            return None;
        }
        let a = &forward[i - 1];
        let mut score = prev.map(|j| a[j]);
        for (g, &start) in starts.iter().enumerate() {
            let mut win = prev[start];
            for (j, state) in states.iter().enumerate() {
                let alt = a[j] - state.penalty(g) * clock[i];
                if alt > score[start] {
                    win = j;
                    score[start] = alt
                }
            }
            back[i][g] = win as u8;
        }
        forward[i] = std::array::from_fn(|j| score[j] + emit(i, j));
    }
    let mut labels = vec![Label::default(); n];
    let mut state = best(&forward[n - 1]);
    let mut suffix = [0.; STATES];
    for i in (0..n).rev() {
        let s = states[state];
        let delta = gap(forward[i].iter().zip(suffix).map(|(a, b)| a + b));
        labels[i] = Label { phase: s.phase, meter: s.meter, delta };
        if i == 0 {
            break;
        }
        state = if s.phase == 0 { back[i][s.group] as usize } else { prev[state] };
        let score: [f64; STATES] = std::array::from_fn(|j| suffix[j] + emit(i, j));
        suffix = std::array::from_fn(|j| {
            let mut value = score[next[j]];
            for (g, &start) in starts.iter().enumerate() {
                value = value.max(score[start] - states[j].penalty(g) * clock[i])
            }
            value
        });
    }
    Some(labels)
}

// Require independent alternating attack and phrase cues before grouping threes into sixes.
fn groups(labels: &mut [Label], v: &Votes) {
    let mut i = 0;
    while i < labels.len() {
        if !matches!(labels[i].meter, 3 | 6) {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while end < labels.len() && matches!(labels[end].meter, 3 | 6) && labels[end].phase % 3 == (labels[end - 1].phase + 1) % 3 {
            end += 1
        }
        let down: Vec<_> = (i..end).filter(|&j| labels[j].phase.is_multiple_of(3)).collect();
        let pairs = down.len() / 2;
        if pairs > 0 {
            let contrast = |x: &[f64]| down.as_chunks::<2>().0.iter().map(|ab| x[ab[0]] - x[ab[1]]).sum::<f64>() / pairs as f64;
            let (y, a) = (contrast(&v.mixed), contrast(&v.attack));
            let sign = if y + a >= 0. { 1. } else { -1. };
            let support = (y * sign).min(a * sign);
            let anchor = down[usize::from(sign < 0.)];
            for (j, label) in labels.iter_mut().enumerate().take(end).skip(i) {
                if pairs >= 4 && support >= 0.5 && (i == 0 || j >= anchor) {
                    label.phase = (j + 6 - anchor) % 6;
                    label.meter = 6;
                } else {
                    label.phase %= 3;
                    label.meter = 3
                }
                label.delta = label.delta.min((pairs as f64).sqrt() * (support - 0.5).abs());
            }
        }
        i = end;
    }
}

fn isolated_two(labels: &mut [Label], t: &[f64], v: &Votes) {
    let starts: Vec<_> = (0..labels.len()).filter(|&i| labels[i].phase == 0).collect();
    for w in starts.windows(4) {
        let j = w[1];
        if j - w[0] != 4 || w[2] - j != 2 || w[3] - w[2] != 4 || labels[j - 4..j + 6].iter().any(|l| l.meter != 4) {
            continue;
        }
        if [j, j + 2].iter().all(|&k| v.renewal[k] >= 1. && labels[k].delta >= 1.) {
            labels[j].meter = 2;
            labels[j + 1].meter = 2;
        }
    }
    let d: Vec<_> = t.windows(2).map(|p| p[1] - p[0]).collect();
    for j in starts {
        if labels[j].meter != 2 {
            continue;
        }
        let typical = median(&d[j - 4..j + 6]);
        if v.renewal[j + 1].max(v.mixed[j + 1]) >= 1. || d[j..j + 2].iter().any(|x| (x / typical).log2().abs() * 12. > 1.) {
            labels[j].meter = 4;
            labels[j + 1].meter = 4;
        }
    }
}

pub(super) fn group(t: &[f64], sound: &Sound, cancel: &dyn Fn() -> bool) -> Option<Vec<(usize, u8)>> {
    let heard: Vec<_> = sound.ix.iter().map(|&i| t[i]).collect();
    let votes = evidence::votes(sound, cancel)?;
    let mut labels = decode(&heard, &votes, cancel)?;
    groups(&mut labels, &votes);
    isolated_two(&mut labels, &heard, &votes);
    let mut bars = Vec::new();
    let mut k = 0;
    for i in 0..t.len() {
        if k + 1 < sound.ix.len() && sound.ix[k + 1] <= i {
            k += 1
        }
        if labels[k].phase == 0 {
            bars.push((i, labels[k].meter as u8))
        }
    }
    Some(bars)
}
