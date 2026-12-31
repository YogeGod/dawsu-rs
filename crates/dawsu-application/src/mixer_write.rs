//! The Mixer's "Write into sounds…": osu! plays the map's sound files without the Mixer, so this
//! makes new versions of them with each lane's fader volume and effects in them. A worker renders
//! them with its own copies of the effects; the map changes only in
//! [`Application::write_mixer_sounds`], as one undo step. A new version is a new file, and the
//! Mixer keeps volume and effects per file: the lane starts again with a full fader and no
//! effects, and Undo brings the old sound back with both.

use crate::effect_copies::{EffectCopies, LoadEffect};
use crate::lane_edit::StagedSample;
use crate::mixer_fx::{FxSlotConfig, lane_strip};
use crate::sample_checks::{encode_pcm16_wav, silent_wav_44};
use crate::sample_editor_vst_chain::SILENT;
use crate::{Application, SampleIdentity};
use dawsu_audio::AudioClip;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

const UNDO_LABEL: &str = "Write Mixer into sounds";
/// The loudest a 16-bit file can hold, just under full scale.
const LOUDEST: f32 = 0.999;

/// One sound that the Mixer changes.
pub struct MixerWriteSound {
    /// Its lane's row in the scene.
    pub row: usize,
    pub label: String,
    /// The lane's fader; 1.0 leaves the sound as it is.
    pub volume: f32,
    /// The names of the lane's effects that are on.
    pub effects: Vec<String>,
    pub state: MixerWriteState,
    lane: SampleIdentity,
    original: Arc<AudioClip>,
    written: Option<StagedSample>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MixerWriteState {
    Waiting,
    /// Above 0, `lowered_db` is how much quieter the file is, because it was too loud for a file.
    Ready {
        lowered_db: f32,
    },
    Failed(String),
}

struct Rendered {
    sample: StagedSample,
    lowered_db: f32,
}

/// The sounds being rendered for the open window. Dropping it stops the worker.
pub(crate) struct MixerWrite {
    map: PathBuf,
    generation: u64,
    sounds: Vec<MixerWriteSound>,
    results: mpsc::Receiver<(usize, Result<Rendered, String>)>,
    cancel: Arc<AtomicBool>,
}

impl Drop for MixerWrite {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

fn loudest(clip: &AudioClip) -> f32 {
    clip.samples.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
}

/// `clip` through the `effects`. Now and then an effect loads wrong and stays silent. So when one
/// gives no sound, the effects are loaded once more.
fn through_effects(clip: AudioClip, effects: &[FxSlotConfig], copies: &mut EffectCopies, cancel: &AtomicBool) -> Result<AudioClip, String> {
    let mut silent = "";
    for _ in 0..2 {
        let (heard, reports) = copies.run(clip.clone(), effects, cancel).ok_or("Stopped.")?;
        if let Some(error) = reports.iter().find_map(|report| report.error.clone()) {
            return Err(error);
        }
        let Some(effect) = effects.iter().find(|effect| reports.iter().any(|report| report.silent && report.slot_id == effect.slot_id)) else {
            return Ok(heard);
        };
        silent = &effect.name;
        copies.unload();
    }
    Err(format!("{silent} makes this sound silent."))
}

/// `clip` as the Mixer plays it: at the fader's `volume`, then through the `effects`.
fn render(clip: &AudioClip, volume: f32, effects: &[FxSlotConfig], copies: &mut EffectCopies, cancel: &AtomicBool) -> Result<Rendered, String> {
    let mut clip = clip.clone();
    for sample in &mut clip.samples {
        *sample = if sample.is_finite() { *sample * volume } else { 0.0 };
    }
    let mut clip = through_effects(clip, effects, copies, cancel)?;
    let peak = loudest(&clip);
    if peak < SILENT {
        let bytes = silent_wav_44(clip.sample_rate, clip.channels);
        clip.samples.clear();
        return Ok(Rendered { sample: StagedSample { ext: "wav".into(), bytes, clip: Arc::new(clip) }, lowered_db: 0.0 });
    }
    let fit = if peak > 1.0 { LOUDEST / peak } else { 1.0 };
    for sample in &mut clip.samples {
        *sample *= fit;
    }
    let bytes = encode_pcm16_wav(&clip.samples, clip.sample_rate, clip.channels)?;
    Ok(Rendered { sample: StagedSample { ext: "wav".into(), bytes, clip: Arc::new(clip) }, lowered_db: -20.0 * fit.log10() })
}

impl Application {
    /// The lanes with hits whose fader or effects change their sound, with those effects. A lane
    /// the drum instrument plays is left out: its sound file is not heard.
    fn sounds_the_mixer_changes(&mut self) -> Result<Vec<(MixerWriteSound, Vec<FxSlotConfig>)>, String> {
        let document = self.document().ok_or("Open a difficulty first.")?;
        let hits = document.composer.hitsounds();
        let played: BTreeSet<&SampleIdentity> = hits.moments().iter().flat_map(|moment| moment.hits()).collect();
        let instrument = self.drum_vst().filter(|_| self.drum_vst_plays_routed_hits());
        let by_instrument = |lane: &SampleIdentity| {
            let plays_as = hits.lane(lane).map(|lane| lane.plays_as());
            instrument.is_some_and(|vst| [Some(lane), plays_as.as_ref()].into_iter().flatten().any(|lane| vst.routed_note_for(lane).is_some()))
        };
        let lanes: Vec<_> = document
            .composer
            .lanes
            .iter()
            .enumerate()
            .filter(|(_, lane)| played.contains(lane) && !crate::sound_groups::is_slider_identity(lane) && !by_instrument(lane))
            .filter_map(|(row, lane)| {
                let label = crate::lane_edit::lane_label(document, lane);
                Some((row, lane.clone(), hits.lane(lane)?.plays_as(), label))
            })
            .collect();
        let mut sounds = Vec::new();
        for (row, lane, plays_as, label) in lanes {
            let volume = self.lane_gain(&plays_as);
            let effects = self.plugins.mixer_fx.effects_that_are_on(&mut self.plugins.vst3, &lane_strip(&plays_as));
            if (volume - 1.0).abs() < 1e-3 && effects.is_empty() {
                continue;
            }
            let Some(original) = self.lane_clip(&lane) else { continue };
            let names = effects.iter().map(|effect| effect.name.clone()).collect();
            let state = MixerWriteState::Waiting;
            sounds.push((MixerWriteSound { row, label, volume, effects: names, state, lane, original, written: None }, effects));
        }
        Ok(sounds)
    }

