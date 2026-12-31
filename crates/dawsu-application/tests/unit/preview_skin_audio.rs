use super::*;
use crate::app_playback::cue_schedule::build_cues;
use dawsu_test_support::Scratch;

fn pcm_wav(frames: usize, freq_hz: f32) -> Vec<u8> {
    let samples: Vec<f32> = (0..frames).map(|i| (i as f32 * freq_hz * 0.001).sin() * 0.4).collect();
    crate::sample_checks::encode_pcm16_wav(&samples, 44_100, 1).unwrap()
}

fn settle_preview_audio(app: &mut Application) {
    crate::tests::until(app, "the preview skin's sounds", |app| !app.playback.preview_skin_audio.is_active());
}

#[test]
fn classic_loads_all_21_sounds_in_memory_without_lazer_dll() {
    let map = load_skin_audio_map("classic", None);
    assert_eq!(map.len(), 21);
    for (id, _) in skin_sound_specs() {
        assert!(matches!(map.get(&id), Some(PreviewSkinSlot::Clip(_))), "missing {id:?}");
    }
}

#[test]
fn argon_gracefully_returns_empty_when_lazer_dll_missing_and_extracts_all_21_when_present() {
    assert!(load_skin_audio_map("argon", None).is_empty(), "missing DLL must fall back cleanly");
    if let Some(dll) = skin_textures::find_lazer_resources() {
        let map = load_skin_audio_map("argon", Some(&dll));
        assert_eq!(map.len(), 21, "live lazer DLL must yield all 21 Argon gameplay samples");
        for (id, _) in skin_sound_specs() {
            assert!(matches!(map.get(&id), Some(PreviewSkinSlot::Clip(_))), "missing Argon {id:?}");
        }
    }
}

#[test]
fn custom_skin_dir_respects_silent_wavs_priority_and_size_cap() {
    let scratch = Scratch::new("preview-skin-dir-audio");
    let dir = scratch.path("skin");
    std::fs::create_dir_all(&dir).unwrap();

    // 1) Normal hitnormal present as both WAV (120 frames) and OGG (invalid) -> WAV wins.
    std::fs::write(dir.join("Normal-HitNormal.WAV"), pcm_wav(120, 440.0)).unwrap();
    std::fs::write(dir.join("normal-hitnormal.ogg"), b"not-an-ogg").unwrap();
    // 2) Intentional 44-byte 0-frame silent sliderslide -> Silent (must NOT fall back to Classic!).
    std::fs::write(dir.join("normal-sliderslide.wav"), pcm_wav(0, 0.0)).unwrap();
    // 3) 0-byte silent slidertick -> Silent.
    std::fs::write(dir.join("normal-slidertick.wav"), b"").unwrap();
    // 4) Oversized (>16 MiB) drum-hitclap -> rejected cleanly (omitted).
    let huge = std::fs::File::create(dir.join("drum-hitclap.wav")).unwrap();
    huge.set_len(MAX_SKIN_SAMPLE_BYTES + 1).unwrap();

    let map = load_skin_audio_map(&format!("dir:{}", dir.display()), None);
    let std_id = |set, sound| SampleIdentity::Standard { set, sound, index: CustomIndex::new(0) };

    match map.get(&std_id(SampleSet::Normal, Sound::Hit(Hitsound::Normal))) {
        Some(PreviewSkinSlot::Clip(clip)) => assert_eq!(clip.samples.len() / clip.channels, 120),
        _ => panic!("expected 120-frame WAV clip for normal-hitnormal"),
    }
    assert!(matches!(map.get(&std_id(SampleSet::Normal, Sound::Slider(SliderSound::Slide))), Some(PreviewSkinSlot::Silent)));
    assert!(matches!(map.get(&std_id(SampleSet::Normal, Sound::Slider(SliderSound::Tick))), Some(PreviewSkinSlot::Silent)));
    assert!(!map.contains_key(&std_id(SampleSet::Drum, Sound::Hit(Hitsound::Clap))), "oversized file must be skipped");
    assert!(!map.contains_key(&std_id(SampleSet::Soft, Sound::Hit(Hitsound::Clap))), "absent sound omitted for fallback");
}

