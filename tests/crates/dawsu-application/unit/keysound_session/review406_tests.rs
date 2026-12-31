use super::*;
use crate::tests::{bounce_keysounds, until};
use dawsu_keysounding::{KeysoundNote, plan_generate_keysounds};
use dawsu_test_support::Scratch;

fn duet(name: &str, second_pitch: u8) -> (Scratch, Application, u64) {
    let (scratch, _, mut app) = tests::setup_fixture(name, "0,500,4,1,0,100,1,0", "64,192,1000,1,0,0:0:0:0:\r\n", Application::headless_with_projects);
    let path = scratch.path("tone.sfz");
    dawsu_audio_instruments::write_wav_i16(&scratch.path("note.wav"), &[0.4; 4800], 48000, None).unwrap();
    std::fs::write(&path, "<region> key=60 sample=note.wav").unwrap();
    let id = app.keysounds_add_track("Strings", None);
    let t = &mut app.keysound.keysounds.document.tracks[0];
    t.instrument.soundfont_path = Some(path.to_string_lossy().into_owned());
    t.notes = vec![KeysoundNote::new(1000., 1071., 60, 78), KeysoundNote::new(1012., 1094., second_pitch, 64)];
    handle(&mut app, &json!({"kind":"performance","action":"assign","trackId":id,"indices":[0,1],"keys":[0,0],"timing":true})).unwrap();
    let plan = plan_generate_keysounds(&app.keysound.keysounds.document, &app.document().unwrap().file, "test.osu", &ExportSettings::default());
    assert_eq!(plan.manifest.len(), 1);
    let voices = &plan.manifest[0].voices;
    assert_eq!(voices.iter().map(|v| (v.pitch, v.offset_ms, v.velocity)).collect::<Vec<_>>(), [(60, 0., 78), (second_pitch, 12., 64)]);
    (scratch, app, id)
}

#[test]
fn review406_audition_refuses_unmapped_second_voice() {
    let (_scratch, mut app, id) = duet("review406-hear", 67);
    handle(&mut app, &json!({"kind":"hear_performance","trackId":id,"indices":[0]})).unwrap();
    let audio = app.jobs.async_jobs.keysounds_preview_rx.take().unwrap();
    let mut result = Ok(serde_json::Value::Null);
    until(&mut app, "assigned chord audition", |app| {
        result = performance::poll_waveform(app);
        !matches!(&result, Ok(v) if v.is_null())
    });
    let error = result.unwrap_err();
    assert!(error.contains("67"), "{error}");
    assert!(audio.try_recv().is_err(), "partial chord queued for playback");
}

#[test]
fn review406_generation_refuses_unmapped_second_voice() {
    let (scratch, mut app, _) = duet("review406-generate", 67);
    let error = bounce_keysounds(&mut app, json!({"kind":"generate_keysounds","format":"wav16"})).unwrap_err();
    assert!(error.contains("67"), "{error}");
    assert!(!scratch.path("mapset/Artist - Song (Mapper) [Keysounds].osu").exists());
}

#[test]
fn review406_mapped_repeated_pitch_preserves_strum_and_levels() {
    use dawsu_audio_instruments::SamplerNote;
    let (scratch, mut app, _) = duet("review406-valid", 60);
    let inst = SampleInstrument::load(&scratch.path("tone.sfz")).unwrap();
    let notes =
        [SamplerNote { start_ms: 0., duration_ms: 71., pitch: 60, velocity: 78 }, SamplerNote { start_ms: 12., duration_ms: 82., pitch: 60, velocity: 64 }];
    let mut decoded = DecodedSamples::default();
    let expected = inst.render_notes_with(0, &notes, 48000, |p| decoded.load(p)).unwrap();
    let plan = plan_generate_keysounds(&app.keysound.keysounds.document, &app.document().unwrap().file, "test.osu", &ExportSettings::default());
    let job = prepare_keysound_render_job(&mut app, &plan.manifest).unwrap();
    let (clips, _) = render_manifest_clips_standalone(&job, &crate::bounce_plan::BounceCancelToken::new()).unwrap();
    assert!(clips[0][8 * 48 * 2] > 0.);
    assert!(clips[0][20 * 48 * 2] > clips[0][8 * 48 * 2]);
    assert_eq!(clips[0], expected.samples);
}

