//! A lane has one list of effects, its Mixer strip, which the Sample Editor shows and changes too.
//! The Mixer plays the lane through it. The editor's preview and bounces run through copies of the
//! effects on a worker. Writing them into the sound gives the lane a new sound, and with that a
//! new strip: the effects that are on stay behind with the old sound, for Undo.

use crate::effect_copies::EffectCopies;
use crate::mixer_fx::{FxSlotConfig, MixerFxSnapshot, lane_strip};
use crate::sample_editor_vst::SampleEditorFxSlotView;
use crate::sample_editor_vst_chain::{ActiveVstJobSlot, VstSlotRunReport, process_clip_through_vst3_chain};
use crate::{Application, SampleIdentity};
use dawsu_audio::AudioClip;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// The effects that a render runs the sound through.
pub(crate) enum JobEffects {
    /// Those of a file, which only the Sample Editor has.
    Own(Vec<ActiveVstJobSlot>),
    /// Copies of the Mixer's `effects` of a lane. `retry` loads the ones again that failed.
    Lane { copies: Arc<Mutex<EffectCopies>>, effects: Vec<FxSlotConfig>, retry: bool },
}

impl JobEffects {
    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Self::Own(slots) => slots.is_empty(),
            Self::Lane { effects, .. } => effects.is_empty(),
        }
    }

    /// `clip` through the effects, and what went wrong in them; `None` once `cancel` is set.
    pub(crate) fn run(&self, clip: AudioClip, cancel: &AtomicBool) -> Option<(AudioClip, Vec<VstSlotRunReport>)> {
        match self {
            Self::Own(slots) => process_clip_through_vst3_chain(clip, slots, cancel),
            Self::Lane { copies, effects, retry } => {
                let mut copies = copies.lock().unwrap_or_else(|e| e.into_inner());
                if *retry {
                    copies.retry();
                }
                copies.run(clip, effects, cancel)
            }
        }
    }

    /// The first problem that a bounce may not write into a lane's sound.
    pub(crate) fn problem(&self, reports: &[VstSlotRunReport]) -> Option<String> {
        let first = reports.iter().find_map(|report| report.error.as_ref())?;
        matches!(self, Self::Lane { .. }).then(|| format!("Nothing was written: {first}"))
    }
}

impl Application {
    /// The sound that `lane` plays, which names its fader and its Mixer strip.
    pub(crate) fn lane_plays(&self, lane: &SampleIdentity) -> SampleIdentity {
        self.document().and_then(|document| document.composer.hitsounds().lane(lane)).map_or_else(|| lane.clone(), |lane| lane.plays_as())
    }

    /// The Mixer strip of the lane in the Sample Editor. `None` for a file or a kit sound.
    pub(crate) fn sample_editor_strip(&self) -> Option<String> {
        self.sample_editor_target_lane().map(|lane| lane_strip(&self.lane_plays(lane)))
    }

    /// The effects of `strip` as the Sample Editor lists them.
    pub(crate) fn lane_effect_views(&self, strip: &str) -> Vec<SampleEditorFxSlotView> {
        let errors = &self.editor_view.sample_editor.vst.lane_errors;
        let views = self.plugins.mixer_fx.strip_views(&self.plugins.vst3, strip).into_iter();
        views
            .map(|view| SampleEditorFxSlotView {
                error: errors.iter().find(|(slot_id, _)| *slot_id == view.slot_id).map(|(_, error)| error.clone()).or(view.unavailable_reason),
                slot_id: view.slot_id,
                plugin_path: view.plugin_path,
                plugin_uid: view.plugin_uid,
                name: view.name,
                bypassed: view.bypassed,
                wet_dry: view.wet_dry,
                editor_open: view.editor_open,
                alive: view.alive,
                latency_samples: view.latency_samples,
            })
            .collect()
    }

    /// Whether a bounce now would run the sound through an effect.
    pub(crate) fn sample_editor_effects_are_on(&self) -> bool {
        match self.sample_editor_strip() {
            Some(strip) => self.lane_effect_views(&strip).iter().any(|slot| !slot.bypassed),
            None => self.editor_view.sample_editor.vst.has_active_slots(),
        }
    }

    /// The effects for the next render.
    pub(crate) fn sample_editor_job_effects(&mut self) -> JobEffects {
        let Some(strip) = self.sample_editor_strip() else {
            return JobEffects::Own(self.editor_view.sample_editor.vst.active_job_slots());
        };
        let effects = self.plugins.mixer_fx.effects_that_are_on(&mut self.plugins.vst3, &strip);
        let copies = match &self.editor_view.sample_editor.vst.lane_copies {
            Some(copies) => Arc::clone(copies),
            None => Arc::new(Mutex::new(EffectCopies::new(self.effect_loader()))),
        };
        let rendered = self.plugins.mixer_fx.session().strips.get(&strip).cloned().unwrap_or_default();
        let vst = &mut self.editor_view.sample_editor.vst;
        vst.lane_copies = Some(Arc::clone(&copies));
        vst.lane_rendered = rendered;
        JobEffects::Lane { copies, effects, retry: std::mem::take(&mut vst.lane_retry) }
    }

    /// Notices a change of the lane's effects, made here or in the Mixer, and renders the preview
    /// with it.
    pub(crate) fn check_lane_effects(&mut self) {
        let Some(strip) = self.sample_editor_strip() else { return };
        if let Some(Err(why)) = self.take_mixer_fx_job_result() {
            self.editor_view.sample_editor.error = Some(why);
            self.editor_view.sample_editor.bump();
        }
        let seen = Some((self.mixer_fx_revision(), strip));
        if self.editor_view.sample_editor.vst.lane_seen == seen {
            return;
        }
        let effects = seen.as_ref().and_then(|(_, strip)| self.plugins.mixer_fx.session().strips.get(strip)).map_or(&[][..], Vec::as_slice);
        let changed = effects != self.editor_view.sample_editor.vst.lane_rendered;
        self.editor_view.sample_editor.vst.lane_seen = seen;
        self.editor_view.sample_editor.vst.pending_silent_bounce = None;
        self.editor_view.sample_editor.bump();
        if changed {
            self.schedule_sample_editor_render();
        }
    }

    /// Shows what went wrong in a change of the lane's effects.
    pub(crate) fn lane_effects_changed(&mut self, result: Result<MixerFxSnapshot, String>) {
        self.editor_view.sample_editor.error = result.err();
        self.editor_view.sample_editor.bump();
    }

    /// Gives the strip of the `new` sound the effects of `old` that are off: they are not in it.
    pub(crate) fn keep_effects_that_are_off(&mut self, old: &SampleIdentity, new: &SampleIdentity) -> Result<(), String> {
        let (old, new) = (lane_strip(old), lane_strip(&self.lane_plays(new)));
        if old == new {
            return Ok(());
        }
        let off = self.plugins.mixer_fx.session().strips.get(&old).into_iter().flatten().filter(|slot| slot.bypassed);
        let off: Vec<_> = off.map(|slot| slot.slot_id.clone()).collect();
        if !off.is_empty() {
            self.copy_mixer_fx(&old, &off, &new)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/sample_editor_lane_fx.rs"]
mod tests;
