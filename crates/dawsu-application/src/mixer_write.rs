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
                let label = crate::lane_edit::lane_label(document, hits.lane_slot(lane).unwrap_or(lane));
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
mod tests {
    use super::*;
    use crate::sample_editor_vst_chain::SampleFxProcessor;
    use dawsu_audio_instruments::host::ShmProcessContext;
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    /// An effect that changes the volume. Doubled, a loud sound no longer fits in a file.
    struct Louder(f32);

    impl SampleFxProcessor for Louder {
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
            for (out, input) in [(out_l, in_l), (out_r, in_r)] {
                for (o, i) in out.iter_mut().zip(input) {
                    *o = i * self.0;
                }
            }
            true
        }
    }

    fn effect() -> FxSlotConfig {
        serde_json::from_value(serde_json::json!({ "slot_id": "fx-1", "plugin_path": "double.vst3", "name": "Double" })).unwrap()
    }

    /// A map whose kick and clap play the mapset's own files, both at half of full scale.
    fn open(name: &str) -> (Scratch, Application) {
        let scratch = Scratch::new(name);
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let samples: Vec<f32> = (0..4410).map(|i| if i % 100 < 50 { 0.5 } else { -0.5 }).collect();
        for file in ["normal-hitnormal2.wav", "normal-hitclap2.wav"] {
            std::fs::write(folder.join(file), encode_pcm16_wav(&samples, 44_100, 1).unwrap()).unwrap();
        }
        let map = folder.join("Test - Mixer (Me) [Hard].osu");
        std::fs::write(
            &map,
            "osu file format v14\n\n[General]\nMode: 0\n\n[TimingPoints]\n0,500,4,1,2,100,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n",
        )
        .unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map);
        wait(&mut app, |app| app.document().is_some() && !app.is_busy());
        (scratch, app)
    }

    fn wait(app: &mut Application, done: impl Fn(&Application) -> bool) {
        let start = Instant::now();
        while !done(app) {
            assert!(start.elapsed() < Duration::from_secs(10), "{:?}", app.error());
            app.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn rendered(app: &Application) -> bool {
        app.mixer_write().unwrap().iter().all(|sound| sound.state != MixerWriteState::Waiting)
    }

    /// The loudest sample of the sound that the lane of slot `name` plays, times its fader.
    fn heard(app: &Application, name: &str) -> f32 {
        let hits = app.document().unwrap().composer.hitsounds();
        let lane = hits.lanes().iter().find(|lane| {
            let slot = hits.lane_slot(&lane.identity).unwrap_or(&lane.identity);
            crate::lane_name(slot) == name && hits.moments().iter().any(|moment| moment.has_hit(&lane.identity))
        });
        let lane = lane.unwrap_or_else(|| panic!("a lane with hits for {name}"));
        let peak = app.lane_clip(&lane.identity).unwrap().samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
        peak * app.lane_gain(&lane.plays_as())
    }

    #[test]
    fn the_faders_go_into_the_sounds_and_one_undo_brings_both_back() {
        let (_scratch, mut app) = open("mixer-write-fader");
        assert!(app.start_mixer_write().unwrap_err().contains("changes no sound"), "a full fader changes nothing");
        let kick = SampleIdentity::File("normal-hitnormal2.wav".into());
        app.set_lane_gain(kick, 0.5);
        app.start_mixer_write().unwrap();
        wait(&mut app, rendered);
        let sounds = app.mixer_write().unwrap();
        assert_eq!(
            sounds.iter().map(|s| (s.volume, s.state.clone())).collect::<Vec<_>>(),
            [(0.5, MixerWriteState::Ready { lowered_db: 0.0 })],
            "only the kick"
        );

        assert_eq!(app.write_mixer_sounds(&[0]), Ok(1));
        let peak = |app: &Application| {
            let hits = app.document().unwrap().composer.hitsounds();
            let lane = hits.lanes().iter().find(|l| hits.lane_slot(&l.identity).is_some_and(|slot| crate::lane_name(slot) == "normal-hitnormal2")).unwrap();
            (app.lane_clip(&lane.identity).unwrap().samples[0].abs(), app.lane_gain(&lane.plays_as()))
        };
        let (file, fader) = peak(&app);
        assert!((file - 0.25).abs() < 0.001 && fader == 1.0, "the file is quieter and the fader is full again: {file} {fader}");
        assert!(app.document().unwrap().composer.history.steps().ends_with(&[UNDO_LABEL]), "one undo step");
        assert!((heard(&app, "normal-hitnormal2") - 0.25).abs() < 0.001, "dawsu! sounds the same as before");

        app.command("undo");
        assert_eq!(app.lane_gain(&SampleIdentity::File("normal-hitnormal2.wav".into())), 0.5);
        assert!((heard(&app, "normal-hitnormal2") - 0.25).abs() < 0.001, "the old sound at the old fader");
        assert!((heard(&app, "normal-hitclap2") - 0.5).abs() < 0.001, "the clap never changed");
    }

    /// After Save and reopening, the first new version plays in the place of the old sound. The
    /// next one takes over: the first must not turn up as an empty lane, nor keep its fader.
    #[test]
    fn a_second_write_after_reopening_leaves_nothing_of_the_first() {
        let (_scratch, mut app) = open("mixer-write-twice");
        let map = app.document().unwrap().path.clone();
        let shown = |app: &Application| {
            let document = app.document().unwrap();
            let used = |lane: &SampleIdentity| document.composer.hitsounds().moments().iter().any(|moment| moment.has_hit(lane));
            let (rows, slots) = crate::presentation::lane_header_rows(document, &used);
            rows.iter().map(|row| crate::lane_name(slots.get(row).copied().unwrap_or(&document.composer.lanes[*row]))).collect::<Vec<_>>()
        };
        let before = shown(&app);
        assert!(before.contains(&"normal-hitnormal2".to_owned()), "{before:?}");
        for time in 1..=2 {
            let hits = app.document().unwrap().composer.hitsounds();
            let kick = hits.moments()[1].hits().next().unwrap().clone();
            app.set_lane_gain(app.lane_plays(&kick), 0.5);
            app.start_mixer_write().unwrap();
            wait(&mut app, rendered);
            assert_eq!(app.write_mixer_sounds(&[0]), Ok(1));
            app.save();
            wait(&mut app, |app| !app.is_busy());
            if app.save_review_pending() {
                app.answer_save_review(true);
                wait(&mut app, |app| !app.is_busy());
            }
            assert!(app.error().is_none() && !app.is_dirty(), "{:?}", app.error());
            assert_eq!(shown(&app), before, "write {time}");
            assert!(app.doc_session.project.as_ref().unwrap().settings.lane_gains.is_empty(), "the new sound has a full fader, write {time}");
            app.request_open(map.clone());
            wait(&mut app, |app| app.document().is_some() && !app.is_busy());
            assert_eq!(shown(&app), before, "reopened after write {time}");
        }
        assert!((heard(&app, "normal-hitnormal2") - 0.125).abs() < 0.001, "written twice at half volume");
    }

    /// Without a Save the map keeps the old sound, so its fader and effects must still be there.
    #[test]
    fn quitting_without_a_save_keeps_the_fader_and_effects_of_the_old_sound() {
        use crate::mixer_fx::tests::{MockHostHandle, MockHostState};
        let (_scratch, mut app) = open("mixer-write-discard");
        let map = app.document().unwrap().path.clone();
        app.install_mock_fx_host(Box::new(MockHostHandle { inner: Arc::new(std::sync::Mutex::new(MockHostState::new(0))) }));
        let kick = SampleIdentity::File("normal-hitnormal2.wav".into());
        let strip = lane_strip(&kick);
        app.set_lane_gain(kick.clone(), 0.5);
        app.mixer_fx_add_insert(&strip, "Off.vst3".into(), None, None).unwrap();
        let off = app.mixer_fx_snapshot().strips[&strip][0].slot_id.clone();
        app.mixer_fx_set_bypass(&strip, &off, true).unwrap();
        app.start_mixer_write().unwrap();
        wait(&mut app, rendered);
        assert_eq!(app.write_mixer_sounds(&[0]), Ok(1));
        assert!(app.is_dirty());

        app.save_session().unwrap();
        app.open_now(crate::OpenSource::Map(map));
        wait(&mut app, |app| app.document().is_some() && !app.is_busy());
        assert_eq!(app.lane_gain(&kick), 0.5);
        let strips = app.mixer_fx_snapshot().strips;
        assert_eq!(strips.keys().collect::<Vec<_>>(), [&strip], "and nothing of the version that is gone");
        assert_eq!(strips[&strip].iter().map(|slot| (slot.name.as_str(), slot.bypassed)).collect::<Vec<_>>(), [("Off", true)]);
    }

    /// A name that is free again can still have the fader and effects of the file that is gone.
    #[test]
    fn a_new_version_does_not_start_with_the_fader_and_effects_of_a_deleted_file() {
        use crate::mixer_fx::tests::{MockHostHandle, MockHostState};
        let (_scratch, mut app) = open("mixer-write-name");
        app.install_mock_fx_host(Box::new(MockHostHandle { inner: Arc::new(std::sync::Mutex::new(MockHostState::new(0))) }));
        let gone = SampleIdentity::File("normal-hitnormal3.wav".into());
        app.set_lane_gain(gone.clone(), 0.5);
        app.mixer_fx_add_insert(&lane_strip(&gone), "Old.vst3".into(), None, None).unwrap();
        app.mixer_fx_add_insert("song", "Eq.vst3".into(), None, None).unwrap();
        app.set_lane_gain(SampleIdentity::File("normal-hitnormal2.wav".into()), 0.25);
        app.start_mixer_write().unwrap();
        wait(&mut app, rendered);
        let kick = app.mixer_write().unwrap().iter().position(|sound| crate::lane_name(&sound.lane) == "normal-hitnormal2").unwrap();
        assert_eq!(app.write_mixer_sounds(&[kick]), Ok(1));
        assert!(app.document().unwrap().composer.hitsounds().lanes().iter().any(|lane| lane.plays_as() == gone), "the new version has the free name");
        assert_eq!((app.lane_gain(&gone), app.mixer_fx_snapshot().strips.into_keys().collect::<Vec<_>>()), (1.0, vec!["song".to_owned()]));
        assert!((heard(&app, "normal-hitnormal2") - 0.125).abs() < 0.001);
        assert!(app.mixer_fx_undo().unwrap().strips.is_empty(), "Undo in the Mixer does not bring them back either");

        // The same for a cloned sound.
        let cloned = SampleIdentity::File("normal-hitnormal4.wav".into());
        app.set_lane_gain(cloned.clone(), 0.5);
        let clone =
            app.clone_sample_variant(app.document().unwrap().composer.lanes.iter().position(|lane| crate::lane_name(lane) == "normal-hitnormal2").unwrap());
        assert_eq!((app.lane_plays(&clone.unwrap()), app.lane_gain(&cloned)), (cloned, 1.0));
    }

    /// The effect that is on leaves the Mixer although the file gets the same bytes, and one that
    /// is off stays there although its plug-in is gone.
    #[test]
    fn a_new_version_takes_its_effects_along_even_when_it_sounds_the_same() {
        use crate::mixer_fx::tests::{MockHostHandle, MockHostState};
        let (_scratch, mut app) = open("mixer-write-same");
        let host = Arc::new(std::sync::Mutex::new(MockHostState::new(0)));
        app.install_mock_fx_host(Box::new(MockHostHandle { inner: Arc::clone(&host) }));
        let row = app.document().unwrap().composer.lanes.iter().position(|lane| crate::lane_name(lane) == "normal-hitnormal2").unwrap();
        let kick = app.document().unwrap().composer.lanes[row].clone();
        let strip = lane_strip(&app.lane_plays(&kick));
        for plugin in ["Same.vst3", "Off.vst3"] {
            app.mixer_fx_add_insert(&strip, plugin.into(), None, None).unwrap();
        }
        let off = app.mixer_fx_snapshot().strips[&strip][1].slot_id.clone();
        app.mixer_fx_set_bypass(&strip, &off, true).unwrap();
        host.lock().unwrap().gone = Some("Off");
        app.open_sample_editor_for_lane(row).unwrap();
        wait(&mut app, |app| !app.is_busy());

        let sounds = app.sounds_the_mixer_changes().unwrap();
        app.start_mixer_write_with(sounds, Box::new(|_, _| Ok((Box::new(Louder(1.0)) as Box<dyn SampleFxProcessor>, None)))).unwrap();
        wait(&mut app, rendered);
        // As when the plug-in changes nothing at all: the bytes of the old file.
        let bytes = std::fs::read(app.document().unwrap().path.with_file_name("normal-hitnormal2.wav")).unwrap();
        let sound = &mut app.plugins.mixer_write.as_mut().unwrap().sounds[0];
        sound.written = Some(StagedSample { ext: "wav".into(), bytes, clip: Arc::clone(&sound.original) });
        assert_eq!(app.write_mixer_sounds(&[0]), Ok(1));

        let new = app.sample_editor_target_lane().unwrap().clone();
        assert_ne!(new, kick, "the open Sample Editor goes on from the new sound");
        let new = lane_strip(&app.lane_plays(&new));
        let left = |app: &Application, strip: &str| -> Vec<(String, bool)> {
            app.mixer_fx_snapshot().strips[strip].iter().map(|slot| (slot.name.clone(), slot.available)).collect()
        };
        assert_eq!(left(&app, &new), [("Off".to_owned(), false)]);
        let saved = app.mixer_fx_to_save(app.document().unwrap().composer.hitsounds()).unwrap();
        assert_eq!(saved.strips.keys().collect::<Vec<_>>(), [&new], "the old sound's effects are for Undo only");

        app.close_sample_editor();
        app.command("undo");
        assert_eq!(left(&app, &strip).len(), 2, "with the old sound");
        let saved = app.mixer_fx_to_save(app.document().unwrap().composer.hitsounds()).unwrap();
        assert_eq!(saved.strips.keys().collect::<Vec<_>>(), [&strip]);
    }

    #[test]
    fn effects_go_into_a_sound_that_is_lowered_to_fit_and_a_missing_one_is_named() {
        let clip = AudioClip { samples: vec![0.8; 2000], channels: 1, sample_rate: 44_100 };
        let cancel = AtomicBool::new(false);
        let mut copies = EffectCopies::new(Box::new(|_, _| Ok((Box::new(Louder(2.0)) as Box<dyn SampleFxProcessor>, None))));
        let loud = render(&clip, 1.0, &[effect()], &mut copies, &cancel).unwrap();
        let peak = loud.sample.clip.samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
        assert!(peak <= 1.0 && peak > 0.99, "{peak}");
        assert!((loud.lowered_db - 4.09).abs() < 0.05, "0.8 doubled is 1.6, 4.1 dB over: {}", loud.lowered_db);
        let quiet = render(&clip, 0.25, &[effect()], &mut copies, &cancel).unwrap();
        assert_eq!(quiet.lowered_db, 0.0);
        assert_eq!(render(&clip, 0.0, &[], &mut copies, &cancel).unwrap().sample.bytes.len(), 44, "a closed fader gives silence");

        let mut missing = EffectCopies::new(Box::new(|_, _| Err("the file is gone".into())));
        assert_eq!(render(&clip, 1.0, &[effect()], &mut missing, &cancel).err().unwrap(), "Double could not be loaded: the file is gone");
    }

    #[test]
    fn an_effect_that_makes_a_sound_silent_is_loaded_once_more_and_no_silence_is_written() {
        let clip = AudioClip { samples: vec![0.5; 2000], channels: 1, sample_rate: 44_100 };
        let cancel = AtomicBool::new(false);
        // At a mix of 50 %, half of the sound goes past the effect. That does not hide its silence.
        for wet_dry in [1.0, 0.5] {
            let effects = [FxSlotConfig { wet_dry, ..effect() }];
            let mut volumes = [0.0, 1.0].into_iter();
            let mut wrong_once = EffectCopies::new(Box::new(move |_, _| Ok((Box::new(Louder(volumes.next().unwrap())) as Box<dyn SampleFxProcessor>, None))));
            let written = render(&clip, 1.0, &effects, &mut wrong_once, &cancel).unwrap();
            assert!(written.sample.clip.samples == [0.5; 4000], "at a mix of {wet_dry}");

            let mut silent = EffectCopies::new(Box::new(|_, _| Ok((Box::new(Louder(0.0)) as Box<dyn SampleFxProcessor>, None))));
            assert_eq!(render(&clip, 1.0, &effects, &mut silent, &cancel).err().unwrap(), "Double makes this sound silent.");
            assert_eq!(render(&clip, 0.0, &effects, &mut silent, &cancel).unwrap().sample.bytes.len(), 44, "a closed fader still gives silence");
        }
    }
}
