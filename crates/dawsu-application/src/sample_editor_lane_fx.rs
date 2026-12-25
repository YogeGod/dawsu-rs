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
mod tests {
    use super::*;
    use crate::mixer_fx::tests::{MockHostHandle, MockHostState};
    use crate::sample_checks::encode_pcm16_wav;
    use crate::sample_editor::{SampleBounceTarget, SampleEditRecipe};
    use crate::sample_editor_vst_chain::SampleFxProcessor;
    use dawsu_audio_instruments::host::ShmProcessContext;
    use dawsu_test_support::Scratch;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    /// An effect that plays everything at this part of its volume.
    struct Quieter(f32);

    impl SampleFxProcessor for Quieter {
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
                out.iter_mut().zip(input).for_each(|(o, i)| *o = i * self.0);
            }
            true
        }
    }

    const HALF: &str = "C:/Plugins/Half.vst3";
    const TENTH: &str = "C:/Plugins/Tenth.vst3";
    const BROKEN: &str = "C:/Plugins/Broken.vst3";

    fn settle(app: &mut Application) {
        let start = Instant::now();
        app.poll();
        while app.has_active_background_jobs() {
            assert!(start.elapsed() < Duration::from_secs(60), "{:?}", app.error());
            app.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The Sample Editor on the clap of a map, whose file peaks at 0.4, with pretend plug-ins.
    /// The counter is how many copies were loaded.
    fn open(name: &str) -> (Scratch, Application, SampleIdentity, Arc<AtomicUsize>) {
        let scratch = Scratch::new(name);
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let samples: Vec<f32> = (0..4410).map(|i| if i % 100 < 50 { 0.4 } else { -0.4 }).collect();
        std::fs::write(folder.join("normal-hitclap2.wav"), encode_pcm16_wav(&samples, 44_100, 1).unwrap()).unwrap();
        let map = folder.join("Test - Effects (Me) [Hard].osu");
        let text = "osu file format v14\n\n[General]\nMode: 0\n\n[TimingPoints]\n0,500,4,1,2,100,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n";
        std::fs::write(&map, text).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.install_mock_fx_host(Box::new(MockHostHandle { inner: Arc::new(Mutex::new(MockHostState::new(0))) }));
        app.open_now(crate::OpenSource::Map(map));
        settle(&mut app);
        let lanes = &app.document().unwrap().composer.lanes;
        let row = lanes.iter().position(|lane| crate::lane_name(lane) == "normal-hitclap2").unwrap();
        let clap = lanes[row].clone();
        app.open_sample_editor_for_lane(row).unwrap();
        let loads = Arc::new(AtomicUsize::new(0));
        pretend(&mut app, &loads);
        settle(&mut app);
        (scratch, app, clap, loads)
    }

    /// Makes the open editor load pretend copies of the effects.
    fn pretend(app: &mut Application, loads: &Arc<AtomicUsize>) {
        let loads = Arc::clone(loads);
        let copies = EffectCopies::new(Box::new(move |effect, _| {
            loads.fetch_add(1, Ordering::Relaxed);
            let volume = match effect.plugin_path.as_str() {
                HALF => 0.5,
                TENTH => 0.1,
                _ => return Err("the file is gone".into()),
            };
            Ok((Box::new(Quieter(volume)) as Box<dyn SampleFxProcessor>, None))
        }));
        app.editor_view.sample_editor.vst.lane_copies = Some(Arc::new(Mutex::new(copies)));
    }

    fn peak(clip: &AudioClip) -> f32 {
        clip.samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()))
    }

    /// The loudness of the editor's preview, and of the sound that the timeline plays for `lane`
    /// before the Mixer adds the effects.
    fn heard(app: &Application, lane: &SampleIdentity) -> (f32, f32) {
        let preview = app.sample_editor_snapshot().unwrap().metrics.unwrap().sample_peak_db;
        let timeline = app.playback_clip(app.document().unwrap().composer.hitsounds(), &app.lane_plays(lane)).unwrap();
        ((10_f32.powf(preview / 20.0) * 1000.0).round() / 1000.0, (peak(&timeline) * 1000.0).round() / 1000.0)
    }

    fn names(app: &Application) -> Vec<(String, bool)> {
        app.sample_editor_snapshot().unwrap().vst3_slots.iter().map(|slot| (slot.name.clone(), !slot.bypassed)).collect()
    }

    #[test]
    fn the_editor_and_the_mixer_show_and_change_one_list() {
        let (_scratch, mut app, clap, loads) = open("lane-fx-shared");
        let strip = app.sample_editor_strip().unwrap();
        assert_eq!((names(&app), heard(&app, &clap)), (vec![], (0.4, 0.4)));

        app.sample_editor_add_vst3(HALF.into(), None, None).unwrap();
        settle(&mut app);
        app.mixer_fx_add_insert(&strip, TENTH.into(), None, None).unwrap();
        settle(&mut app);
        assert_eq!(names(&app), [("Half".into(), true), ("Tenth".into(), true)], "one from each window");
        assert_eq!(app.mixer_fx_snapshot().strips[&strip].len(), 2);
        assert_eq!(heard(&app, &clap), (0.02, 0.4), "the Mixer adds the effects when the timeline plays");

        let ids: Vec<String> = app.sample_editor_snapshot().unwrap().vst3_slots.iter().map(|slot| slot.slot_id.clone()).collect();
        app.sample_editor_set_vst3_bypass(&ids[1], true);
        settle(&mut app);
        assert!(app.mixer_fx_snapshot().strips[&strip][1].bypassed);
        assert_eq!(heard(&app, &clap), (0.2, 0.4));
        app.mixer_fx_set_wet_dry(&strip, &ids[0], 0.0).unwrap();
        settle(&mut app);
        assert_eq!((heard(&app, &clap), app.sample_editor_snapshot().unwrap().vst3_slots[0].wet_dry), ((0.4, 0.4), 0.0));
        app.sample_editor_set_vst3_wet_dry(&ids[0], 1.0);
        app.sample_editor_move_vst3(&ids[0], 1);
        settle(&mut app);
        assert_eq!(names(&app), [("Tenth".into(), false), ("Half".into(), true)]);
        assert_eq!(loads.load(Ordering::Relaxed), 2, "each effect was loaded once");

        // Reset takes back the edits of the sound, not the lane's effects.
        app.sample_editor_set_recipe(SampleEditRecipe { gain_db: -6.0, ..Default::default() }, true);
        app.sample_editor_reset();
        pretend(&mut app, &loads);
        settle(&mut app);
        assert_eq!((names(&app).len(), heard(&app, &clap)), (2, (0.2, 0.4)));

        // The window of the effect is the Mixer's. Play hears what it is set to now.
        app.sample_editor_toggle_vst3_editor(&ids[0]).unwrap();
        assert!(app.mixer_fx_snapshot().strips[&strip][1].editor_open);
        app.sample_editor_set_looping(true);
        app.sample_editor_play_from(0.0);
        settle(&mut app);
        assert!(app.sample_editor_snapshot().unwrap().is_playing);
        app.sample_editor_stop();
        app.sample_editor_toggle_vst3_editor(&ids[0]).unwrap();
        assert!(!app.mixer_fx_snapshot().strips[&strip][1].editor_open);

        app.close_sample_editor();
        assert_eq!(app.mixer_fx_snapshot().strips[&strip].len(), 2, "closing the editor keeps the lane's effects");
        app.mixer_fx_remove_insert(&strip, &ids[0]).unwrap();
        app.mixer_fx_undo().unwrap();
        assert_eq!(app.mixer_fx_snapshot().strips[&strip].len(), 2);
    }

    #[test]
    fn a_bounce_writes_the_effects_that_are_on_and_keeps_the_rest_of_the_strip() {
        let (_scratch, mut app, clap, _) = open("lane-fx-bounce");
        app.sample_editor_add_vst3(HALF.into(), None, None).unwrap();
        app.sample_editor_add_vst3(TENTH.into(), None, None).unwrap();
        settle(&mut app);
        let off = app.sample_editor_snapshot().unwrap().vst3_slots[1].slot_id.clone();
        app.sample_editor_set_vst3_bypass(&off, true);
        app.set_lane_gain(app.lane_plays(&clap), 0.5);
        settle(&mut app);

        app.sample_editor_start_bounce(SampleBounceTarget::ReplaceLane, false).unwrap();
        settle(&mut app);
        let new = app.sample_editor_target_lane().unwrap().clone();
        assert_ne!(new, clap);
        assert_eq!(names(&app), [("Tenth".into(), false)], "the half is in the sound now, the tenth was off");
        assert_eq!(heard(&app, &new), (0.2, 0.2), "the editor goes on from the new sound");
        assert!(!app.sample_editor_snapshot().unwrap().can_undo);
        assert_eq!(app.lane_gain(&app.lane_plays(&new)), 0.5, "the fader is not in the sound, so it stays");
        let saved = app.mixer_fx_to_save(app.document().unwrap().composer.hitsounds()).unwrap();
        assert_eq!(saved.strips.keys().collect::<Vec<_>>(), [&app.sample_editor_strip().unwrap()], "the old sound's effects are for Undo only");

        app.close_sample_editor();
        app.command("undo");
        let strip = lane_strip(&app.lane_plays(&clap));
        assert_eq!(app.mixer_fx_snapshot().strips[&strip].iter().map(|slot| slot.bypassed).collect::<Vec<_>>(), [false, true], "with the old sound");
        assert_eq!(app.lane_gain(&app.lane_plays(&clap)), 0.5);
    }

    /// The new sound takes the fader and the effect that is off along. The old one has them for
    /// Undo only, so the project does not keep them twice. Until the Save it has the old one's,
    /// because the map on disk still plays that sound.
    #[test]
    fn a_bounce_without_effects_saves_the_strip_once() {
        let (_scratch, mut app, clap, _) = open("lane-fx-bounce-dry");
        app.sample_editor_add_vst3(TENTH.into(), None, None).unwrap();
        settle(&mut app);
        let off = app.sample_editor_snapshot().unwrap().vst3_slots[0].slot_id.clone();
        app.sample_editor_set_vst3_bypass(&off, true);
        app.set_lane_gain(app.lane_plays(&clap), 0.5);
        app.sample_editor_set_recipe(SampleEditRecipe { gain_db: -6.0, ..Default::default() }, true);
        settle(&mut app);
        app.sample_editor_start_bounce(SampleBounceTarget::ReplaceLane, false).unwrap();
        settle(&mut app);
        let new = app.lane_plays(app.sample_editor_target_lane().unwrap());
        assert_ne!(new, app.lane_plays(&clap));
        let hits = app.document().unwrap().composer.hitsounds();
        assert_eq!(app.mixer_fx_to_save(hits).unwrap().strips.keys().collect::<Vec<_>>(), [&lane_strip(&new)]);
        for (saved_slots, sound) in [(None, app.lane_plays(&clap)), (Some(Default::default()), new)] {
            let settings = app.session_settings(None, saved_slots, None, None).unwrap();
            assert_eq!(settings.lane_gains.into_iter().collect::<Vec<_>>(), [(crate::project::lane_key(&sound), 0.5)]);
            assert_eq!(settings.mixer_fx.unwrap().strips.keys().collect::<Vec<_>>(), [&lane_strip(&sound)]);
        }
    }

    #[test]
    fn an_effect_that_does_not_load_is_named_and_never_left_out_of_a_bounce() {
        let (scratch, mut app, clap, loads) = open("lane-fx-broken");
        app.sample_editor_add_vst3(BROKEN.into(), None, None).unwrap();
        settle(&mut app);
        let slot = app.sample_editor_snapshot().unwrap().vst3_slots[0].clone();
        assert_eq!(slot.error.as_deref(), Some("Broken could not be loaded: the file is gone"));
        app.sample_editor_set_recipe(SampleEditRecipe { gain_db: -1.0, ..Default::default() }, true);
        settle(&mut app);
        assert_eq!(loads.load(Ordering::Relaxed), 1, "it is not tried again for each edit");
        app.sample_editor_refresh_vst3();
        settle(&mut app);
        assert_eq!(loads.load(Ordering::Relaxed), 2, "but when the user asks");

        let copy = scratch.path("copy.wav");
        for target in [SampleBounceTarget::ReplaceLane, SampleBounceTarget::SaveWav(copy.clone())] {
            app.sample_editor_start_bounce(target, false).unwrap();
            settle(&mut app);
            let error = app.sample_editor_snapshot().unwrap().error;
            assert_eq!(error.as_deref(), Some("Nothing was written: Broken could not be loaded: the file is gone"));
        }
        assert_eq!(app.sample_editor_target_lane(), Some(&clap));
        assert!(!copy.exists());
    }
}
