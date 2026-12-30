//! The playback cue builder: audio and drum VST MIDI cues for a given set of hits.

use crate::{Application, drum_vst};
use dawsu_audio::{AudioClip, ScheduledSound, Shape};
use dawsu_editor_composer::HitKey;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Hitsounds, tagged_cues};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// The audio and drum VST MIDI cues for `hits` under the transport solos, lane mute, solo and
/// gain, mixer strips and drum VST routing of `app`. Lane gain is left out of MIDI velocity: a
/// fader sets loudness, not how hard a drum is hit. `listen_muted` holds the per-hit mutes to
/// leave out and `clip_for` gives the clip a played sample uses; a sample without a clip is not
/// scheduled. Keysound cues come from the open document (`scheduled_keysound_cues`), whatever
/// `hits` is, when `transport_cue_visibility` includes keysounds.
pub(crate) fn build_cues(
    app: &Application,
    hits: &Hitsounds,
    listen_muted: &[HitKey],
    clip_for: impl Fn(&SampleIdentity) -> Option<Arc<AudioClip>>,
) -> (Vec<ScheduledSound>, Vec<drum_vst::DrumMidiCue>) {
    build(app, hits, listen_muted, clip_for, true, None)
}

/// The cues of an Export target as the written file sounds: every hit at the file's volume,
/// dry, with no lane mute, solo, gain or transport solo and no keysounds. Hits on lanes routed
/// to the drum VST still go to it as MIDI cues, as in normal playback.
pub(crate) fn build_export_preview_cues(
    app: &Application,
    hits: &Hitsounds,
    clip_for: impl Fn(&SampleIdentity) -> Option<Arc<AudioClip>>,
) -> (Vec<ScheduledSound>, Vec<drum_vst::DrumMidiCue>) {
    build(app, hits, &[], clip_for, false, None)
}

/// Keep the selected sound in the shared voice pool until all cutoffs have been set.
pub(super) fn comparison(app: &Application, key: &HitKey) -> Option<(Vec<ScheduledSound>, usize)> {
    let c = &app.document()?.composer;
    let hits = c.hitsounds();
    let mut index = None;
    let (sounds, _) = build(app, hits, &c.listen_muted, |id| app.playback_clip(hits, id), true, Some((key, &mut index)));
    Some((sounds, index?))
}

