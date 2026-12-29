//! The beat finder S1: listen, follow the pulse, write it as lines, then choose count, side and bars.

mod attack_color;
mod clear;
mod finish;
mod front;
mod numeric;
mod plan;
mod pulse;
mod refine;

use crate::{Analysis, Attack, CANCELLED, Line};
use std::cell::Cell;

/// Interleaved sound. [`crate::analyze`] has checked that it is finite and has whole frames.
#[derive(Clone, Copy)]
pub(crate) struct Audio<'a> {
    pub(crate) samples: &'a [f32],
    pub(crate) channels: usize,
    pub(crate) rate: u32,
}

impl Audio<'_> {
    pub(crate) fn frames(&self) -> usize {
        self.samples.len() / self.channels
    }

    pub(crate) fn duration_ms(&self) -> f64 {
        1000.0 * self.frames() as f64 / f64::from(self.rate)
    }
}

/// What was heard. Sound tables are stored in 16-bit float precision, as S1 does.
#[derive(Clone, Debug, Default)]
pub(crate) struct Features {
    /// Length in frames of 1 ms.
    pub(crate) n: usize,
    /// Attack strength of each ms.
    pub(crate) s: Vec<f64>,
    /// The same with more weight on low drums.
    pub(crate) a: Vec<f64>,
    /// Attack times in ms and their weights.
    pub(crate) t: Vec<f64>,
    pub(crate) w: Vec<f64>,
    /// Sharp edges: time in ms, height, support from the upper bands.
    pub(crate) edge: (Vec<f64>, Vec<f64>, Vec<f64>),
    /// Crispness of each edge and its corrected time in ms.
    pub(crate) crisp: (Vec<f64>, Vec<f64>),
    /// Every 4 ms: pulse, low, snare, hi, colour, and short, medium and long change of harmony.
    pub(crate) col: [Vec<f64>; 8],
    /// Loudness of eight bands every 4 ms.
    pub(crate) energy: Vec<[f64; 8]>,
    /// Twelve low and twelve high pitch classes every 16 ms.
    pub(crate) chroma: Vec<[f64; 24]>,
}

/// One candidate for the steady pulse, with the columns of S1's `anchors`.
pub(crate) type Anchor = [f64; 10];

/// The rough path of the pulse after all corrections: beat times in ms, and its candidates, best first.
pub(crate) struct Path {
    pub(crate) coarse: Vec<f64>,
    pub(crate) anchors: Vec<Anchor>,
}

pub(crate) fn run(audio: Audio<'_>, cancel: &dyn Fn() -> bool, progress: &dyn Fn(f32)) -> Result<Analysis, String> {
    // A stage answers "stopped" and "nothing found" alike. Remember a stop, so the two stay apart.
    let stopped = Cell::new(false);
    let stop = || {
        if !stopped.get() && cancel() {
            stopped.set(true);
        }
        stopped.get()
    };
    let step = |done: f32| {
        if stop() {
            return Err(CANCELLED.to_owned());
        }
        progress(done);
        Ok(())
    };

    step(0.0)?;
    let heard = front::describe(audio, &stop);
    step(0.35)?;
    let Some(heard) = heard else {
        return Err("The sound could not be measured.".to_owned());
    };
    let mut attacks = Vec::with_capacity(heard.edge.0.len());
    let mut attack_colors = Vec::with_capacity(heard.edge.0.len());
    for (i, (&time_ms, &strength)) in heard.edge.0.iter().zip(&heard.edge.1).enumerate() {
        if i % 256 == 0 && stop() {
            return Err(CANCELLED.to_owned());
        }
        attacks.push(Attack { time_ms, strength });
        attack_colors.push(attack_color::color(&heard.energy, time_ms, strength, heard.crisp.0[i]));
    }

    let path = pulse::track(&heard, &stop);
    step(0.65)?;
    let pulse = path.map(|path| finish::compact(&heard, path, &stop)).unwrap_or_default();
    drop(heard);
    step(0.8)?;
    if !valid(&pulse) {
        step(1.0)?;
        return Ok(Analysis { attacks, attack_colors, ..Analysis::default() });
    }

    let (mut lines, margins) = refine::refine(audio, &pulse, &stop);
    clear::align(audio, &mut lines, &stop);
    step(1.0)?;
    Ok(sheet_output(Analysis { lines, attacks, attack_colors, margins, pulse }))
}

// Project both grids only after S1 has finished using the original periods.
fn sheet_output(mut result: Analysis) -> Analysis {
    for line in result.pulse.iter_mut().chain(&mut result.lines) {
        line.beat_ms = sheet_period(line.beat_ms);
    }
    result
}

const SLACK: f64 = 1e-6;

fn sheet_period(ms: f64) -> f64 {
    if (100. - SLACK..=2000. + SLACK).contains(&ms) { ms.clamp(100., 2000.) } else { ms }
}

/// S1's own check of a finished set of lines: whole milliseconds in rising order, 30 to 600 BPM.
pub(crate) fn valid(lines: &[Line]) -> bool {
    !lines.is_empty()
        && lines.len() <= 50_000
        && lines.iter().all(|line| {
            line.time_ms.abs() <= 3_600_000.
                && line.time_ms == line.time_ms.round_ties_even()
                && (100.0..=2000.0).contains(&sheet_period(line.beat_ms))
                && (1..=32).contains(&line.meter)
        })
        && lines.windows(2).all(|pair| pair[0].time_ms < pair[1].time_ms)
}

#[test]
fn s1_bounds_match_sheet_limits() {
    let result = sheet_output(Analysis { lines: vec![Line::new(0., 100. - SLACK, 4)], pulse: vec![Line::new(0., 2000. + SLACK, 3)], ..Analysis::default() });
    assert_eq!(result.lines, [Line::new(0., 100., 4)]);
    assert_eq!(result.pulse, [Line::new(0., 2000., 3)]);
    for ms in [100. - 2. * SLACK, 2000. + 2. * SLACK, f64::NAN, f64::INFINITY] {
        assert_eq!(sheet_period(ms).to_bits(), ms.to_bits());
        assert!(!valid(&[Line::new(0., ms, 4)]));
    }
    assert!(!valid(&[Line::new(3600001., 500., 4)]));
    assert!(!valid(&[Line::new(0., 500., 33)]));
    assert!(!valid(&(0..50001).map(|i| Line::new(i as f64, 500., 4)).collect::<Vec<_>>()));
}
