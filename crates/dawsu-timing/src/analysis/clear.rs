//! Correct only isolated, sharp clicks with a single unambiguous attack per S1 beat.
//! Keep S1's count and bar phase. Leave the raw pulse, edge measurements and scores alone.
use super::{Audio, Line, valid};

pub(super) fn align(audio: Audio<'_>, lines: &mut Vec<Line>, stop: &dyn Fn() -> bool) {
    if !stop()
        && valid(lines)
        && let Some(hits) = isolated(audio, stop)
        && let Some(grid) = fit(&hits, lines, stop)
        && valid(&grid)
    {
        *lines = grid;
    }
}

// Require actual silence between short sounds. A continuous recording fails within
// the first burst. Take the peak across channels so opposite polarities cannot cancel.
fn isolated(audio: Audio<'_>, stop: &dyn Fn() -> bool) -> Option<Vec<f64>> {
    let ms = f64::from(audio.rate) / 1000.;
    let quiet = (40. * ms).ceil() as usize;
    let mut hits = Vec::new();
    let mut last = None;
    let mut start = 0;
    let amplitude = |frame: &[f32]| frame.iter().fold(0_f32, |v, x| v.max(x.abs()));
    let mut peak = 0_f32;
    for (i, frame) in audio.samples.chunks_exact(audio.channels).enumerate() {
        if i % 4096 == 0 && stop() {
            return None;
        }
        let level = amplitude(frame);
        if level == 0. {
            continue;
        }
        if last.is_none_or(|j| i - j > quiet) {
            start = i;
            hits.push(i);
        }
        peak = peak.max(level);
        if (i - start) as f64 > 150. * ms {
            return None;
        }
        last = Some(i);
    }
    if hits.len() < 10 {
        return None;
    }
    let mut times = Vec::with_capacity(hits.len());
    for start in hits {
        if stop() {
            return None;
        }
        let frames = audio.samples[start * audio.channels..].chunks_exact(audio.channels);
        // Keep clear starts unchanged. For weak codec pre-echo require one sharp
        // rise above every earlier sample within 20 ms, inside this burst alone.
        let mut prior = 0_f32;
        let offset = frames.take((20. * ms).ceil() as usize).enumerate().find_map(|(i, frame)| {
            let level = amplitude(frame);
            let sharp = if i == 0 { level >= peak * 0.1 } else { level - prior >= peak / 3. };
            prior = prior.max(level);
            sharp.then_some(i)
        })?;
        times.push((start + offset) as f64 / ms);
    }
    Some(times)
}