#[test]
fn review406_track_sync_respects_another_tracks_only_reserved_key() {
    let (_scratch, _, mut app) =
        tests::setup_fixture("review406-sync", "0,500,4,1,0,100,1,0", "64,192,1000,1,0,0:0:0:0:\r\n", Application::headless_with_projects);
    let a = app.keysounds_add_track("A", None);
    let b = app.keysounds_add_track("B", None);
    handle(&mut app, &json!({"kind":"performance","action":"step","keys":[0],"pitches":[60],"trackId":a})).unwrap();
    app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == b).unwrap().notes.push(KeysoundNote::new(1005., 1105., 67, 96));
    let before = app.keysound.keysounds.document.clone();
    let plan = plan_generate_keysounds(&before, &app.document().unwrap().file, "test.osu", &ExportSettings::default());
    assert_eq!(plan.sync.synced.len(), 1);
    assert_eq!(plan.sync.synced[0].track_id, a);
    assert_eq!(plan.sync.unsynced.len(), 1);
    assert_eq!(plan.sync.unsynced[0].track_id, b);
    let result = handle(&mut app, &json!({"kind":"sync_to_objects","trackId":b})).unwrap();
    assert_eq!(result["syncResult"], json!({"syncedCount":0,"unsyncedCount":1}));
    assert_eq!(app.keysound.keysounds.document, before);
}

#[test]
fn review406_adding_one_voice_to_an_assigned_key_preserves_both() {
    use crate::keysound_ops::{scheduled_keysound_cues, settle_cue_clips};
    let (_scratch, _, mut app) =
        tests::setup_fixture("review406-add", "0,500,4,1,0,100,1,0", "64,192,1000,1,0,0:0:0:0:\r\n", Application::headless_with_projects);
    let id = app.keysounds_add_track("Strings", None);
    app.keysound.keysounds.document.tracks[0].notes = vec![KeysoundNote::new(995., 1066., 60, 78), KeysoundNote::new(1012., 1094., 67, 64)];
    let assign = |app: &mut Application, i: usize| {
        handle(app, &json!({"kind":"performance","action":"assign","trackId":id,"indices":[i],"keys":[0],"timing":false})).unwrap();
    };
    assign(&mut app, 0);
    let first = app.keysound.keysounds.document.clone();
    assign(&mut app, 1);
    let d = &app.keysound.keysounds.document;
    assert_eq!(d.assignments.len(), 1);
    assert_eq!(d.assignments[0].voices[0], first.assignments[0].voices[0]);
    assert_eq!(d.assignments[0].voices.len(), 2);
    let plan = plan_generate_keysounds(d, &app.document().unwrap().file, "test.osu", &ExportSettings::default());
    assert_eq!(plan.manifest.len(), 1);
    assert_eq!(
        plan.manifest[0].voices.iter().map(|v| (v.pitch, v.offset_ms, v.velocity, v.duration_ms)).collect::<Vec<_>>(),
        [(60, 0., 78, 71.), (67, 0., 64, 82.)]
    );
    app.keysound.keysounds_playback = true;
    settle_cue_clips(&app);
    let cues = scheduled_keysound_cues(&app);
    assert_eq!(cues.iter().map(|c| c.at_ms).collect::<Vec<_>>(), [1000., 1000.]);
    handle(&mut app, &json!({"kind":"undo"})).unwrap();
    assert_eq!(app.keysound.keysounds.document, first);
}

