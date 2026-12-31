use super::*;
use crate::keysound_ops::{scheduled_keysound_cues, settle_cue_clips};
use dawsu_keysounding::{KeysoundNote, performance::Voice, plan_generate_keysounds};

#[test]
fn mapper_performance_style_cache_and_render_at_seek_and_loop_edges() {
    let objects = (0..8).map(|i| format!("64,192,{},1,0,0:0:0:0:\r\n", 1000 + i * 200)).collect::<String>();
    let (_scratch, _, mut app) = super::tests::setup_fixture("style-edges", "0,500,4,1,0,100,1,0", &objects, Application::headless_with_projects);
    let id = app.keysounds_add_track("Strings", None);
    let d = &mut app.keysound.keysounds.document;
    for i in 0..8 {
        let at = 1000. + i as f64 * 200.;
        d.tracks[0].notes.push(KeysoundNote::new(at, at + 150., 60, 127));
    }
    handle(&mut app, &json!({"kind":"performance","action":"style","trackId":id,"indices":[2,3,4,5],"pluck":true})).unwrap();
    app.keysound.keysounds_playback = true;
    settle_cue_clips(&app);
    let cues = scheduled_keysound_cues(&app);
    assert_eq!(cues.len(), 8);
    let plan = plan_generate_keysounds(&app.keysound.keysounds.document, &app.document().unwrap().file, "test.osu", &ExportSettings::default());
    assert_eq!(plan.manifest.len(), 2);
    let job = prepare_keysound_render_job(&mut app, &plan.manifest).unwrap();
    let (clips, _) = render_manifest_clips_standalone(&job, &crate::bounce_plan::BounceCancelToken::new()).unwrap();
    assert_ne!(clips[0], clips[1]);
    for i in [0, 4, 6, 2, 5, 6, 1, 2] {
        let event = &plan.sync.synced[i];
        let idx = plan.manifest.iter().position(|e| e.filename == event.filename).unwrap();
        assert_eq!(plan.manifest[idx].voices[0].pizzicato, (2..6).contains(&i));
        assert_eq!(cues[i].clip.samples, clips[idx]);
    }
    // Use the real transport mixer, including its seek reset and cycle wrap.
    let mut mixer = dawsu_audio::Mixer::new(48000);
    mixer.cues = cues;
    mixer.limiter_enabled = false;
    mixer.playing = true;
    let tail = |m: &mut dawsu_audio::Mixer| {
        let mut out = vec![0.; 140 * 48 * 2];
        m.render(&mut out, 2);
        out[95 * 48 * 2..].iter().map(|v| v.abs()).sum::<f32>()
    };
    mixer.seek(1000.);
    let bowed = tail(&mut mixer);
    mixer.seek(1800.);
    let plucked = tail(&mut mixer);
    assert!(plucked > 0. && bowed > plucked * 3.);
    mixer.seek(2200.);
    assert!(tail(&mut mixer) > plucked * 3.);
    for (left, expected) in [(1400., plucked), (2200., bowed)] {
        mixer.cycle = Some((left, left + 200.));
        mixer.seek(left + 200.);
        let result = tail(&mut mixer);
        assert!((result - expected).abs() < expected * 0.02);
    }
    handle(&mut app, &json!({"kind":"undo"})).unwrap();
    assert!(app.keysound.keysounds.document.styles.is_empty());
    handle(&mut app, &json!({"kind":"redo"})).unwrap();
    assert_eq!(app.keysound.keysounds.document.styles.len(), 1);
}

