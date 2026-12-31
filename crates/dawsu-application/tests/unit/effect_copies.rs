use super::*;
use crate::sample_editor_vst_chain::WARM_UP;
use dawsu_audio_instruments::host::ShmProcessContext;
use std::time::Instant;

/// Loads its cabinet in the background: it is silent until then, and does not say so. Its
/// first block stops the run.
struct Cabinet {
    ready_at: Instant,
    stop: Arc<AtomicBool>,
}

impl SampleFxProcessor for Cabinet {
    fn latency_samples(&self) -> u32 {
        0
    }
    fn take_restart_flags(&mut self) -> u32 {
        0
    }
    fn set_timeout_override_ms(&mut self, _: Option<u32>) {}
    fn process_audio_block(
        &mut self,
        _: f64,
        _: Option<&ShmProcessContext>,
        in_l: &[f32],
        in_r: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
        _: bool,
    ) -> bool {
        self.stop.store(true, Ordering::Release);
        let volume = if Instant::now() < self.ready_at { 0.0 } else { 1.0 };
        for (out, input) in [(out_l, in_l), (out_r, in_r)] {
            for (o, i) in out.iter_mut().zip(input) {
                *o = i * volume;
            }
        }
        true
    }
}

#[test]
fn an_effect_gets_time_to_load_before_its_first_sound_also_after_a_stopped_run() {
    let effects: [FxSlotConfig; 1] = [serde_json::from_value(serde_json::json!({ "slot_id": "fx-1", "plugin_path": "cab.vst3", "name": "Cab" })).unwrap()];
    let clip = AudioClip { samples: vec![0.5; 2000], channels: 1, sample_rate: 44_100 };
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::clone(&stop);
    let mut copies = EffectCopies::new(Box::new(move |_, _| {
        let cabinet = Cabinet { ready_at: Instant::now() + WARM_UP / 2, stop: Arc::clone(&stopped) };
        Ok((Box::new(cabinet) as Box<dyn SampleFxProcessor>, None))
    }));
    assert!(copies.run(clip.clone(), &effects, &stop).is_none(), "stopped while it still loads");
    let (heard, reports) = copies.run(clip, &effects, &AtomicBool::new(false)).unwrap();
    assert!(reports[0].error.is_none());
    assert!(heard.samples.iter().all(|s| *s == 0.5), "the sound starts with {:?}", &heard.samples[..4]);
}