#[test]
fn review406_dormant_style_keeps_sample_cue_gain() {
    use crate::keysound_ops::{scheduled_keysound_cues, settle_cue_clips};
    let (scratch, _, mut app) =
        tests::setup_fixture("review406-style", "0,500,4,1,0,100,1,0", "64,192,1000,1,0,0:0:0:0:\r\n", Application::headless_with_projects);
    let path = scratch.path("tone.sfz");
    dawsu_audio_instruments::write_wav_i16(&scratch.path("note.wav"), &[0.4; 4800], 48000, None).unwrap();
    std::fs::write(&path, "<region> key=60 sample=note.wav").unwrap();
    let id = app.keysounds_add_track("Strings", None);
    app.keysound.keysounds.document.tracks[0].notes.push(KeysoundNote::new(1000., 1080., 60, 64));
    handle(&mut app, &json!({"kind":"performance","action":"style","trackId":id,"indices":[0],"pluck":true})).unwrap();
    assert_eq!(app.keysound.keysounds.document.styles.len(), 1);
    app.keysound.keysounds.document.tracks[0].instrument.soundfont_path = Some(path.to_string_lossy().into_owned());
    app.keysound.keysounds_playback = true;
    settle_cue_clips(&app);
    let marked = scheduled_keysound_cues(&app);
    app.keysound.keysounds.document.styles.clear();
    settle_cue_clips(&app);
    let plain = scheduled_keysound_cues(&app);
    assert_eq!((marked.len(), plain.len()), (1, 1));
    assert!(plain[0].clip.samples.iter().any(|s| s.abs() > 0.01));
    assert_eq!(marked[0].clip.samples, plain[0].clip.samples);
    assert_eq!(marked[0].gain, plain[0].gain);
}

#[test]
fn review406_conflicting_timing_keeps_the_existing_strum() {
    let (_scratch, mut app, id) = duet("review406-conflict", 60);
    let before = app.keysound.keysounds.document.clone();
    let error = handle(&mut app, &json!({"kind":"performance","action":"assign","trackId":id,"indices":[1],"keys":[0],"timing":false})).unwrap_err();
    assert!(error.contains("all notes"), "{error}");
    assert_eq!(app.keysound.keysounds.document, before);
}

#[test]
fn review406_dormant_style_does_not_block_sample_assignments_and_returns_on_synth() {
    let (_scratch, mut app, id) = duet("review406-return", 60);
    let d = &mut app.keysound.keysounds.document;
    let path = d.tracks[0].instrument.soundfont_path.take();
    d.paint_style(id, 990., 1010., true).unwrap();
    d.tracks[0].instrument.soundfont_path = path;
    let flags = |app: &Application| {
        let doc = &app.keysound.keysounds.document;
        let map = &app.document().unwrap().file;
        doc.validate_performance(map).unwrap();
        let plan = plan_generate_keysounds(doc, map, "test.osu", &ExportSettings::default());
        plan.manifest[0].voices.iter().map(|v| v.pizzicato).collect::<Vec<_>>()
    };
    assert_eq!(flags(&app), [false, false]);
    app.keysound.keysounds.document.tracks[0].instrument.soundfont_path = None;
    assert_eq!(flags(&app), [true, false]);
}

#[test]
fn review406_repeated_pitch_must_cover_both_velocity_layers() {
    let (scratch, app, _) = duet("review406-velocity", 60);
    let path = scratch.path("layer.sfz");
    std::fs::write(&path, "<region> key=60 lovel=70 sample=note.wav").unwrap();
    let inst = SampleInstrument::load(&path).unwrap();
    let plan = plan_generate_keysounds(&app.keysound.keysounds.document, &app.document().unwrap().file, "test.osu", &ExportSettings::default());
    let error = performance::sample_voices(&inst, 0, &plan.manifest[0].voices, &mut Default::default()).unwrap_err();
    assert!(error.contains("60") && error.contains("64"), "{error}");
}