#[test]
fn mapper_performance_strum_frames_and_sample_instrument() {
    let notes = [(0., 71., 78), (12., 82., 64), (24., 106., 53), (36., 135., 88)].map(|(offset_ms, duration_ms, velocity)| Voice {
        offset_ms,
        duration_ms,
        velocity,
        pitch: 60,
        pizzicato: false,
    });
    let clip = performance::synthesize(&notes, None).unwrap();
    assert_eq!(clip.samples.len(), 171 * 48 * 2);
    let flat = notes.clone().map(|mut n| {
        n.offset_ms = 0.;
        n
    });
    assert_ne!(clip.samples, performance::synthesize(&flat, None).unwrap().samples);
    let s = dawsu_test_support::Scratch::new("performance-sfz");
    let tone = vec![0.4f32; 4800];
    dawsu_audio_instruments::write_wav_i16(&s.path("note.wav"), &tone, 48000, None).unwrap();
    let path = s.path("tone.sfz");
    std::fs::write(&path, "<region> key=60 sample=note.wav").unwrap();
    let inst = SampleInstrument::load(&path).unwrap();
    let samples = performance::sample_voices(&inst, 0, &notes[1..], &mut Default::default()).unwrap();
    assert!(samples[..12 * 48 * 2].iter().all(|v| *v == 0.));
    assert!(samples[12 * 48 * 2..24 * 48 * 2].iter().any(|v| *v != 0.));
}

#[test]
fn mapper_performance_step_entry_sync_and_undo() {
    let (_s, _, mut app) = super::tests::setup_fixture(
        "step-keys",
        "0,500,4,1,0,100,1,0",
        "64,192,1000,1,0,0:0:0:0:\r\n192,192,1000,1,0,0:0:0:0:\r\n",
        Application::headless_with_projects,
    );
    let id = app.keysounds_add_track("Strings", None);
    let step = json!({"kind":"performance","action":"step","keys":[0],"pitches":[60,60,67],"trackId":id});
    let mut stale = step.clone();
    stale["generation"] = json!(app.doc_session.document_generation.wrapping_add(1));
    assert!(handle(&mut app, &stale).unwrap_err().contains("Difficulty changed"));
    assert!(app.keysound.keysounds.document.tracks[0].notes.is_empty());
    handle(&mut app, &step).unwrap();
    for kind in ["preview_singular_bounce", "export_keysounds_to_hitsounds"] {
        let error = app.spawn_keysounds_bounce(json!({"kind":kind}), kind.starts_with("preview")).unwrap_err();
        assert!(error.contains("Export original notes"));
    }
    let first = app.keysound.keysounds.document.clone();
    assert_eq!(first.tracks[0].notes.len(), 3);
    assert_eq!(first.assignments.len(), 1);
    assert!(handle(&mut app, &step).is_err());
    assert_eq!(first, app.keysound.keysounds.document);
    handle(&mut app, &json!({"kind":"sync_to_objects","trackId":id})).unwrap();
    assert_eq!(first, app.keysound.keysounds.document);
    handle(&mut app, &json!({"kind":"undo"})).unwrap();
    assert!(!app.keysound.keysounds.document.has_performance_edits());
    assert!(app.keysound.keysounds.document.tracks[0].notes.is_empty());
    handle(&mut app, &json!({"kind":"redo"})).unwrap();
    assert_eq!(first, app.keysound.keysounds.document);
    handle(&mut app, &json!({"kind":"add_notes","trackId":id,"notes":[{"startMs":1200,"endMs":1300,"pitch":60,"velocity":88,"voice_id":1}]})).unwrap();
    assert_eq!(app.keysound.keysounds.document.tracks[0].notes.last().unwrap().voice_id, None);
}

#[test]
fn mapper_performance_actual_wav_starts_and_stale_preview() {
    use crate::tests::{bounce_keysounds, keysounds_bounced, wait};
    let (_s, dir, mut app) = super::tests::setup_fixture(
        "assigned-wav",
        "0,500,4,1,0,100,1,0",
        "64,192,1000,1,0,0:0:0:0:\r\n192,192,1000,1,0,0:0:0:0:\r\n",
        Application::headless_with_projects,
    );
    let id = app.keysounds_add_track("Strings", None);
    let t = &mut app.keysound.keysounds.document.tracks[0];
    t.notes = vec![KeysoundNote::new(1000., 1071., 60, 78), KeysoundNote::new(1012., 1094., 60, 64)];
    handle(&mut app, &json!({"kind":"performance","action":"assign","trackId":id,"indices":[0,1],"keys":[0,1],"timing":true})).unwrap();
    app.spawn_keysounds_bounce(json!({}), true).unwrap();
    handle(&mut app, &json!({"kind":"set_velocity","trackId":id,"noteIndex":0,"velocity":77})).unwrap();
    assert!(keysounds_bounced(&mut app).unwrap_err().contains("Notes changed"));
    let preview = bounce_keysounds(&mut app, json!({"kind":"preview_bounce","format":"wav16"})).unwrap();
    let samples = preview["bouncePreview"]["samples"].as_array().unwrap();
    assert_eq!(samples.len(), 2);
    let delayed = samples.iter().find(|s| s["durationMs"] == 94).unwrap();
    bounce_keysounds(&mut app, json!({"kind":"generate_keysounds","format":"wav16"})).unwrap();
    wait(&mut app);
    let clip = dawsu_audio::decode(&dir.join(delayed["filename"].as_str().unwrap())).unwrap();
    assert_eq!(clip.samples.len(), 94 * 48 * 2);
    assert!(clip.samples[..12 * 48 * 2].iter().all(|v| *v == 0.));
    assert!(clip.samples[12 * 48 * 2..13 * 48 * 2].iter().any(|v| v.abs() > 0.001));
}