/// `mix` applies the editor's lane mute, solo and gain, mixer strips, transport solos and
/// keysounds (normal playback); without it every hit plays dry at the file's volume.
fn build(
    app: &Application,
    hits: &Hitsounds,
    listen_muted: &[HitKey],
    clip_for: impl Fn(&SampleIdentity) -> Option<Arc<AudioClip>>,
    mix: bool,
    mut inspect: Option<(&HitKey, &mut Option<usize>)>,
) -> (Vec<ScheduledSound>, Vec<drum_vst::DrumMidiCue>) {
    let (include_hitsounds, include_keysounds) = if mix { crate::keysound_ops::transport_cue_visibility(app) } else { (true, false) };
    let (muted, solo): (&[SampleIdentity], &[SampleIdentity]) = if mix { (&app.playback.muted, &app.playback.solo) } else { (&[], &[]) };
    let gain_of = |lane: &SampleIdentity| if mix { app.lane_gain(lane) } else { 1.0 };
    let strip_id = |lane: &SampleIdentity| if mix { app.plugins.mixer_fx.strip_id_for_sample(lane) } else { dawsu_audio::STRIP_DRY };
    let mut sounds: Vec<ScheduledSound> = Vec::new();
    let mut midi_cues = Vec::new();
    if include_hitsounds {
        // Per-hit mute is keyed by moment and lane. Apply it before cue_list_filtered resolves
        // multiple lanes to possibly the same physical sample, without cloning `hits`.
        let muted_set: Option<std::collections::HashSet<(usize, &SampleIdentity)>> =
            (listen_muted.len() > 16).then(|| listen_muted.iter().map(|k| (k.moment, &k.lane)).collect());
        let is_listen_muted = |moment: usize, lane: &SampleIdentity| -> bool {
            if let Some(set) = &muted_set { set.contains(&(moment, lane)) } else { listen_muted.iter().any(|k| k.moment == moment && &k.lane == lane) }
        };
        let audible = |lane: &SampleIdentity| !muted.contains(lane) && (solo.is_empty() || solo.contains(lane));
        let routed_vst_note = |lane: &SampleIdentity| -> Option<u8> {
            let vst = app.plugins.drum_vst.as_ref().filter(|_| app.drum_vst_plays_routed_hits())?;
            vst.routed_note_for(lane).or_else(|| {
                let played = hits.lane(lane)?.plays_as();
                (&played != lane).then(|| vst.routed_note_for(&played)).flatten()
            })
        };
        if app.plugins.drum_vst.as_ref().is_some_and(|v| v.is_enabled()) {
            for (moment_idx, m) in hits.moments().iter().enumerate() {
                for lane in m.hits().filter(|l| audible(l) && !is_listen_muted(moment_idx, l)) {
                    if let Some(note) = routed_vst_note(lane) {
                        let hit_gain = m.hit_volume(lane).clamp(5, 100) as f32 / 100.0;
                        midi_cues.push(drum_vst::DrumMidiCue {
                            at_ms: m.time().ms(),
                            note,
                            velocity: m
                                .strike(lane)
                                .or_else(|| app.part_strike(lane))
                                .map_or_else(|| drum_vst::gain_to_midi_velocity(hit_gain), |strike| strike.velocity),
                        });
                    }
                }
            }
            midi_cues.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
        }
        // By clip: with skin sounds only, many files of the map play one sound.
        let mut ringing: HashMap<*const AudioClip, VecDeque<usize>> = HashMap::new();
        let cuts = dawsu_hitsounding::choke::index(hits);
        for (cue, (selected, after_ms)) in tagged_cues(
            hits,
            muted,
            solo,
            |moment, lane| is_listen_muted(moment, lane) || routed_vst_note(lane).is_some(),
            |moment, lane| {
                let selected = inspect.as_ref().is_some_and(|(key, _)| key.moment == moment && key.lane == *lane);
                let after_ms = if cuts.is_empty() { None } else { cuts.get(&(moment, lane.clone())).map(|cut| cut.after_ms) };
                (selected, after_ms)
            },
        ) {
            let lane_gain = gain_of(cue.sample());
            if let Some(clip) = clip_for(cue.sample()) {
                if cue.loop_end().is_none() {
                    let ringing = ringing.entry(Arc::as_ptr(&clip)).or_default();
                    if ringing.len() == dawsu_hitsounding::listen::RINGS_AT_ONCE
                        && let Some(oldest) = ringing.pop_front()
                    {
                        sounds[oldest].shape.cut_ms = Some(cue.time().ms());
                    }
                    ringing.push_back(sounds.len());
                }
                if selected && let Some((_, index)) = inspect.as_mut() {
                    **index = Some(sounds.len());
                }
                let choke_frames =
                    after_ms.map(|ms| dawsu_audio::choke::frames(ms, clip.sample_rate)).filter(|&end| end < clip.samples.len() / clip.channels.max(1));
                sounds.push(ScheduledSound {
                    at_ms: cue.time().ms(),
                    end_ms: cue.loop_end().map(|t| t.ms()),
                    clip,
                    gain: cue.gain() as f32 * lane_gain,
                    strip_id: strip_id(cue.sample()),
                    shape: Shape { sides: cue.sides(), cut_ms: None, choke_frames },
                });
            }
        }
    }
    if include_keysounds {
        sounds.extend(crate::keysound_ops::scheduled_keysound_cues(app));
        if inspect.is_none() {
            sounds.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
        }
    }
    (sounds, midi_cues)
}

#[cfg(test)]
mod tests {
    use crate::tests::SilentProcessor;
    use crate::*;
    use dawsu_audio::{ScheduledSound, Shape};
    use dawsu_editor_composer::HitKey;
    use dawsu_test_support::Scratch;

    const MAP: &[u8] = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,8,0:0:0:0:\n100,100,2000,2,0,L|380:100,1,280\n256,192,3000,1,2,0:0:0:0:\n";