#[test]
fn playback_and_lane_audition_use_preview_skin_while_mapset_files_and_save_stay_untouched() {
    const MAP: &[u8] = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,2,100,1,0\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n";
    let scratch = Scratch::new("preview-skin-playback-only");
    let map_dir = scratch.path("map");
    let defaults = scratch.path("defaults");
    let skin_dir = scratch.path("custom-skin");
    std::fs::create_dir_all(&map_dir).unwrap();
    std::fs::create_dir_all(&defaults).unwrap();
    std::fs::create_dir_all(&skin_dir).unwrap();

    // Mapset custom clap2 (100 frames); defaults normal-hitnormal (500 frames) & normal-sliderslide (600 frames).
    std::fs::write(map_dir.join("normal-hitclap2.wav"), pcm_wav(100, 300.0)).unwrap();
    std::fs::write(defaults.join("normal-hitnormal.wav"), pcm_wav(500, 200.0)).unwrap();
    std::fs::write(defaults.join("normal-sliderslide.wav"), pcm_wav(600, 250.0)).unwrap();
    // Custom preview skin: normal-hitnormal (222 frames) + silent normal-sliderslide (44-byte 0-frame).
    std::fs::write(skin_dir.join("normal-hitnormal.wav"), pcm_wav(222, 500.0)).unwrap();
    std::fs::write(skin_dir.join("normal-sliderslide.wav"), pcm_wav(0, 0.0)).unwrap();
    let map_path = map_dir.join("Map.osu");
    std::fs::write(&map_path, MAP).unwrap();

    let mut app = Application::headless();
    app.playback.preview_skin_audio.lazer_dll_override = Some(None);
    app.shell.preferences.default_samples = defaults;
    crate::tests::open(&mut app, map_path.clone());

    let hitnormal_lane = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(2) };
    let clap2_lane = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(2) };
    let slide_id = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Slider(SliderSound::Slide), index: CustomIndex::new(0) };

    let frames = |c: Option<&Arc<AudioClip>>| c.map(|clip| clip.samples.len() / clip.channels);
    assert_eq!(frames(app.listen_clip_for_lane(&hitnormal_lane)), Some(500));
    assert_eq!(frames(app.listen_clip_for_lane(&clap2_lane)), Some(100));

    // Switch preview skin -> active background job (not busy!).
    let before_samples: Vec<_> = app.playback.samples.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    app.set_preview_skin_audio(format!("dir:{}", skin_dir.display()));
    assert!(!app.is_busy(), "preview skin audio must not block user via is_busy()");
    settle_preview_audio(&mut app);

    // Timeline playback + lane audition BOTH use custom skin (222 frames) for default hitnormal,
    // keep mapset custom file (100 frames) untouched, and honor Silent sliderslide without fallback!
    let hits = app.document().unwrap().composer.hitsounds();
    let (cues, _) = build_cues(&app, hits, &[], |id| app.playback_clip(hits, id));
    let mut played: Vec<usize> = cues.iter().map(|s| s.clip.samples.len() / s.clip.channels).collect();
    played.sort_unstable();
    assert_eq!(played, [100, 222], "timeline plays mapset clap (100) + preview skin hitnormal (222)");
    assert_eq!(frames(app.listen_clip_for_lane(&hitnormal_lane)), Some(222), "lane audition uses preview skin");
    assert_eq!(frames(app.listen_clip_for_lane(&clap2_lane)), Some(100), "mapset file untouched when skin_only is off");
    assert_eq!(frames(app.listen_clip(hits, &app.playback.samples, &slide_id)), None, "44-byte silent skin WAV must stay silent");

    // clip_for_lane (used by Save/Export/Sound Grouping), self.samples, dirty flag, and disk files are 100% untouched.
    assert_eq!(frames(app.clip_for_lane(&hitnormal_lane)), Some(500), "clip_for_lane must never read preview skin");
    assert!(!app.is_dirty(), "switching preview skin must never dirty beatmap");
    assert_eq!(app.playback.samples.len(), before_samples.len());
    for (k, v) in before_samples {
        assert!(Arc::ptr_eq(&app.playback.samples[&k], &v));
    }
    assert_eq!(std::fs::read(&map_path).unwrap(), MAP);

    // Stale generation replies are discarded cleanly.
    let stale_gen = app.playback.preview_skin_audio.generation;
    let (tx, rx) = mpsc::channel();
    app.playback.preview_skin_audio.generation = stale_gen + 1;
    app.playback.preview_skin_audio.job = Some(rx);
    assert!(app.has_active_background_jobs(), "in-flight preview skin audio registers in has_active_background_jobs()");
    assert!(!app.is_busy(), "in-flight preview skin audio never marks is_busy()");
    tx.send((stale_gen, HashMap::new())).unwrap();
    app.poll_preview_skin_audio();
    assert_eq!(frames(app.listen_clip_for_lane(&hitnormal_lane)), Some(222), "stale generation must not wipe current skin clips");

    // While export_preview owns audio (invariant MJ1), completing a skin load updates clips
    // without clobbering Export preview via sync_audio().
    app.jobs.async_jobs.mapset_overview.playback.export_preview = true;
    let cur_gen = app.playback.preview_skin_audio.generation;
    let (tx2, rx2) = mpsc::channel();
    app.playback.preview_skin_audio.job = Some(rx2);
    let rev_before = app.editor_view.view_revision;
    tx2.send((cur_gen, HashMap::new())).unwrap();
    app.poll_preview_skin_audio();
    assert_ne!(app.editor_view.view_revision, rev_before);
    assert!(app.jobs.async_jobs.mapset_overview.playback.export_preview);
    assert_eq!(frames(app.listen_clip_for_lane(&hitnormal_lane)), Some(500));
}
