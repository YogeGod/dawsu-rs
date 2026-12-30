use super::{AudioClip, ClickSetup, State};
use crate::click_sound::sample;
use dawsu_audio::{STRIP_HITSOUNDS, ScheduledSound, Shape};
use std::sync::Arc;

const LEVELS: [f32; 4] = [0.24, 0.43, 0.67, 1.];

pub(super) fn audition((setup, level): (ClickSetup, u8)) -> (Arc<AudioClip>, f32) {
    let index = usize::from(level - 1);
    let slot = setup.slots[index];
    (sample(slot, level), LEVELS[index] * (f32::from(slot.volume) / 100.))
}

struct Voice {
    clip: Arc<AudioClip>,
    tail: Vec<f32>,
}

impl Voice {
    fn new(clip: Arc<AudioClip>) -> Self {
        // Each entry bounds the entire remaining waveform, including later
        // resonances. Round the elapsed time down for linear interpolation.
        let mut tail: Vec<_> = clip.samples.chunks(48).map(|ms| ms.iter().fold(0f32, |peak, s| peak.max(s.abs()))).collect();
        let mut peak = 0f32;
        for value in tail.iter_mut().rev() {
            peak = peak.max(*value);
            *value = peak;
        }
        Self { clip, tail }
    }
}

pub(super) fn schedule(state: &State) -> Vec<ScheduledSound> {
    let duration = state.duration();
    if state.gains.1 == 0. || duration <= 0. {
        return Vec::new();
    }
    let mut voices: [Option<Voice>; 4] = Default::default();
    let mut active = Vec::<(f64, usize, f32)>::new();
    let mut sounds = Vec::new();
    let mut push = |at_ms: f64, level: u8| {
        if !(0.0..duration).contains(&at_ms) || !(1..=4).contains(&level) {
            return;
        }
        let index = usize::from(level - 1);
        let slot = state.setup.slots[index];
        if slot.volume == 0 {
            return;
        }
        voices[index].get_or_insert_with(|| Voice::new(sample(slot, level)));
        let voice = voices[index].as_ref().unwrap();
        let weight = if state.clicks.is_some() {
            LEVELS[index]
        } else if level == 4 || slot.kit == crate::ClickKit::Classic {
            1.
        } else {
            0.72
        };
        let gain = state.gains.1 * weight * (f32::from(slot.volume) / 100.);
        // Cues ring at device speed even when the song runs slowly. Allow
        // one extra millisecond at boundaries for sample-clock rounding.
        let now = at_ms / state.speed;
        let mut overlap = 0.;
        active.retain(|&(start, i, volume)| {
            let age = ((now - start) - 1.).max(0.) as usize;
            if let Some(peak) = voices[i].as_ref().unwrap().tail.get(age) {
                overlap += peak * volume;
                true
            } else {
                false
            }
        });
        let gain = gain.min((0.94_f32 - overlap).max(0.) / 0.55);
        active.push((now, index, gain));
        sounds.push(ScheduledSound {
            at_ms,
            end_ms: None,
            clip: voice.clip.clone(),
            gain,
            strip_id: STRIP_HITSOUNDS,
            shape: Shape { sides: [1.; 2], cut_ms: None },
        });
    };
    if let Some(plan) = &state.clicks {
        for cue in plan.iter() {
            push(cue.time_ms, cue.level);
        }
    } else {
        for beat in state.beats.iter() {
            push(beat.time_ms, if beat.index == 0 { 4 } else { 2 });
        }
    }
    sounds
}