#[test]
fn mapper_performance_mania_reference_reopens_and_rejects_replaced_map() {
    use crate::tests::{bounce_keysounds, until, wait};
    let scratch = dawsu_test_support::Scratch::new("mania-reference");
    let dir = scratch.path("mapset");
    std::fs::create_dir_all(&dir).unwrap();
    let host = dir.join("Artist - Song (Mapper) [Hard].osu");
    let source = b"osu file format v14\r\n[General]\r\nMode:0\r\n[Metadata]\r\nVersion:Hard\r\n[HitObjects]\r\n64,192,1000,1,0,0:0:0:0:\r\n";
    std::fs::write(&host, source).unwrap();
    let path = dir.join("Artist - Song (Mapper) [4K].osu");
    let bytes=b"osu file format v14\r\n[General]\r\nMode:3\r\n[Metadata]\r\nArtist:Artist\r\nTitle:Song\r\nCreator:Mapper\r\nVersion:4K\r\n[Difficulty]\r\nCircleSize:4\r\n[HitObjects]\r\n64,192,1000,1,0,0:0:0:0:\r\n448,192,1000,128,0,1350:0:0:0:0:\r\n";
    std::fs::write(&path, bytes).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    crate::tests::open(&mut app, host.clone());
    until(&mut app, "the host snapshot", |a| a.has_original_snapshot());
    let id = app.keysounds_add_track("Strings", None);
    handle(&mut app, &json!({"kind":"choose_reference","name":"Artist - Song (Mapper) [4K].osu"})).unwrap();
    until(&mut app, "load mania reference", |a| a.keysound.keysounds.document.reference.is_some());
    handle(&mut app, &json!({"kind":"performance","action":"step","keys":[1],"pitches":[60,64],"trackId":id})).unwrap();
    let saved = app.keysound.keysounds.to_json().unwrap();
    let before = app.keysound.keysounds.document.clone();
    app.keysound.reference = Default::default();
    app.keysound.keysounds = dawsu_keysounding::KeysoundProject::from_json(&saved).unwrap();
    until(&mut app, "reload mania reference", |a| match reference::file(a) {
        Ok(_) => true,
        Err(e) if e == "Loading mania reference." => false,
        Err(e) => panic!("{e}"),
    });
    assert_eq!(before, app.keysound.keysounds.document);
    bounce_keysounds(&mut app, json!({"kind":"generate_keysounds","format":"wav16"})).unwrap();
    wait(&mut app);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(std::fs::read(&host).unwrap(), source);
    let result = dawsu_osu_format::OsuFile::read(std::fs::read(dir.join("Artist - Song (Mapper) [Keysounds].osu")).unwrap()).file;
    assert_eq!(result.value("General", "Mode").unwrap(), "3");
    assert_eq!(result.hit_objects()[1].x(), 448.);
    assert!(matches!(result.hit_objects()[1].kind(),dawsu_osu_format::ObjectKind::Hold{end} if *end==1350.));
    std::fs::write(&path, [bytes.as_slice(), b"\r\n"].concat()).unwrap();
    let error = bounce_keysounds(&mut app, json!({"kind":"preview_bounce"})).unwrap_err();
    assert!(error.contains("reference changed"), "{error}");
}