    fn std_lane(sound: Sound) -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Normal, sound, index: dawsu_foundation::CustomIndex::new(0) }
    }
    fn normal() -> SampleIdentity {
        std_lane(Sound::Hit(Hitsound::Normal))
    }
    fn clap() -> SampleIdentity {
        std_lane(Sound::Hit(Hitsound::Clap))
    }
    fn whistle() -> SampleIdentity {
        std_lane(Sound::Hit(Hitsound::Whistle))
    }

    fn open(app: &mut Application, scratch: &Scratch, name: &str, bytes: &[u8]) {
        let map = scratch.path(name);
        std::fs::write(&map, bytes).unwrap();
        crate::tests::open(app, map);
    }

    /// Every lane and played sample of the open document gets its own one-sample clip.
    fn fill_samples(app: &mut Application) {
        let hits = app.document().unwrap().composer.hitsounds().clone();
        for lane in hits.lanes() {
            for id in [lane.identity.clone(), lane.plays_as()] {
                let tag = app.playback.samples.len() as f32 + 1.0;
                app.playback.samples.entry(id).or_insert_with(|| Arc::new(AudioClip { samples: vec![tag], channels: 1, sample_rate: 48_000 }));
            }
        }
    }

    fn name_of(app: &Application, clip: &Arc<AudioClip>) -> String {
        app.playback.samples.iter().find(|(_, c)| Arc::ptr_eq(c, clip)).map_or_else(|| "foreign".into(), |(id, _)| format!("{id:?}"))
    }

    fn describe(app: &Application, sounds: &[ScheduledSound]) -> Vec<String> {
        sounds.iter().map(|s| format!("{}|{:?}|{}|{}|{}", s.at_ms, s.end_ms, s.gain, s.strip_id, name_of(app, &s.clip))).collect()
    }

    /// An open fixture with a slider, a lane gain, a lane FX strip, a listen mute and the
    /// whistle lane routed to a drum VST.
    fn fixture(scratch: &Scratch) -> Application {
        let mut app = Application::headless();
        open(&mut app, scratch, "Map.osu", MAP);
        fill_samples(&mut app);
        app.set_lane_gain(clap(), 0.5);
        app.plugins.mixer_fx.insert_strip_slots_for_test(
            format!("lane:{}", project::lane_key(&clap())),
            vec![serde_json::from_str(r#"{"slot_id":"fx-1","plugin_path":"fx.vst3","name":"FX"}"#).unwrap()],
        );
        app.bump_revision_and_push_graph();
        app.doc_session.document.as_mut().unwrap().composer.listen_muted.push(HitKey { moment: 0, lane: normal() });
        let (mut handle, _source) =
            drum_vst::DrumVstLiveHandle::new("vst-test".into(), "Test Drum Kit".into(), "test-kit.vst3".into(), None, true, Box::new(SilentProcessor));
        handle.set_routed_notes(HashMap::from([(whistle(), 42)]));
        app.plugins.drum_vst = Some(handle);
        app
    }

    #[test]
    fn build_cues_matches_previous_scheduled_sounds() {
        let scratch = Scratch::new("cue-schedule-golden");
        let app = fixture(&scratch);
        let (sounds, midi) = app.scheduled_audio_and_midi(app.document().unwrap());
        // Captured from `scheduled_audio_and_midi` before the cue builder was extracted. The
        // listen-muted hitnormal at 1000 ms is left out, the clap (85%) keeps its 0.5 lane gain and its
        // FX strip, and the VST-routed whistle at 3000 ms is a MIDI cue, not audio.
        let hit = |sound: &str| format!("Standard {{ set: Normal, sound: {sound}, index: CustomIndex(0) }}");
        let expected = vec![
            format!("1500|None|0.8|0|{}", hit("Hit(Normal)")),
            format!("1500|None|0.425|16|{}", hit("Hit(Clap)")),
            format!("2000|None|0.8|0|{}", hit("Hit(Normal)")),
            format!("2000|Some(3000.0)|1|0|{}", hit("Slider(Slide)")),
            format!("2500|None|1|0|{}", hit("Slider(Tick)")),
            format!("3000|None|0.8|0|{}", hit("Hit(Normal)")),
            format!("3000|None|0.8|0|{}", hit("Hit(Normal)")),
        ];
        let expected_midi = vec![drum_vst::DrumMidiCue { at_ms: 3000.0, note: 42, velocity: 127 }];
        assert_eq!(describe(&app, &sounds), expected);
        assert_eq!(midi, expected_midi);

        let composer = &app.document().unwrap().composer;
        let (sounds, midi) = super::build_cues(&app, composer.hitsounds(), &composer.listen_muted, |id| app.playback.samples.get(id).cloned());
        assert_eq!(describe(&app, &sounds), expected);
        assert_eq!(midi, expected_midi);
    }

    fn times_of(app: &Application, sounds: &[ScheduledSound], lane: &SampleIdentity) -> Vec<f64> {
        let clip = app.playback.samples.get(lane).unwrap();
        sounds.iter().filter(|s| Arc::ptr_eq(&s.clip, clip)).map(|s| s.at_ms).collect()
    }

    fn cues_from_open(app: &Application, listen_muted: &[HitKey]) -> (Vec<ScheduledSound>, Vec<drum_vst::DrumMidiCue>) {
        let hits = app.document().unwrap().composer.hitsounds();
        super::build_cues(app, hits, listen_muted, |id| app.playback.samples.get(id).cloned())
    }

    /// Eleven hits of one file, with a finish and a slide between them.
    const RINGING: &[u8] = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,50,1,0\n[HitObjects]\n0,192,1000,1,0,0:0:0:0:\n256,192,1100,1,4,0:0:0:0:\n512,192,1200,1,0,0:0:0:0:\n0,192,1300,2,0,L|280:192,1,280\n256,192,2400,1,0,0:0:0:0:\n256,192,2500,1,0,0:0:0:0:\n256,192,2600,1,0,0:0:0:0:\n256,192,2700,1,0,0:0:0:0:\n256,192,2800,1,0,0:0:0:0:\n256,192,2900,1,0,0:0:0:0:\n";

    #[test]
    fn hits_play_as_loud_as_in_osu_and_eight_of_one_file_ring() {
        let scratch = Scratch::new("cue-schedule-stable");
        let mut app = Application::headless();
        open(&mut app, &scratch, "Map.osu", RINGING);
        fill_samples(&mut app);
        let of = |app: &Application, sounds: &[ScheduledSound], lane: SampleIdentity| -> Vec<ScheduledSound> {
            sounds.iter().filter(|s| Arc::ptr_eq(&s.clip, &app.playback.samples[&lane])).cloned().collect()
        };

        let sounds = app.scheduled_sounds(app.document().unwrap());
        let normals = of(&app, &sounds, normal());
        let times: Vec<f64> = normals.iter().map(|s| s.at_ms).collect();
        assert_eq!(times, [1000.0, 1100.0, 1200.0, 1300.0, 2300.0, 2400.0, 2500.0, 2600.0, 2700.0, 2800.0, 2900.0]);
        let cuts: Vec<Option<f64>> = normals.iter().map(|s| s.shape.cut_ms).collect();
        assert_eq!(cuts[..4], [Some(2700.0), Some(2800.0), Some(2900.0), None], "the ninth start stops the first");
        assert!(cuts[4..].iter().all(Option::is_none));
        assert!(normals.iter().all(|s| s.gain == 0.4), "50% of a hitnormal's 80%");
        let sides: Vec<[f32; 2]> = normals.iter().map(|s| s.shape.sides).collect();
        assert_eq!(sides[..4], [[1.0, 0.6], [1.0, 1.0], [0.6, 1.0], [1.0, 0.6]], "the far side is quieter");
        assert!(sides[4][0] < 1.0 && sides[4][1] == 1.0, "the slider ends right of the middle: {:?}", sides[4]);
        let finish = of(&app, &sounds, std_lane(Sound::Hit(Hitsound::Finish)));
        assert_eq!((finish.len(), finish[0].gain, finish[0].shape.cut_ms), (1, 0.5, None), "another file counts for itself");
        let slide = of(&app, &sounds, std_lane(Sound::Slider(dawsu_foundation::SliderSound::Slide)));
        assert_eq!((slide[0].gain, slide[0].shape), (0.5, Shape::default()));
    }

    #[test]
    fn choke_preserves_comparison_tags_and_uses_muted_triggers() {
        use dawsu_hitsounding::choke::Rule;
        let scratch = Scratch::new("cue-schedule-choke");
        let mut app = Application::headless();
        open(&mut app, &scratch, "Map.osu", MAP);
        let mut hits = app.document().unwrap().composer.hitsounds().clone();
        hits.add_folder_samples(&["hat.wav".into(), "pedal.wav".into()]);
        let hat = SampleIdentity::File("hat.wav".into());
        let pedal = SampleIdentity::File("pedal.wav".into());
        for (ms, lane) in [(105., &hat), (100., &hat), (109., &pedal), (130., &hat)] {
            let m = hits.add_moment(dawsu_foundation::SongTime::from_ms(ms), 100);
            hits.add_hit(m, lane.clone());
        }
        hits.set_choke_rules([("hat.wav".into(), Rule { digest: "a".repeat(64), triggers: [pedal.clone()].into() })].into());
        app.playback.muted.push(pedal);
        let clip = Arc::new(AudioClip { samples: vec![0.5; 4410], channels: 1, sample_rate: 44100 });
        let key = HitKey { moment: hits.moments().iter().position(|m| m.time().ms() == 105.).unwrap(), lane: hat.clone() };
        let mut index = None;
        let (sounds, _) = super::build(&app, &hits, &[], |id| (id == &hat).then(|| clip.clone()), true, Some((&key, &mut index)));
        assert_eq!(index, Some(1));
        assert_eq!(sounds.iter().map(|s| s.shape.choke_frames).collect::<Vec<_>>(), [Some(396), Some(176), None]);
        assert!(sounds.iter().all(|s| s.end_ms.is_none() && s.shape.cut_ms.is_none()));
    }

    #[test]
    fn build_cues_applies_lane_mute_and_solo_by_identity() {
        let scratch = Scratch::new("cue-schedule-mute-solo");
        let mut app = fixture(&scratch);
        app.plugins.drum_vst = None;

        app.playback.muted.push(clap());
        let (sounds, _) = cues_from_open(&app, &[]);
        assert!(times_of(&app, &sounds, &clap()).is_empty(), "a muted lane plays nothing");
        assert_eq!(times_of(&app, &sounds, &normal()), [1000.0, 1500.0, 2000.0, 3000.0, 3000.0]);

        app.playback.muted.clear();
        app.playback.solo.push(clap());
        let (sounds, _) = cues_from_open(&app, &[]);
        assert_eq!(describe(&app, &sounds).len(), 1, "a lane solo silences every lane outside it");
        assert_eq!(times_of(&app, &sounds, &clap()), [1500.0]);
    }

    #[test]
    fn build_cues_skips_listen_mutes_only_when_given() {
        let scratch = Scratch::new("cue-schedule-listen-mutes");
        let mut app = fixture(&scratch);
        app.plugins.drum_vst = None;
        assert!(!app.document().unwrap().composer.listen_muted.is_empty());

        let (sounds, _) = cues_from_open(&app, &[]);
        assert_eq!(times_of(&app, &sounds, &normal())[0], 1000.0, "the open document's mutes are not read");

        let muted = app.document().unwrap().composer.listen_muted.clone();
        let (sounds, _) = cues_from_open(&app, &muted);
        assert_eq!(times_of(&app, &sounds, &normal())[0], 1500.0);

        // Above 16 mutes the builder looks them up in a set; the result is the same.
        let many: Vec<HitKey> = (100..120).map(|moment| HitKey { moment, lane: clap() }).chain(muted).collect();
        let (sounds, _) = cues_from_open(&app, &many);
        assert_eq!(times_of(&app, &sounds, &normal())[0], 1500.0);
        assert_eq!(times_of(&app, &sounds, &clap()), [1500.0]);
    }

    #[test]
    fn build_cues_uses_only_the_given_clip_lookup() {
        let scratch = Scratch::new("cue-schedule-clip-lookup");
        let app = fixture(&scratch);
        let hits = app.document().unwrap().composer.hitsounds();
        assert!(!app.playback.samples.is_empty());

        let (sounds, midi) = super::build_cues(&app, hits, &[], |_| None);
        assert!(sounds.is_empty(), "a lookup with no clip gives no audio cue");
        assert_eq!(midi.len(), 1, "drum VST MIDI does not need a clip");

        let other = Arc::new(AudioClip { samples: vec![-1.0], channels: 1, sample_rate: 48_000 });
        let (sounds, _) = super::build_cues(&app, hits, &[], |_| Some(other.clone()));
        assert_eq!(sounds.len(), 8);
        assert!(sounds.iter().all(|s| Arc::ptr_eq(&s.clip, &other)), "never reads the open samples");
    }

    #[test]
    fn build_cues_returns_midi_for_given_hits_only() {
        let scratch = Scratch::new("cue-schedule-midi");
        let app = fixture(&scratch);
        let other_map = scratch.path("Other.osu");
        std::fs::write(
            &other_map,
            b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,4000,1,2,0:0:0:0:\n256,192,4500,1,0,0:0:0:0:\n",
        )
        .unwrap();
        let other = Document::read(&other_map).unwrap();

        let (sounds, midi) = super::build_cues(&app, other.composer.hitsounds(), &[], |id| app.playback.samples.get(id).cloned());
        assert_eq!(midi, [drum_vst::DrumMidiCue { at_ms: 4000.0, note: 42, velocity: 127 }]);
        assert_eq!(sounds.iter().map(|s| s.at_ms).collect::<Vec<_>>(), [4000.0, 4500.0]);

        let (_, open_midi) = cues_from_open(&app, &[]);
        assert_eq!(open_midi.iter().map(|c| c.at_ms).collect::<Vec<_>>(), [3000.0]);
    }

    #[test]
    fn build_cues_filters_midi_by_mute_solo_and_listen_mute() {
        let scratch = Scratch::new("cue-schedule-midi-filter");
        let mut app = fixture(&scratch);
        let hits = app.document().unwrap().composer.hitsounds().clone();
        let at = hits.moments().iter().position(|m| m.hits().any(|l| *l == whistle())).unwrap();
        let midi_at = |app: &Application, muted: &[HitKey]| -> Vec<f64> {
            super::build_cues(app, &hits, muted, |id| app.playback.samples.get(id).cloned()).1.iter().map(|c| c.at_ms).collect()
        };
        assert_eq!(midi_at(&app, &[]), [3000.0], "audible and not listen-muted");
        assert!(midi_at(&app, &[HitKey { moment: at, lane: whistle() }]).is_empty(), "a listen-muted hit sends no note");
        assert_eq!(midi_at(&app, &[HitKey { moment: at, lane: clap() }]), [3000.0], "another lane's listen mute is not this one's");
        app.playback.muted.push(whistle());
        assert!(midi_at(&app, &[]).is_empty(), "a muted lane sends no note");
        app.playback.muted.clear();
        app.playback.solo.push(clap());
        assert!(midi_at(&app, &[]).is_empty(), "a solo outside the lane sends no note");
        app.playback.solo.push(whistle());
        assert_eq!(midi_at(&app, &[]), [3000.0], "a soloed lane sends its note");
    }

    #[test]
    fn build_cues_takes_midi_velocity_from_hit_volume_not_the_mixer_fader() {
        let scratch = Scratch::new("cue-schedule-midi-velocity");
        let mut app = fixture(&scratch);
        let mut hits = app.document().unwrap().composer.hitsounds().clone();
        let at = hits.moments().iter().position(|m| m.hits().any(|l| *l == whistle())).unwrap();
        let velocity = |app: &Application, hits: &dawsu_hitsounding::Hitsounds| -> u8 {
            let (_, midi) = super::build_cues(app, hits, &[], |id| app.playback.samples.get(id).cloned());
            assert_eq!(midi.len(), 1, "{midi:?}");
            midi[0].velocity
        };
        assert_eq!(velocity(&app, &hits), 127);
        hits.set_hit_volume(dawsu_hitsounding::MomentId(at), &whistle(), 40);
        assert_eq!(velocity(&app, &hits), drum_vst::gain_to_midi_velocity(0.4));
        app.set_lane_gain(whistle(), 0.5);
        assert_eq!(velocity(&app, &hits), drum_vst::gain_to_midi_velocity(0.4), "the fader does not change how hard the drum is hit");
        // A hit volume under 5 % plays as 5 %.
        hits.set_hit_volume(dawsu_hitsounding::MomentId(at), &whistle(), 1);
        assert_eq!(velocity(&app, &hits), drum_vst::gain_to_midi_velocity(0.05));
        assert!(drum_vst::gain_to_midi_velocity(0.05) > drum_vst::gain_to_midi_velocity(0.01));
        assert!(hits.set_strike(dawsu_hitsounding::MomentId(at), &whistle(), dawsu_hitsounding::model::DrumStrike { velocity: 68, row_id: None }));
        assert_eq!(velocity(&app, &hits), 68);
        app.set_lane_gain(whistle(), 1.);
        assert_eq!(velocity(&app, &hits), 68);
    }

    /// Clicking a drum plays it as hard as playback does: the Mixer fader stays out of the note.
    #[test]
    fn auditioning_a_vst_lane_ignores_the_mixer_fader() {
        struct Recorder(Arc<std::sync::Mutex<Vec<u8>>>);
        impl drum_vst::DrumBlockProcessor for Recorder {
            fn process_block(&mut self, _: f64, events: &[dawsu_audio_instruments::ShmEvent], _: &mut [f32], _: &mut [f32]) -> bool {
                self.0.lock().unwrap().extend(events.iter().filter(|e| e.status == drum_vst::NOTE_ON_CH10).map(|e| e.data2));
                true
            }
        }
        let scratch = Scratch::new("cue-schedule-audition-fader");
        let mut app = fixture(&scratch);
        let played = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (mut handle, mut source) =
            drum_vst::DrumVstLiveHandle::new("vst".into(), "Kit".into(), "kit.vst3".into(), None, true, Box::new(Recorder(played.clone())));
        handle.set_routed_notes(HashMap::from([(whistle(), 42)]));
        app.plugins.drum_vst = Some(handle);
        for fader in [0.5, 1.0, 2.0] {
            app.set_lane_gain(whistle(), fader);
            app.audition_lane(&whistle(), 0.4);
            dawsu_audio::LiveAudioSource::process_block(&mut source, &mut [0.0; 64], &mut [0.0; 64], 48_000, false);
        }
        assert_eq!(*played.lock().unwrap(), [drum_vst::gain_to_midi_velocity(0.4); 3]);
    }

    /// IDEA-9 review: the Export preview sounds like the file Export writes. It ignores the
    /// editor's lane mute, solo and gain, mixer strips, transport solos and keysounds, and still
    /// routes drum VST lanes to MIDI.
    #[test]
    fn export_preview_cues_ignore_the_editor_mix_and_keep_vst_routing() {
        let scratch = Scratch::new("cue-schedule-export-preview");
        let mut app = fixture(&scratch);
        app.set_keysounds_playback(true);
        let track = app.keysounds_action(&serde_json::json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let tid = track["activeTrackId"].as_u64().unwrap();
        app.keysounds_action(&serde_json::json!({
            "kind": "add_note", "trackId": tid, "startMs": 1200.0, "endMs": 1300.0, "pitch": 60, "velocity": 100
        }))
        .unwrap();
        crate::keysound_ops::settle_cue_clips(&app);
        assert!(!crate::keysound_ops::scheduled_keysound_cues(&app).is_empty(), "the open document has keysounds");
        app.playback.muted.push(normal());
        app.playback.solo.push(clap());
        app.playback.song_solo = true;
        app.set_lane_gain(whistle(), 0.5);

        let hits = app.document().unwrap().composer.hitsounds().clone();
        let (sounds, midi) = super::build_export_preview_cues(&app, &hits, |id| app.playback.samples.get(id).cloned());
        let hit = |sound: &str| format!("Standard {{ set: Normal, sound: {sound}, index: CustomIndex(0) }}");
        assert_eq!(
            describe(&app, &sounds),
            [
                format!("1000|None|0.8|0|{}", hit("Hit(Normal)")),
                format!("1500|None|0.8|0|{}", hit("Hit(Normal)")),
                format!("1500|None|0.85|0|{}", hit("Hit(Clap)")),
                format!("2000|None|0.8|0|{}", hit("Hit(Normal)")),
                format!("2000|Some(3000.0)|1|0|{}", hit("Slider(Slide)")),
                format!("2500|None|1|0|{}", hit("Slider(Tick)")),
                format!("3000|None|0.8|0|{}", hit("Hit(Normal)")),
                format!("3000|None|0.8|0|{}", hit("Hit(Normal)")),
            ],
            "every hit at file volume, dry, no mute, solo, listen mute or keysound"
        );
        assert_eq!(midi, [drum_vst::DrumMidiCue { at_ms: 3000.0, note: 42, velocity: 127 }], "VST hit at file volume");

        // Normal playback under the same state still applies the editor's mix.
        let (normal_sounds, normal_midi) = cues_from_open(&app, &[]);
        assert_ne!(describe(&app, &normal_sounds), describe(&app, &sounds));
        assert!(normal_midi.is_empty(), "the clap solo silences the whistle's VST note in normal playback");
    }

    #[test]
    fn mapper_28_keeps_shared_clip_hits_separate_and_rejects_live_and_stale_sources() {
        let scratch = Scratch::new("mapper-28-sources");
        let mut app = fixture(&scratch);
        let sample = app.playback.samples[&normal()].clone();
        app.playback.samples.insert(clap(), sample.clone());
        let target = app.nearby_mix_hits(1500.).into_iter().find(|h| h.name == crate::lane_name(&clap())).unwrap();
        let mut job = app.compare_mix_hit(target).unwrap();
        let live = app.nearby_mix_hits(3000.).into_iter().find(|h| h.name == crate::lane_name(&whistle())).unwrap();
        assert!(app.compare_mix_hit(live).is_err());
        let key = HitKey { moment: 1, lane: clap() };
        let (sounds, index) = super::comparison(&app, &key).unwrap();
        let selected = &sounds[index];
        assert!((selected.gain - 0.425).abs() < 0.0001);
        assert!(sounds.iter().enumerate().any(|(i, c)| i != index && c.at_ms == selected.at_ms && Arc::ptr_eq(&c.clip, &selected.clip)));
        app.set_lane_gain(clap(), 0.25);
        assert!(job.poll(&app).is_err());
    }

    #[test]
    fn build_cues_routes_a_lane_through_the_sample_it_plays_as() {
        let scratch = Scratch::new("cue-schedule-plays-as");
        let app = fixture(&scratch);
        let mut hits = app.document().unwrap().composer.hitsounds().clone();
        // A skin whistle on custom index 2 plays the skin's whistle, which is routed to note 42.
        let whistle2 = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Whistle), index: dawsu_foundation::CustomIndex::new(2) };
        hits.ensure_virtual_lane(&whistle2);
        let moment = hits.add_moment(dawsu_foundation::SongTime::from_ms(5000.0), 100);
        hits.add_hit(moment, whistle2.clone());
        assert_eq!(hits.lane(&whistle2).map(|l| l.plays_as()), Some(whistle()));
        let (sounds, midi) = super::build_cues(&app, &hits, &[], |id| app.playback.samples.get(id).cloned());
        assert_eq!(midi.iter().map(|c| (c.at_ms, c.note)).collect::<Vec<_>>(), [(3000.0, 42), (5000.0, 42)]);
        assert!(!sounds.iter().any(|s| s.at_ms == 5000.0), "a routed hit is MIDI, not audio");
    }
}
