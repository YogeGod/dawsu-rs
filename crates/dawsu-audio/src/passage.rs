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
            let end = cue.end_ms.unwrap_or_else(|| cue.shape.cut_ms.unwrap_or(f64::INFINITY).min(cue.at_ms + cue.clip.duration_ms()));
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
                    *x += cue.clip.sample(at, side) * cue.gain * cue.shape.sides[side] * self.hits_gain;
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
mod tests {
    use super::*;
    #[test]
    fn mapper_28_offset_shared_sample_tail_cut_pan_and_boundary() {
        for rate in [44100, 48000, 96000] {
            let mut song = AudioClip { samples: vec![0.; rate as usize], channels: 1, sample_rate: rate };
            song.samples[rate as usize / 8] = 0.75;
            let clip = Arc::new(AudioClip { samples: vec![1.; rate as usize], channels: 1, sample_rate: rate });
            let cue = |at_ms| ScheduledSound {
                clip: clip.clone(),
                at_ms,
                end_ms: None,
                gain: 0.5,
                shape: crate::Shape { sides: [1., 0.5], cut_ms: None },
                strip_id: 0,
            };
            let mut earlier = cue(60.);
            earlier.shape.cut_ms = Some(120.);
            let passage = Passage {
                song: Some(Arc::new(song)),
                offset_ms: -25.,
                song_gain: 0.5,
                hits_gain: 0.5,
                sounds: vec![earlier, cue(100.), cue(140.)],
                selected: 1,
            };
            let [hit, song, other] = passage.render(&AtomicBool::new(false)).unwrap();
            assert_eq!(hit.samples.len(), rate as usize * 2 / 25);
            assert_eq!(&hit.samples[..2], &[0.25, 0.125]);
            // 125 ms is frame 5512.5 at 44.1 kHz. The mono impulse is halfway
            // between its peak and the following silence at that rate.
            let expected = if rate == 44100 { 0.1875 } else { 0.375 };
            assert_eq!(&song.samples[..2], &[expected; 2]);
            assert_eq!(&other.samples[..2], &[0.25, 0.125]);
            assert!(other.samples[rate as usize / 25..].iter().all(|&x| x == 0.));
            assert!(passage.render(&AtomicBool::new(true)).is_none());
        }
    }
}