fn fit(hits: &[f64], lines: &[Line], stop: &dyn Fn() -> bool) -> Option<Vec<Line>> {
    let first = *lines.first()?;
    let meter = usize::from(first.meter);
    let phase = ((first.time_ms - hits[0]) / first.beat_ms).round();
    if first.omit_first_bar || !(0. ..hits.len() as f64).contains(&phase) || (hits[phase as usize] - first.time_ms).abs() > 0.2 * first.beat_ms {
        return None;
    }
    let down = phase as usize % meter;
    let mut index = phase as usize;
    for pair in lines.windows(2) {
        let span = (pair[1].time_ms - pair[0].time_ms) / pair[0].beat_ms;
        if stop() || (span - span.round()).abs() > 0.02 || pair[1].meter != first.meter {
            return None;
        }
        index += span.round() as usize;
        if index >= hits.len() || pair[1].omit_first_bar == (index % meter == down) {
            return None;
        }
    }

    // Reject subdivisions, missing hits and irregular runs. A jump requires sustained
    // support on both sides. A gradual change may move by at most 2 ms per beat.
    let mut section = 0;
    let mut disagreements = 0;
    let mut old = 0;
    let mut cuts = vec![0];
    for (i, pair) in hits.windows(2).enumerate() {
        if stop() {
            return None;
        }
        while old + 1 < lines.len() && lines[old + 1].time_ms <= pair[0] {
            old += 1;
        }
        let gap = pair[1] - pair[0];
        if !(250. ..=1500.).contains(&gap) || !(0.75..=1.3).contains(&(gap / lines[old].beat_ms)) {
            return None;
        }
        if (gap / lines[old].beat_ms - 1.).abs() > 0.05 {
            disagreements += 1;
        }
        if i > 0 && (gap - (pair[0] - hits[i - 1])).abs() > 2. {
            if i - section < 8 || hits.len() - i < 9 {
                return None;
            }
            cuts.push(i);
            section = i;
        }
    }
    // Allow a misplaced change, but never replace a sustained different tempo.
    if disagreements * 10 > hits.len() - 1 {
        return None;
    }
    cuts.push(hits.len() - 1);
    let mut grid = Vec::new();
    for span in cuts.windows(2) {
        let (mut i, end) = (span[0], span[1]);
        let slope = (hits[end] - hits[i]) / (end - i) as f64;
        let steady = (i..end).all(|k| (hits[i] + (k - i) as f64 * slope - hits[k]).abs() <= 0.4);
        // A steady first line counts backwards. For drift or a mid-bar change,
        // hide the partial bar and restore the next downbeat explicitly.
        if i == 0 && steady && down < end {
            i = down;
        }
        while i < end {
            if stop() {
                return None;
            }
            let offset = (i + meter - down) % meter;
            let j = if steady && offset == 0 { end } else { (i + meter - offset).min(end) };
            let time_ms = hits[i].round_ties_even();
            let beat_ms = if steady { slope } else { (hits[j].round_ties_even() - time_ms) / (j - i) as f64 };
            if (i..j).any(|k| (time_ms + (k - i) as f64 * beat_ms - hits[k]).abs() > 3.) {
                return None;
            }
            grid.push(Line { time_ms, beat_ms, meter: first.meter, omit_first_bar: offset != 0 });
            i = j;
        }
    }
    Some(grid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn corrected(samples: &[f32], lines: &[Line], stop: &dyn Fn() -> bool) -> Vec<Line> {
        let mut result = lines.to_vec();
        align(Audio { samples, rate: 8000, channels: 1 }, &mut result, stop);
        result
    }

    #[test]
    fn only_a_clear_beat_can_move_the_grid() {
        let mut samples = vec![0.; 48_000];
        for i in 0..12 {
            samples[800 + i * 4000] = 0.8;
        }
        let original = [Line::new(1090., 500., 3)];
        assert_eq!(corrected(&samples, &original, &|| false), [Line::new(1100., 500., 3)]);
        let calls = Cell::new(0);
        let cancel = || {
            calls.set(calls.get() + 1);
            calls.get() >= 4
        };
        assert_eq!(corrected(&samples, &original, &cancel), original);
        assert_eq!(calls.get(), 4);

        // A different count or bar reset must not be overwritten.
        for other in [vec![Line::new(90., 1000., 4)], vec![Line::new(90., 420., 4)], vec![original[0], Line::new(3090., 500., 3)]] {
            assert_eq!(corrected(&samples, &other, &|| false), other);
        }
        samples[8800] = 0.;
        assert_eq!(corrected(&samples, &original, &|| false), original);
        samples[8800] = 0.8;
        for (i, sample) in samples.iter_mut().enumerate() {
            *sample += if i % 2 == 0 { 0.001 } else { -0.001 };
        }
        assert_eq!(corrected(&samples, &original, &|| false), original);
    }

    #[test]
    fn pre_echo_needs_a_sharp_attack_and_one_hit_per_beat() {
        let original = [Line::new(1037., 500., 4)];
        let mut samples = vec![0.; 80_000];
        for i in 0..20 {
            let at = 800 + i * 4000;
            samples[at - 80..at].fill(0.002);
            samples[at] = 0.6;
            samples[at + 1] = 0.8;
        }
        assert_eq!(corrected(&samples, &original, &|| false), [Line::new(1100., 500., 4)]);
        // An already clear first sample stays the anchor even with a louder tail.
        let mut clean = samples.clone();
        for i in 0..20 {
            clean[720 + i * 4000] = 0.2;
        }
        assert_eq!(corrected(&clean, &original, &|| false), [Line::new(1090., 500., 4)]);
        let mut ramp = samples.clone();
        for i in 0..20 {
            let at = 800 + i * 4000;
            for j in 0..80 {
                ramp[at - 80 + j] = j as f32 * 0.0075;
            }
        }
        assert_eq!(corrected(&ramp, &original, &|| false), original);
        for i in 10..20 {
            samples[2800 + i * 4000] = 0.7;
        }
        assert_eq!(corrected(&samples, &original, &|| false), original);
    }
}
