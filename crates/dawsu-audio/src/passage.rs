//! Dry 1x reconstruction. Every source uses the same song clock and calibration.
use crate::{AudioClip, ScheduledSound};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub struct Passage {
    pub song: Option<Arc<AudioClip>>,
    pub offset_ms: f64,
    pub song_gain: f32,
    pub hits_gain: f32,
    pub sounds: Vec<ScheduledSound>,
    pub selected: usize,
}

impl Passage {
    pub fn render(&self, stop: &AtomicBool) -> Option<[AudioClip; 3]> {
        let start = self.sounds.get(self.selected)?.at_ms;
        let rate = self.song.as_ref().map_or(self.sounds[self.selected].clip.sample_rate, |s| s.sample_rate).clamp(8000, 192000);
        let mut clips: [AudioClip; 3] = std::array::from_fn(|_| AudioClip { samples: vec![0.; 2 * (rate as usize / 25)], channels: 2, sample_rate: rate });
        if let Some(song) = &self.song {
            for (i, pair) in clips[1].samples.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let at = ((start - self.offset_ms) / 1000. + i as f64 / rate as f64) * song.sample_rate as f64;
                for (side, x) in pair.iter_mut().enumerate() {
                    *x = song.sample(at, side) * self.song_gain;
                }
            }
        }
        for (index, cue) in self.sounds.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let end = crate::mixer::cue_end(cue, 1.);
            if cue.at_ms >= start + 40. || end <= start {
                continue;
            }
            let target = if index == self.selected { 0 } else { 2 };
            let len = cue.clip.samples.len() / cue.clip.channels.max(1);
            if len == 0 {
                continue;
            }
            for (i, pair) in clips[target].samples.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let ms = start + 1000. * i as f64 / rate as f64;
                if ms < cue.at_ms || ms >= end {
                    continue;
                }
                let mut at = (ms - cue.at_ms) * cue.clip.sample_rate as f64 / 1000.;
                if cue.end_ms.is_some() {
                    at %= len as f64;
                }
                for (side, x) in pair.iter_mut().enumerate() {
                    *x += cue.sample(at, side) * cue.gain * cue.shape.sides[side] * self.hits_gain;
                }
            }
        }
        for clip in &mut clips {
            for x in &mut clip.samples {
                if !x.is_finite() {
                    *x = 0.;
                }
            }
        }
        Some(clips)
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-audio/unit/passage.rs"]
mod tests;
