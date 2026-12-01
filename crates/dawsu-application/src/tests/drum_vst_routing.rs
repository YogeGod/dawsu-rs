#[cfg(test)]
mod drum_vst_routing_tests {
    use crate::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn toggling_drum_vst_lane_bypasses_midi_and_schedules_sample_cue() {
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

        let scratch = Scratch::new("vst-lane-bypass");
        let map = scratch.path("Map.osu");
        std::fs::write(
            &map,
            b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,8,0:0:0:0:\n",
        )
        .unwrap();

        let mut app = Application::headless();
        app.request_open(map);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(std::time::Instant::now() < deadline, "open job timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);

        let normal = SampleIdentity::Standard {
            set: SampleSet::Normal,
            sound: Sound::Hit(Hitsound::Normal),
            index: dawsu_foundation::CustomIndex::new(0),
        };
        let clap = SampleIdentity::Standard {
            set: SampleSet::Normal,
            sound: Sound::Hit(Hitsound::Clap),
            index: dawsu_foundation::CustomIndex::new(0),
        };
        let normal_clip = Arc::new(AudioClip { samples: vec![0.4], channels: 1, sample_rate: 48_000 });
        let clap_clip = Arc::new(AudioClip { samples: vec![0.8], channels: 1, sample_rate: 48_000 });
        app.samples.insert(normal.clone(), normal_clip);
        app.samples.insert(clap.clone(), clap_clip);

        let (mut handle, _source) = drum_vst::DrumVstLiveHandle::new(
            "vst-test".into(),
            "Test Drum Kit".into(),
            "test-kit.vst3".into(),
            None,
            true,
            Box::new(SilentDrumProcessor),
        );
        handle.set_routed_notes(HashMap::from([(normal.clone(), 36), (clap.clone(), 38)]));
        app.drum_vst = Some(handle);

        // Both lanes routed to VST -> all 3 cues (Normal@1000, Normal@1500, Clap@1500) become MIDI cues.
        let (sounds, midi) = app.scheduled_audio_and_midi(app.document().unwrap());
        assert!(sounds.is_empty());
        assert_eq!(midi.len(), 3);
        assert!(midi.iter().any(|c| c.at_ms == 1000.0 && c.note == 36));
        assert!(midi.iter().any(|c| c.at_ms == 1500.0 && c.note == 36));
        assert!(midi.iter().any(|c| c.at_ms == 1500.0 && c.note == 38));

        // Bypass the Clap lane via toggle_drum_vst_lane -> Clap plays its WAV sample, Normal stays on MIDI.
        let clap_row = app
            .document()
            .unwrap()
            .composer
            .lanes
            .iter()
            .position(|l| l == &clap)
            .unwrap();
        assert!(!app.toggle_drum_vst_lane(clap_row).unwrap());
        assert_eq!(app.drum_vst.as_ref().unwrap().routed_note_for(&clap), None);
        assert_eq!(app.drum_vst.as_ref().unwrap().routed_note_for(&normal), Some(36));

        let (sounds, midi) = app.scheduled_audio_and_midi(app.document().unwrap());
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].at_ms, 1500.0);
        assert_eq!(sounds[0].clip.samples, [0.8]);
        assert_eq!(midi.len(), 2);
        assert!(midi.iter().all(|c| c.note == 36));

