//! Copies of the Mixer's effects for a worker that renders sounds: the Mixer's own ones belong to
//! the live playback. A copy stays loaded between renders, because loading a plug-in is slow.

use crate::Application;
use crate::mixer_fx::{FxSlotConfig, SpawnEffectParams, spawn_effect_session};
use crate::sample_editor_vst_chain::{ActiveVstJobSlot, SampleFxProcessor, ShmSampleFxProcessor, VstSlotRunReport, process_clip_through_vst3_chain, warm_up};
use dawsu_audio::AudioClip;
use dawsu_audio_instruments::HostSession;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// An effect's own copy, and the plug-in program that runs it.
pub(crate) type LoadedEffect = (Box<dyn SampleFxProcessor>, Option<HostSession>);
/// Loads an effect with its settings for sounds of a sample rate.
pub(crate) type LoadEffect = Box<dyn FnMut(&FxSlotConfig, u32) -> Result<LoadedEffect, String> + Send>;

struct EffectCopy {
    effect: FxSlotConfig,
    sample_rate: u32,
    /// Whether it was just loaded, or got other settings, and had no time to get ready yet.
    fresh: bool,
    /// Why it did not load, or what runs it.
    slot: Result<ActiveVstJobSlot, String>,
    program: Option<HostSession>,
}

pub(crate) struct EffectCopies {
    load: LoadEffect,
    copies: Vec<EffectCopy>,
}

impl EffectCopies {
    pub(crate) fn new(load: LoadEffect) -> Self {
        Self { load, copies: Vec::new() }
    }

    /// Closes every copy, so the next run loads them anew.
    pub(crate) fn unload(&mut self) {
        self.copies.clear();
    }

    /// Lets the next run try the effects again that did not load.
    pub(crate) fn retry(&mut self) {
        self.copies.retain(|copy| copy.slot.is_ok());
    }

    /// `clip` through `effects`, in order, and what went wrong in them; `None` once `cancel` is
    /// set. Loads the copies that are missing and closes those that `effects` no longer has.
    pub(crate) fn run(&mut self, clip: AudioClip, effects: &[FxSlotConfig], cancel: &AtomicBool) -> Option<(AudioClip, Vec<VstSlotRunReport>)> {
        let mut before = std::mem::take(&mut self.copies);
        for effect in effects {
            if cancel.load(Ordering::Acquire) {
                self.copies.append(&mut before);
                return None;
            }
            let kept = before.iter().position(|copy| copy.effect.slot_id == effect.slot_id).map(|i| before.swap_remove(i));
            let copy = kept.and_then(|copy| set_like(copy, effect, clip.sample_rate)).unwrap_or_else(|| self.load_copy(effect, clip.sample_rate));
            self.copies.push(copy);
        }
        drop(before);
        let fresh: Vec<_> = self.copies.iter().filter(|copy| copy.fresh).filter_map(|copy| copy.slot.as_ref().ok().cloned()).collect();
        warm_up(&fresh, clip.sample_rate, cancel)?;
        self.copies.iter_mut().for_each(|copy| copy.fresh = false);
        let slots: Vec<_> = self.copies.iter().filter_map(|copy| copy.slot.as_ref().ok().cloned()).collect();
        let (clip, mut reports) = process_clip_through_vst3_chain(clip, &slots, cancel)?;
        reports.extend(self.copies.iter().filter_map(|copy| {
            let error = copy.slot.as_ref().err().cloned()?;
            Some(VstSlotRunReport { slot_id: copy.effect.slot_id.clone(), error: Some(error), silent: false, latency_samples: 0 })
        }));
        Some((clip, reports))
    }

    fn load_copy(&mut self, effect: &FxSlotConfig, sample_rate: u32) -> EffectCopy {
        let (slot, program) = match (self.load)(effect, sample_rate) {
            Ok((processor, program)) => {
                let processor = Arc::new(Mutex::new(processor));
                (Ok(ActiveVstJobSlot { slot_id: effect.slot_id.clone(), name: effect.name.clone(), wet_dry: effect.wet_dry, processor }), program)
            }
            Err(why) => (Err(format!("{} could not be loaded: {why}", effect.name)), None),
        };
        EffectCopy { effect: effect.clone(), sample_rate, fresh: true, slot, program }
    }
}

/// `copy` with the settings of `effect`, or `None` when it has to be loaded again.
fn set_like(mut copy: EffectCopy, effect: &FxSlotConfig, sample_rate: u32) -> Option<EffectCopy> {
    let same_plugin = (&copy.effect.plugin_path, &copy.effect.plugin_uid) == (&effect.plugin_path, &effect.plugin_uid);
    if !same_plugin || copy.sample_rate != sample_rate || copy.program.as_mut().is_some_and(HostSession::is_crashed) {
        return None;
    }
    if copy.effect.active_state() != effect.active_state() {
        copy.program.as_mut()?.set_state(effect.active_state()?).ok()?;
        copy.fresh = true;
    }
    if let Ok(slot) = &mut copy.slot {
        slot.wet_dry = effect.wet_dry;
    }
    copy.effect = effect.clone();
    Some(copy)
}

impl Application {
    /// Loads effects into plug-in programs of their own.
    pub(crate) fn effect_loader(&mut self) -> LoadEffect {
        let host = self.plugins.vst3.host_executable().map_err(|e| e.to_string());
        let warnings = self.plugins.vst3.warnings().clone();
        let memory = self.plugins.vst3.next_shm_name();
        let mut loads = 0;
        Box::new(move |effect, sample_rate_hz| {
            loads += 1;
            let (mut program, _) = spawn_effect_session(SpawnEffectParams {
                host_executable: host.clone()?,
                shm_name: format!("{memory}_{loads}"),
                parent_pid: std::process::id(),
                plugin_path: PathBuf::from(&effect.plugin_path),
                plugin_uid: effect.plugin_uid.clone(),
                sample_rate_hz,
                active_state: effect.active_state().map(str::to_owned),
                bypassed: false,
                warnings: warnings.clone(),
            })?;
            let audio = program.take_shm().ok_or("it has no audio channel")?;
            Ok((Box::new(ShmSampleFxProcessor(audio)) as Box<dyn SampleFxProcessor>, Some(program)))
        })
    }
}

#[cfg(test)]
mod tests {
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
}
