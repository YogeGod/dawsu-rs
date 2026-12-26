use super::*;
use dawsu_test_support::Scratch;
use std::fs;

/// `Piano.sfz` with one sample that is there and the `missing` ones that are not, all on the same key.
fn piano(scratch: &Scratch, missing: &[&str]) -> PathBuf {
    let tone: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.03).sin() * 0.7).collect();
    dawsu_audio_instruments::write_wav_i16(&scratch.path("tone.wav"), &tone, 48_000, None).unwrap();
    let regions: String = ["tone.wav"].iter().chain(missing).map(|sample| format!("<region> key=60 sample={sample}\n")).collect();
    let path = scratch.path("Piano.sfz");
    fs::write(&path, regions).unwrap();
    path
}

#[test]
fn loading_an_sfz_names_its_missing_samples() {
    let cases: [(&[&str], &str); 4] = [
        (&[], "Loaded SoundFont Piano (1 regions)."),
        (&["a.wav"], "Loaded SoundFont Piano (2 regions). 1 sample is missing: a.wav."),
        (&["a.wav", "b.wav"], "Loaded SoundFont Piano (3 regions). 2 samples are missing: a.wav, b.wav."),
        (&["a.wav", "b.wav", "c.wav"], "Loaded SoundFont Piano (4 regions). 3 samples are missing: a.wav, b.wav, …"),
    ];
    for (missing, status) in cases {
        let scratch = Scratch::new("soundfont-status");
        let path = piano(&scratch, missing);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        let track = app.keysounds_add_track("Piano", None);
        handle(&mut app, &json!({ "kind": "load_soundfont", "trackId": track, "path": path.to_string_lossy() })).unwrap();
        assert_eq!(app.shell.status, status);
    }
}

/// What the window says about `Piano.sfz` after an export.
fn warnings_of_an_export(app: &mut Application, kind: &str) -> Vec<String> {
    app.spawn_keysounds_bounce(json!({ "kind": kind }), false).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        app.poll();
        if let Some(result) = app.take_keysounds_bounce_result() {
            result.unwrap();
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{kind} did not finish");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    app.shell.warnings.iter().filter(|warning| warning.contains("Piano.sfz")).cloned().collect()
}

#[test]
fn an_export_warns_once_about_an_sfz_with_missing_samples() {
    let cases: [(&[&str], Option<&str>); 4] = [
        (&[], None),
        (&["a.wav"], Some("Piano.sfz lacks a.wav. Notes that need it sound thinner or play the built-in synth.")),
        (&["a.wav", "b.wav"], Some("Piano.sfz lacks 2 of its samples (a.wav, b.wav). Notes that need them sound thinner or play the built-in synth.")),
        (
            &["a.wav", "b.wav", "c.wav"],
            Some("Piano.sfz lacks 3 of its samples (a.wav, b.wav, …). Notes that need them sound thinner or play the built-in synth."),
        ),
    ];
    for kind in ["generate_keysounds", "export_keysounds_to_hitsounds"] {
        for (missing, warning) in cases {
            let objects = "256,192,1000,1,0,0:0:0:0:\r\n256,192,1500,1,0,0:0:0:0:\r\n";
            let (scratch, _folder, mut app) =
                super::tests::setup_fixture("soundfont-export", "0,500,4,1,0,100,1,0", objects, Application::headless_with_projects);
            let path = piano(&scratch, missing);
            // Two tracks with the same file, as they come back with the map: nothing has loaded it yet.
            for start in [1000.0, 1500.0] {
                let id = app.keysounds_add_track("Piano", None);
                handle(&mut app, &json!({ "kind": "add_note", "trackId": id, "startMs": start, "endMs": start + 200.0, "pitch": 60, "velocity": 100 }))
                    .unwrap();
                let track = app.keysound.keysounds.document.tracks.iter_mut().find(|t| t.id == id).unwrap();
                track.instrument.soundfont_path = Some(path.to_string_lossy().into_owned());
            }

            let found = warnings_of_an_export(&mut app, kind);
            assert_eq!(found, Vec::from_iter(warning.map(str::to_owned)), "{kind}");
        }
    }
}

#[test]
fn an_export_finds_samples_that_were_added_after_loading_the_sfz() {
    let objects = "256,192,1000,1,0,0:0:0:0:\r\n";
    let (scratch, _folder, mut app) = super::tests::setup_fixture("soundfont-added", "0,500,4,1,0,100,1,0", objects, Application::headless_with_projects);
    let path = piano(&scratch, &["a.wav"]);
    let track = app.keysounds_add_track("Piano", None);
    handle(&mut app, &json!({ "kind": "load_soundfont", "trackId": track, "path": path.to_string_lossy() })).unwrap();
    assert!(app.shell.status.ends_with("1 sample is missing: a.wav."), "{}", app.shell.status);
    handle(&mut app, &json!({ "kind": "add_note", "trackId": track, "startMs": 1000.0, "endMs": 1200.0, "pitch": 60, "velocity": 100 })).unwrap();
    fs::copy(scratch.path("tone.wav"), scratch.path("a.wav")).unwrap();
    assert!(warnings_of_an_export(&mut app, "generate_keysounds").is_empty());
}

#[test]
fn samples_added_to_an_sfz_are_heard_after_loading_it_again() {
    add_a_sample_and_load_again(false);
}

#[test]
fn samples_added_to_an_sfz_are_heard_after_opening_the_map_and_loading_it_again() {
    add_a_sample_and_load_again(true);
}

fn add_a_sample_and_load_again(reopened: bool) {
    let scratch = Scratch::new("soundfont-heard");
    let path = piano(&scratch, &[]);
    fs::write(&path, "<region> key=60 sample=a.wav\n").unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.set_keysounds_playback(true);
    let track = app.keysounds_add_track("Piano", None);
    handle(&mut app, &json!({ "kind": "add_note", "trackId": track, "startMs": 0.0, "endMs": 200.0, "pitch": 60, "velocity": 127 })).unwrap();
    // How loud the note is in the roll and on a key. The sample peaks at 0.7, the synth stays below 0.3.
    let load_and_play = |app: &mut Application| {
        handle(app, &json!({ "kind": "load_soundfont", "trackId": track, "path": path.to_string_lossy() })).unwrap();
        crate::keysound_ops::settle_cue_clips(app);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while app.keysound.keysound_live.is_loading() {
            app.poll_keysound_live_assets();
            assert!(std::time::Instant::now() < deadline, "the samples never arrived");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let peak = |samples: &[f32]| samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
        let roll = peak(&crate::keysound_ops::scheduled_keysound_cues(app)[0].clip.samples);
        app.live_keysound_note_on(Some(track), 60, 127);
        let key = peak(&app.keysound.keysound_live.render_headless_block(2048).0);
        app.live_keysound_note_off(Some(track), 60);
        app.keysound.keysound_live.render_headless_block(9600);
        (roll, key)
    };
    let (roll, key) = load_and_play(&mut app);
    assert!(roll < 0.3 && key < 0.3, "without the sample both play the synth: {roll} in the roll, {key} on a key");
    if reopened {
        // Then the roll and the keys have read the SFZ by themselves.
        app.keysound.keysound_history.soundfont_cache.clear();
    }
    fs::copy(scratch.path("tone.wav"), scratch.path("a.wav")).unwrap();
    let (roll, key) = load_and_play(&mut app);
    assert!(roll > 0.5 && key > 0.5, "with the sample both play it: {roll} in the roll, {key} on a key");
}