        // Toggle Clap back ON -> all 3 cues return to MIDI.
        assert!(app.toggle_drum_vst_lane(clap_row).unwrap());
        let (sounds, midi) = app.scheduled_audio_and_midi(app.document().unwrap());
        assert!(sounds.is_empty());
        assert_eq!(midi.len(), 3);
    }

    #[test]
    fn save_readback_verification_catches_tampered_output_without_overwriting_disk() {
        const TEST_MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n100,100,2000,2,0,L|200:100,1,140\r\n";
        let scratch = Scratch::new("save-readback-verify");
        let folder = scratch.path("mapset");
        std::fs::create_dir(&folder).unwrap();
        let map = folder.join("a.osu");
        std::fs::write(&map, TEST_MAP).unwrap();
        let original_bytes = std::fs::read(&map).unwrap();

        let document = Document::read(&map).unwrap();
        let mut hits = document.composer.hitsounds().clone();
        hits.add_hit(
            dawsu_hitsounding::MomentId(0),
            SampleIdentity::Standard {
                set: SampleSet::Normal,
                sound: Sound::Hit(Hitsound::Clap),
                index: dawsu_foundation::CustomIndex::new(0),
            },
        );
        hits.set_volume(dawsu_hitsounding::MomentId(0), 65);

        let mut diagnostics = Vec::new();
        let mut plan = prepare_save(
            PrepareSaveInput {
                file: document.compile_base.clone(),
                hits: &hits,
                written: &document.written,
                expected: document.file.original_bytes().to_vec(),
                path: &document.path,
                backups: scratch.path("backups"),
                hs: false,
                owned: &BTreeSet::new(),
                defaults: Path::new(""),
                pending: &document.pending,
                project: None,
                review: false,
                clean_redundant_greenlines: false,
            },
            &|| false,
            &mut diagnostics,
            &mut |_, _| {},
        )
        .expect("valid compiled output should pass read-back verification");

        // Deliberately tamper with the compiled output's hitsound field before applying to disk.
        let compiled_text = String::from_utf8(plan.out.to_bytes()).unwrap();
        let tampered_text = compiled_text.replace("256,192,1000,1,8,", "256,192,1000,1,4,");
        assert_ne!(compiled_text, tampered_text);
        plan.out = OsuFile::read(tampered_text.into_bytes()).file;

        let err = plan
            .apply(None, &|| false)
            .err()
            .expect("tampered output must be rejected before writing");
        assert!(
            err.contains("1000 ms"),
            "error should report the mismatched timestamp: {err}"
        );
        assert!(
            err.contains("normal-hitclap") && err.contains("normal-hitfinish"),
            "error should describe expected vs actual samples: {err}"
        );
        assert_eq!(
            std::fs::read(&map).unwrap(),
            original_bytes,
            "original .osu file on disk must remain untouched when verification fails"
        );
    }

    #[test]
    fn vst3_kit_starter_builds_ggd_p5_virtual_lanes_routes_and_persists_without_sibling_bleed() {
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
        const TEST_MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nAudioFilename: audio.mp3\r\nMode: 0\r\nSampleSet: Normal\r\n\r\n[Metadata]\r\nTitle: Song\r\nArtist: Artist\r\nVersion: Insane\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";
        let scratch = Scratch::new("vst3-kit-ggd-p5");
        let folder = scratch.path("mapset");
        std::fs::create_dir(&folder).unwrap();
        let insane = folder.join("Song [Insane].osu");
        std::fs::write(&insane, TEST_MAP).unwrap();

        let mut app = Application::headless();
        app.project_root = Some(scratch.path("projects"));
        let hs_path = app
            .create_hitsound_diff(&insane, false, Some(crate::HsStarterMode::Vst3Kit))
            .expect("create Vst3Kit HS diff");
        app.request_open(hs_path.clone());
        while app.busy {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(app.document().unwrap().starter_mode, Some(crate::HsStarterMode::Vst3Kit));

        let mut drums = crate::drum_view::DrumView::for_editor();
        drums.sync_on_document_open(&mut app);

        let summary = drums
            .build_from_instrument(&mut app, &hs_path, Some("GGD P5"), false, None, false)
            .expect("build GGD P5 kit map");
        assert_eq!(summary.source, "preset");
        assert_eq!(summary.kit_name, "GGD P5");
        assert!(summary.row_count >= 20, "expected full GGD P5 kit rows, got {}", summary.row_count);

        // Virtual lanes must stay isolated (never collapsed onto normal-hitnormal).
        let decorated = drums.build_view(&app, true).expect("decorated drum view");
        let drum_rows = decorated.drum_rows.expect("shown drum rows");
        assert_eq!(drum_rows.len(), summary.row_count);
        assert!(
            decorated.drum_view.rows.iter().all(|r| r.assigned && r.merged_lane_keys.is_empty()),
            "every GGD P5 virtual row should be assigned and isolated"
        );

        // Attach a mock Drum VST3 *after* building and verify sync_on_document_open re-syncs routing.
        let (handle, _source) = crate::drum_vst::DrumVstLiveHandle::new(
            "vst-ggd-p5".into(),
            "GGD P5".into(),
            "GGD P5.vst3".into(),
            None,
            true,
            Box::new(SilentDrumProcessor),
        );
        app.drum_vst = Some(handle);
        assert!(drums.sync_on_document_open(&mut app), "attaching VST3 should trigger re-sync");

        let routed = app.drum_vst.as_ref().unwrap().routed_notes().clone();
        let kick_lane = SampleIdentity::File("vst-drum-024-kick.wav".into());
        let snare_lane = SampleIdentity::File("vst-drum-026-snare.wav".into());
        assert_eq!(routed.get(&kick_lane), Some(&24));
        assert_eq!(routed.get(&snare_lane), Some(&26));

        // Multi-lane audition burst on VST3-routed virtual lanes must NOT collapse to 1 lane.
        let burst = app.plan_audition_burst(&[kick_lane.clone(), snare_lane.clone()]);
        assert_eq!(burst.len(), 2, "both Kick and Snare virtual lanes must audition");

        // Playback scheduling on virtual VST3 lanes MUST emit DrumMidiCues (not fall back to skin).
        app.document
            .as_mut()
            .unwrap()
            .composer
            .history
            .update_external(|hits| {
                let moment = hits.add_moment(dawsu_foundation::SongTime::from_ms(1000.0), 80);
                hits.add_hit(moment, kick_lane.clone());
                hits.add_hit(moment, snare_lane.clone());
            });
        let (sounds, midi) = app.scheduled_audio_and_midi(app.document().unwrap());
        assert!(sounds.is_empty(), "VST3-routed virtual hits must not schedule fallback skin audio");
        let notes: Vec<u8> = midi.iter().map(|c| c.note).collect();
        assert!(notes.contains(&24) && notes.contains(&26), "expected MIDI notes 24 & 26, got {notes:?}");

        // Opening sibling gameplay diff must NOT inherit the per-diff VST3 kit.
        app.request_open(insane.clone());
        while app.busy {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        drums.sync_on_document_open(&mut app);
        assert!(
            drums.active_map(&app).is_none(),
            "VST3 kit on [Hitsounds] must not bleed into sibling gameplay diff"
        );

        // Reopening [Hitsounds] in a fresh DrumView must restore the saved GGD P5 DrumMap + virtual lanes.
        app.request_open(hs_path.clone());
        while app.busy {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut fresh_drums = crate::drum_view::DrumView::for_editor();
        fresh_drums.sync_on_document_open(&mut app);
        let restored = fresh_drums.active_map(&app).expect("saved drum map should restore");
        assert_eq!(restored.name, "GGD P5");
        assert_eq!(restored.rows.len(), summary.row_count);

        // Switching away to a built-in osu! preset must clear saved per-diff drum_map_json so
        // GGD P5 does not resurrect on the next reopen.
        fresh_drums
            .apply_action_and_sync(
                &mut app,
                &hs_path,
                crate::drum_view::DrumMapAction::LoadBuiltin {
                    name: "Two kicks".into(),
                },
            )
            .expect("switch to built-in preset");
        assert_eq!(app.saved_drum_map(), (None, None));
        app.request_open(hs_path.clone());
        while app.busy {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut reopened_drums = crate::drum_view::DrumView::for_editor();
        reopened_drums.sync_on_document_open(&mut app);
        assert!(
            reopened_drums.active_map(&app).is_none(),
            "old GGD P5 per-diff kit must not resurrect after switching away"
        );
    }
}