fn layered_sample(name: &str, bad_key: u8) -> (Scratch, Application, u64) {
    let (scratch, app, id) = duet(name, 60);
    std::fs::write(scratch.path("bad.wav"), b"not a decodable wave").unwrap();
    let zones = format!("<region> key=60 sample=note.wav\n<region> key={bad_key} sample=bad.wav");
    std::fs::write(scratch.path("tone.sfz"), zones).unwrap();
    (scratch, app, id)
}

#[test]
fn review406_r3_corrupt_matching_region_blocks_audition_even_with_one_audible_layer() {
    let (_scratch, mut app, id) = layered_sample("review406-corrupt-preview", 60);
    handle(&mut app, &json!({"kind":"hear_performance","trackId":id,"indices":[0]})).unwrap();
    let audio = app.jobs.async_jobs.keysounds_preview_rx.take().unwrap();
    let mut result = Ok(Value::Null);
    until(&mut app, "layered preview", |app| {
        result = performance::poll_waveform(app);
        !matches!(&result, Ok(v) if v.is_null())
    });
    assert!(matches!(result, Err(ref e) if e.contains("bad.wav")), "the broken layer must be reported");
    assert!(audio.try_recv().is_err(), "partial preview sent to the mixer");
}

#[test]
fn review406_r3_corrupt_matching_region_blocks_generate_without_writing_a_partial_map() {
    let (scratch, mut app, _) = layered_sample("review406-corrupt-generate", 60);
    let result = bounce_keysounds(&mut app, json!({"kind":"generate_keysounds","format":"wav16"}));
    assert!(matches!(result, Err(ref e) if e.contains("bad.wav")), "the broken layer must be reported");
    assert!(!scratch.path("mapset/Artist - Song (Mapper) [Keysounds].osu").exists());
}

fn assigned_layer_with(extra: &str) -> Result<Vec<f32>, String> {
    let (scratch, app, _) = duet("review406-sfz-extra", 60);
    let path = scratch.path("tone.sfz");
    std::fs::write(&path, format!("<region> key=60 sample=note.wav\n{extra}")).unwrap();
    let inst = SampleInstrument::load(&path).unwrap();
    let plan = plan_generate_keysounds(&app.keysound.keysounds.document, &app.document().unwrap().file, "test.osu", &ExportSettings::default());
    performance::sample_voices(&inst, 0, &plan.manifest[0].voices, &mut Default::default())
}

#[test]
fn review406_r4_missing_unused_sfz_region_is_not_an_assigned_voice() {
    let expected = assigned_layer_with("").unwrap();
    assert_eq!(assigned_layer_with("<region> key=67 sample=absent.wav").unwrap(), expected);
    assert_eq!(assigned_layer_with("<region> key=60 hivel=20 sample=absent.wav").unwrap(), expected);
}

#[test]
fn review406_r4_sfz_silence_is_a_marker_even_in_a_layered_assignment() {
    assert_eq!(assigned_layer_with("<region> key=60 sample=*silence").unwrap(), assigned_layer_with("").unwrap());
}

#[test]
fn review406_r4_real_missing_matching_sfz_region_still_blocks_a_partial_assignment() {
    let error = assigned_layer_with("<region> key=60 sample=absent.wav").unwrap_err();
    assert!(error.contains("absent.wav"), "{error}");
}

#[test]
fn review406_r3_unrelated_corrupt_region_does_not_block_the_assigned_pitch() {
    let (scratch, app, _) = layered_sample("review406-other-region", 67);
    let inst = SampleInstrument::load(&scratch.path("tone.sfz")).unwrap();
    let plan = plan_generate_keysounds(&app.keysound.keysounds.document, &app.document().unwrap().file, "test.osu", &ExportSettings::default());
    let samples = performance::sample_voices(&inst, 0, &plan.manifest[0].voices, &mut Default::default()).unwrap();
    assert!(samples.iter().any(|s| s.abs() > 0.01));
}