    /// Starts rendering every sound that the Mixer changes; [`Self::mixer_write`] lists them.
    pub fn start_mixer_write(&mut self) -> Result<(), String> {
        self.ensure_no_effect_loads()?;
        let sounds = self.sounds_the_mixer_changes()?;
        let load = self.effect_loader();
        self.start_mixer_write_with(sounds, load)
    }

    fn start_mixer_write_with(&mut self, sounds: Vec<(MixerWriteSound, Vec<FxSlotConfig>)>, load: LoadEffect) -> Result<(), String> {
        self.plugins.mixer_write = None;
        if sounds.is_empty() {
            return Err("The Mixer changes no sound yet. Move a lane's fader or add an effect to a lane first.".into());
        }
        let document = self.document().ok_or("Open a difficulty first.")?;
        let (map, generation) = (document.path.clone(), self.document_generation());
        let (send, results) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        let work: Vec<_> = sounds.iter().map(|(sound, effects)| (Arc::clone(&sound.original), sound.volume, effects.clone())).collect();
        std::thread::Builder::new()
            .name("dawsu-mixer-write".into())
            .spawn(move || {
                let mut copies = EffectCopies::new(load);
                for (i, (clip, volume, effects)) in work.into_iter().enumerate() {
                    if stop.load(Ordering::Acquire) || send.send((i, render(&clip, volume, &effects, &mut copies, &stop))).is_err() {
                        return;
                    }
                }
            })
            .map_err(|e| format!("Could not start rendering: {e}"))?;
        let sounds = sounds.into_iter().map(|(sound, _)| sound).collect();
        self.plugins.mixer_write = Some(MixerWrite { map, generation, sounds, results, cancel });
        self.bump_view_revision();
        Ok(())
    }

    /// The sounds of the running "Write into sounds…", or `None` when it is not open.
    pub fn mixer_write(&self) -> Option<&[MixerWriteSound]> {
        self.plugins.mixer_write.as_ref().map(|write| write.sounds.as_slice())
    }

