//! The playback cue builder: audio and drum VST MIDI cues for a given set of hits.

#[cfg(test)]
mod tests {
    use crate::*;
    use dawsu_audio::ScheduledSound;
    use dawsu_editor_composer::HitKey;
    use dawsu_test_support::Scratch;

    const MAP: &[u8] = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,8,0:0:0:0:\n100,100,2000,2,0,L|380:100,1,280\n256,192,3000,1,2,0:0:0:0:\n";

    struct SilentDrumProcessor;
    impl drum_vst::DrumBlockProcessor for SilentDrumProcessor {
        fn process_block(
            &mut self,
            _sample_rate: f64,
            _events: &[dawsu_audio_instruments::ShmEvent],
            left: &mut [f32],
            right: &mut [f32],
        ) -> bool {
            left.fill(0.0);
            right.fill(0.0);
            true
        }
    }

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
        app.request_open(map);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(std::time::Instant::now() < deadline, "open job timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);
    }

    /// Every lane and played sample of the open document gets its own one-sample clip.
    fn fill_samples(app: &mut Application) {
        let hits = app.document().unwrap().composer.hitsounds().clone();
        for lane in hits.lanes() {
            for id in [lane.identity.clone(), lane.plays_as()] {
                let tag = app.samples.len() as f32 + 1.0;
                app.samples
                    .entry(id)
                    .or_insert_with(|| Arc::new(AudioClip { samples: vec![tag], channels: 1, sample_rate: 48_000 }));
            }
        }
    }

    fn name_of(app: &Application, clip: &Arc<AudioClip>) -> String {
        app.samples
            .iter()
            .find(|(_, c)| Arc::ptr_eq(c, clip))
            .map_or_else(|| "foreign".into(), |(id, _)| format!("{id:?}"))
    }

    fn describe(app: &Application, sounds: &[ScheduledSound]) -> Vec<String> {
        sounds
            .iter()
            .map(|s| format!("{}|{:?}|{}|{}|{}", s.at_ms, s.end_ms, s.gain, s.strip_id, name_of(app, &s.clip)))
            .collect()
    }

    /// An open fixture with a slider, a lane gain, a lane FX strip, a listen mute and the
    /// whistle lane routed to a drum VST.
    fn fixture(scratch: &Scratch) -> Application {
        let mut app = Application::headless();
        open(&mut app, scratch, "Map.osu", MAP);
        fill_samples(&mut app);
        app.set_lane_gain(clap(), 0.5);
        app.mixer_fx.session.strips.insert(
            format!("lane:{}", project::lane_key(&clap())),
            vec![serde_json::from_str(r#"{"slot_id":"fx-1","plugin_path":"fx.vst3","name":"FX"}"#).unwrap()],
        );
        app.bump_revision_and_push_graph();
        app.document
            .as_mut()
            .unwrap()
            .composer
            .listen_muted
            .push(HitKey { moment: 0, lane: normal() });
        let (mut handle, _source) = drum_vst::DrumVstLiveHandle::new(
            "vst-test".into(),
            "Test Drum Kit".into(),
            "test-kit.vst3".into(),
            None,
            true,
            Box::new(SilentDrumProcessor),
        );
        handle.set_routed_notes(HashMap::from([(whistle(), 42)]));
        app.drum_vst = Some(handle);
        app
    }

    #[test]
    fn build_cues_matches_previous_scheduled_sounds() {
        let scratch = Scratch::new("cue-schedule-golden");
        let app = fixture(&scratch);
        let (sounds, midi) = app.scheduled_audio_and_midi(app.document().unwrap());
        // Captured from `scheduled_audio_and_midi` before the cue builder was extracted. The
        // listen-muted hitnormal at 1000 ms is left out, the clap keeps its 0.5 lane gain and its
        // FX strip, and the VST-routed whistle at 3000 ms is a MIDI cue, not audio.
        let hit = |sound: &str| format!("Standard {{ set: Normal, sound: {sound}, index: CustomIndex(0) }}");
        let expected = vec![
            format!("1500|None|1|0|{}", hit("Hit(Normal)")),
            format!("1500|None|0.5|16|{}", hit("Hit(Clap)")),
            format!("2000|None|1|0|{}", hit("Hit(Normal)")),
            format!("2000|Some(3000.0)|1|0|{}", hit("Slider(Slide)")),
            format!("2500|None|1|0|{}", hit("Slider(Tick)")),
            format!("3000|None|1|0|{}", hit("Hit(Normal)")),
            format!("3000|None|1|0|{}", hit("Hit(Normal)")),
        ];
        let expected_midi = vec![drum_vst::DrumMidiCue { at_ms: 3000.0, note: 42, velocity: 127 }];
        assert_eq!(describe(&app, &sounds), expected);
        assert_eq!(midi, expected_midi);
    }
}
