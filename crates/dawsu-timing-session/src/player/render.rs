use super::{AudioClip, Beat, Filter};
use dawsu_audio::{LiveAudioSource, STRIP_HITSOUNDS, ScheduledSound, Shape};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

// The ordinary song strip fades away the first 5 ms after play/seek. Use the
// mixer's timeline input instead, so even a drum at sample zero is intact.
// Mixer splits blocks at loop boundaries and supplies the same clock as cues.
#[derive(Clone)]
pub(super) struct Song(pub Arc<AudioClip>, pub f32);
impl LiveAudioSource for Song {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _: u32, _: bool) {
        left.fill(0.);
        right.fill(0.);
    }
    fn process_timeline_block(&mut self, left: &mut [f32], right: &mut [f32], rate: u32, playing: bool, ms: f64, speed: f64) {
        if !playing || self.1 == 0. {
            return;
        }
        let clip = &self.0;
        let channels = clip.channels.max(1);
        let step = speed * clip.sample_rate as f64 / rate.max(1) as f64;
        let start = ms * clip.sample_rate as f64 / 1000.;
        let frames = clip.samples.len() / channels;
        for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
            let at = start + i as f64 * step;
            let frame = at as usize;
            if frame >= frames {
                break;
            }
            let sample = |side: usize| {
                let ch = side.min(channels - 1);
                let a = clip.samples[frame * channels + ch];
                let b = clip.samples[(frame + 1).min(frames - 1) * channels + ch];
                (a + (b - a) * at.fract() as f32) * self.1
            };
            *l = sample(0);
            *r = sample(1);
        }
    }
}

// Blend in device time, sampling both clips at the same sound time even
// when their sample rates differ. The worker retires the old clip off RT.
struct Crossfade {
    from: Song,
    to: Song,
    elapsed: usize,
    done: Arc<AtomicBool>,
}

pub(super) fn crossfade(from: Song, to: Song) -> (Box<dyn LiveAudioSource>, Arc<AtomicBool>) {
    let done = Arc::new(AtomicBool::new(false));
    (Box::new(Crossfade { from, to, elapsed: 0, done: done.clone() }), done)
}

impl LiveAudioSource for Crossfade {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], rate: u32, playing: bool) {
        self.to.process_block(left, right, rate, playing);
    }

    fn process_timeline_block(&mut self, left: &mut [f32], right: &mut [f32], rate: u32, playing: bool, ms: f64, speed: f64) {
        self.to.process_timeline_block(left, right, rate, playing, ms, speed);
        let length = (rate as usize / 200).max(1); // 5 ms
        if !playing || self.elapsed >= length {
            return;
        }
        let count = left.len().min(right.len()).min(length - self.elapsed);
        let mut offset = 0;
        while offset < count {
            let n = (count - offset).min(256);
            let mut l = [0.; 256];
            let mut r = [0.; 256];
            let time = ms + offset as f64 * speed * 1000. / rate.max(1) as f64;
            self.from.process_timeline_block(&mut l[..n], &mut r[..n], rate, true, time, speed);
            for i in 0..n {
                let t = (self.elapsed + offset + i) as f32 / length as f32;
                left[offset + i] = l[i] * (1. - t) + left[offset + i] * t;
                right[offset + i] = r[i] * (1. - t) + right[offset + i] * t;
            }
            offset += n;
        }
        self.elapsed += count;
        if self.elapsed == length {
            self.done.store(true, Ordering::Relaxed);
        }
    }
}

fn tick(hz: f32) -> Arc<AudioClip> {
    let samples = (0..960)
        .map(|i| {
            let t = i as f32 / 48000.;
            0.55 * (std::f32::consts::TAU * hz * t).cos() * (-280. * t).exp() * (1. - t * 50.)
        })
        .collect();
    Arc::new(AudioClip { samples, channels: 1, sample_rate: 48000 })
}
pub(super) fn clicks(beats: &[Beat], duration: f64, gain: f32, sides: [f32; 2]) -> Vec<ScheduledSound> {
    if gain == 0. || beats.is_empty() {
        return Vec::new();
    }
    let bar = tick(1760.);
    let beat = tick(1100.);
    beats
        .iter()
        .filter(|b| (0.0..duration).contains(&b.time_ms))
        .map(|b| ScheduledSound {
            at_ms: b.time_ms,
            end_ms: None,
            clip: if b.index == 0 { bar.clone() } else { beat.clone() },
            gain,
            strip_id: STRIP_HITSOUNDS,
            shape: Shape { sides, cut_ms: None },
        })
        .collect()
}

// One extra buffer at original rate, independent of playback speed. A
// forward/backward one-pole low pass has a symmetric impulse response.
// Subtract it from the input for the complementary high pass.
pub(super) fn filtered(clip: &Arc<AudioClip>, filter: Filter, cancel: &dyn Fn() -> bool) -> Result<Arc<AudioClip>, String> {
    if filter == Filter::All {
        return Ok(clip.clone());
    }
    let mut samples = Vec::new();
    let n = clip.samples.len();
    samples.try_reserve_exact(n).map_err(|_| "Not enough memory to filter this song.")?;
    let channels = clip.channels.max(1);
    let cutoff = if filter == Filter::Bass { 180. } else { 1600. };
    let k = 1. - (-std::f32::consts::TAU * cutoff / clip.sample_rate.max(1) as f32).exp();
    let mut state = vec![0.; channels];
    let step = |state: &mut [f32], i: usize, x: f32| {
        let y = &mut state[i % channels];
        *y += k * (x - *y);
        if !y.is_finite() {
            *y = 0.;
        }
        *y
    };
    for (i, &x) in clip.samples.iter().enumerate() {
        if i % 32768 == 0 && cancel() {
            return Err("Filter cancelled.".into());
        }
        samples.push(step(&mut state, i, x));
    }
    // Continue the forward decay beyond the right edge, analytically.
    // The first backward value is y_last/(2-k) with zero padding.
    for y in &mut state {
        *y *= (1. - k) / (2. - k);
    }
    for i in (0..n).rev() {
        if i % 32768 == 0 && cancel() {
            return Err("Filter cancelled.".into());
        }
        let low = step(&mut state, i, samples[i]);
        let x = if filter == Filter::Bass { low } else { clip.samples[i] - low };
        samples[i] = if x.is_finite() { x } else { 0. };
    }
    Ok(Arc::new(AudioClip { samples, channels, sample_rate: clip.sample_rate }))
}