    pub fn cancel_mixer_write(&mut self) {
        self.plugins.mixer_write = None;
    }

    pub(crate) fn poll_mixer_write(&mut self) {
        let Some(write) = &mut self.plugins.mixer_write else { return };
        let mut changed = false;
        loop {
            match write.results.try_recv() {
                Ok((i, Ok(rendered))) => {
                    write.sounds[i].state = MixerWriteState::Ready { lowered_db: rendered.lowered_db };
                    write.sounds[i].written = Some(rendered.sample);
                }
                Ok((i, Err(why))) => write.sounds[i].state = MixerWriteState::Failed(why),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    for sound in write.sounds.iter_mut().filter(|sound| sound.state == MixerWriteState::Waiting) {
                        sound.state = MixerWriteState::Failed("Rendering stopped unexpectedly.".into());
                        changed = true;
                    }
                    break;
                }
            }
            changed = true;
        }
        if changed {
            self.bump_view_revision();
        }
    }

    /// Plays sound `i` of the list as osu! plays it now, or its `written` version.
    pub fn listen_mixer_write(&self, i: usize, written: bool) {
        let Some(sound) = self.mixer_write().and_then(|sounds| sounds.get(i)) else { return };
        let clip = if written { sound.written.as_ref().map(|sample| &sample.clip) } else { Some(&sound.original) };
        if let (Some(audio), Some(clip)) = (&self.playback.audio, clip) {
            audio.audition(Arc::clone(clip), 1.0);
        }
    }

    /// Puts the new versions of the `picked` sounds of the list into the map, as one undo step.
    /// Returns how many went in.
    pub fn write_mixer_sounds(&mut self, picked: &[usize]) -> Result<usize, String> {
        if self.is_busy() || self.is_stroke_open() {
            return Err("Finish the current operation before writing sounds.".into());
        }
        self.ensure_no_effect_loads()?;
        let current = self.document().map(|document| (document.path.clone(), self.document_generation()));
        let write = self.plugins.mixer_write.as_ref().ok_or("Open \"Write into sounds…\" again.")?;
        if current != Some((write.map.clone(), write.generation)) {
            self.plugins.mixer_write = None;
            return Err("The open difficulty changed. Open \"Write into sounds…\" again.".into());
        }
        let ready: Vec<(SampleIdentity, StagedSample)> =
            picked.iter().filter_map(|&i| write.sounds.get(i)).filter_map(|sound| Some((sound.lane.clone(), sound.written.clone()?))).collect();
        self.plugins.mixer_write = None;
        let slot = self.active_lane_slot();
        self.doc_session.document.as_mut().expect("checked above").composer.history.begin(UNDO_LABEL);
        let (mut written, mut problem) = (0, None);
        let edited = self.sample_editor_target_lane().cloned();
        let mut edited_now = None;
        for (lane, sample) in ready {
            let row = self.document().and_then(|document| document.composer.lanes.iter().position(|other| *other == lane));
            let old = self.lane_plays(&lane);
            let new = row.ok_or_else(|| "A lane is no longer in the map.".to_owned()).and_then(|row| self.replace_lane_with_new_version(row, sample, None));
            if edited.as_ref() == Some(&lane) {
                edited_now = new.as_ref().ok().cloned();
            }
            match new.and_then(|new| self.keep_effects_that_are_off(&old, &new)) {
                Ok(()) => written += 1,
                Err(why) => _ = problem.get_or_insert(why),
            }
        }
        if let Some(document) = self.doc_session.document.as_mut()
            && document.composer.history.is_transaction_open()
        {
            document.composer.history.commit();
        }
        self.restore_active_lane(slot);
        // An open Sample Editor goes on from the new sound of its lane.
        if let Some(lane) = edited_now {
            let row = self.document().and_then(|document| document.composer.lanes.iter().position(|other| *other == lane));
            if row.is_none_or(|row| self.open_sample_editor_for_lane(row).is_err()) {
                self.close_sample_editor();
            }
        }
        self.sync_audio();
        self.refresh_recovery_edit();
        self.shell.status = format!("Wrote the Mixer into {written} {}. Ctrl+Z brings the old ones back.", if written == 1 { "sound" } else { "sounds" });
        self.bump_view_revision();
        problem.map_or(Ok(written), Err)
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/mixer_write.rs"]
pub(crate) mod tests;
