use super::*;
use std::collections::VecDeque;

/// Restarts itself when it gets one of these blocks. It then plays nothing for `away`, and
/// comes back with 100 samples more delay and nothing in it. After that it is silent for the
/// time it `loads`, and does not say so.
#[derive(Default)]
struct Restarting {
    blocks: Vec<usize>,
    away: Duration,
    loads: Duration,
    /// How long its fourth block takes.
    slow: Duration,
    block: usize,
    back_at: Option<Instant>,
    loaded_at: Option<Instant>,
    delay: VecDeque<f32>,
}

impl SampleFxProcessor for Restarting {
    fn latency_samples(&self) -> u32 {
        self.delay.len() as u32
    }
    fn take_restart_flags(&mut self) -> u32 {
        0
    }
    fn is_restarting(&self) -> bool {
        self.back_at.is_some()
    }
    fn set_timeout_override_ms(&mut self, _: Option<u32>) {}
    fn process_audio_block(&mut self, _: f64, _: Option<&ShmProcessContext>, in_l: &[f32], _: &[f32], out_l: &mut [f32], out_r: &mut [f32], _: bool) -> bool {
        if self.back_at.is_none() {
            self.block += 1;
            if self.block == 4 {
                std::thread::sleep(self.slow);
            }
            self.back_at = self.blocks.contains(&self.block).then(|| Instant::now() + self.away);
        }
        if let Some(back_at) = self.back_at {
            if Instant::now() < back_at {
                out_l.fill(0.0);
                out_r.fill(0.0);
                return false;
            }
            self.back_at = None;
            self.loaded_at = Some(Instant::now() + self.loads);
            self.delay = VecDeque::from(vec![0.0; self.delay.len() + 100]);
        }
        let volume = if self.loaded_at.is_some_and(|at| Instant::now() < at) { 0.0 } else { 1.0 };
        for ((l, r), input) in out_l.iter_mut().zip(out_r).zip(in_l) {
            self.delay.push_back(*input * volume);
            *l = self.delay.pop_front().unwrap();
            *r = *l;
        }
        true
    }
}

fn sound() -> AudioClip {
    AudioClip { samples: (0..3000).map(|i| 0.8 - i as f32 / 5000.0).collect(), channels: 1, sample_rate: 44_100 }
}

/// The left side of the sound after an effect that restarts itself, and what went wrong.
fn run(effect: Restarting) -> (Vec<f32>, Option<String>) {
    let slot = ActiveVstJobSlot { slot_id: "fx".into(), name: "Drive".into(), wet_dry: 1.0, processor: Arc::new(Mutex::new(Box::new(effect))) };
    let (clip, mut reports) = process_clip_through_vst3_chain(sound(), &[slot], &AtomicBool::new(false)).unwrap();
    (clip.samples.iter().step_by(2).copied().collect(), reports.remove(0).error)
}

#[test]
fn a_sound_stays_whole_when_the_effect_restarts_itself() {
    let away = Duration::from_millis(20);
    let effects = [
        // With the first block, as after it got its settings. In the sound, once and twice.
        Restarting { blocks: vec![1], away, ..Default::default() },
        Restarting { blocks: vec![2], away, ..Default::default() },
        Restarting { blocks: vec![5], away, ..Default::default() },
        Restarting { blocks: vec![5, 30], away, ..Default::default() },
        // Back at once, so that only its delay changes, and then it loads a part.
        Restarting { blocks: vec![5], loads: WARM_UP / 2, ..Default::default() },
        // Late in a sound that takes long.
        Restarting { blocks: vec![5], away, slow: MAX_RESTART, ..Default::default() },
    ];
    for (i, effect) in effects.into_iter().enumerate() {
        let (heard, error) = run(effect);
        assert_eq!(error, None, "effect {i}");
        assert!(heard == sound().samples, "effect {i}: {} samples, the first {:?}", heard.len(), &heard[..3]);
    }

    // An effect that does not stop restarting is named, and the sound stays as it was without it.
    let often: Vec<usize> = (1..100).map(|i| i * 5).collect();
    for (blocks, away) in [(vec![1], Duration::from_secs(60)), (often, Duration::from_millis(1))] {
        let (heard, error) = run(Restarting { blocks, away, ..Default::default() });
        assert!(error.as_ref().is_some_and(|error| error.starts_with("Drive restarted itself")), "{error:?}");
        assert!(heard == sound().samples);
    }
}
