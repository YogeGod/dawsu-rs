use super::*;
use crate::tests::{bounce_keysounds, wait};
use dawsu_hitsounding::Decompiled;
use dawsu_test_support::Scratch;
use std::fs;

#[test]
#[allow(clippy::disallowed_methods)]
fn export_keysounds_to_hitsounds_adds_singular_lanes_and_hits_in_one_undo_step_then_saves() {
    let scratch = Scratch::new("ks-export-hitsounds");
    let map_dir = scratch.path("mapset");
    fs::create_dir_all(&map_dir).unwrap();
    let map_path = map_dir.join("Artist - Song (Mapper) [Hard].osu");
    let osu = "osu file format v14\r\n[General]\r\nMode:0\r\n[Metadata]\r\nArtist:Artist\r\nTitle:Song\r\nCreator:Mapper\r\nVersion:Hard\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n256,192,2250,1,0,0:0:0:0:\r\n";
    fs::write(&map_path, osu.as_bytes()).unwrap();

    let mut app = Application::with_data_root(scratch.path("data"));
    app.request_open(map_path.clone());
    wait(&mut app);

    let tid = app.keysounds_add_track("Lead", None);
    app.keysounds_action(&json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1250.0, "pitch": 60, "velocity": 100 })).unwrap();
    app.keysounds_action(&json!({ "kind": "add_note", "trackId": tid, "startMs": 1000.0, "endMs": 1250.0, "pitch": 64, "velocity": 100 })).unwrap();
    app.keysounds_action(&json!({ "kind": "add_note", "trackId": tid, "startMs": 2250.0, "endMs": 2500.0, "pitch": 67, "velocity": 80 })).unwrap();

    let out = bounce_keysounds(&mut app, json!({ "kind": "export_keysounds_to_hitsounds", "format": "wav16" })).unwrap();
    let info = &out["exportedHitsounds"];
    assert_eq!(info["fileCount"], 3);
    assert_eq!(info["hitCount"], 3);
    assert_eq!(info["laneCount"], 3);

    // Files staged in `pending` (not dumped prematurely on disk), and Hitsounds lanes + hits exist immediately.
    let file_names: Vec<String> = info["fileNames"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    for name in &file_names {
        assert!(!map_dir.join(name).exists(), "staged file {name} must wait until Ctrl+S Save");
        let doc = app.document().unwrap();
        assert!(doc.pending.get(name).is_some(), "pending must hold {name}");
        let id = SampleIdentity::File(name.clone());
        assert!(doc.composer.hitsounds().lane(&id).is_some(), "Hitsounds tab must contain lane {name}");
        assert!(doc.composer.lanes.contains(&id));
    }

    // Single Undo removes all 3 hits together.
    app.command("undo");
    {
        let doc = app.document().unwrap();
        let hits_left: usize = file_names
            .iter()
            .map(|n| {
                let id = SampleIdentity::File(n.clone());
                doc.composer.hitsounds().moments().iter().filter(|m| m.has_hit(&id)).count()
            })
            .sum();
        assert_eq!(hits_left, 0, "1-step Undo must remove all exported keysound hits");
    }
    app.command("redo");

    // Saving writes compiled/mixed osu! sample files atomically into mapset folder cleanly.
    app.save();
    wait(&mut app);
    assert_eq!(app.shell.status, "Saved with backup");
    assert!(!app.save_review_pending());
    let saved_osu = fs::read(&map_path).unwrap();
    let disk_files = list_folder(&map_dir).unwrap();
    let wav_count = disk_files.iter().filter(|n| n.ends_with(".wav")).count();
    assert_eq!(wav_count, 2, "Save must write 2 compiled WAVs (1000 ms chord + 2250 ms solo): disk={disk_files:?}");
    let parsed = dawsu_osu_format::OsuFile::read(saved_osu).file;
    let dec = dawsu_hitsounding::decompile(&parsed, &disk_files, &|| false, &mut |_, _| {});
    let Decompiled::Done(placed) = dec else {
        panic!("expected Decompiled::Done");
    };
    assert!(placed.moments().iter().any(|m| (m.time().ms() - 1000.0).abs() <= 1.0));
    assert!(placed.moments().iter().any(|m| (m.time().ms() - 2250.0).abs() <= 1.0));
}

#[test]
fn a_quiet_note_is_as_quiet_in_the_hitsounds_as_in_the_roll() {
    // 64 is a step of its own with 16 buckets, the most that the export takes. With one bucket both notes share a file.
    for (buckets, files, volumes) in [(16, 2, [100, 100]), (1, 1, [100, 50])] {
        let scratch = Scratch::new("ks-export-quiet");
        let map_dir = scratch.path("mapset");
        fs::create_dir_all(&map_dir).unwrap();
        let map_path = map_dir.join("Map.osu");
        let osu = "osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n256,192,2250,1,0,0:0:0:0:\r\n";
        fs::write(&map_path, osu).unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.request_open(map_path);
        wait(&mut app);
        let tid = app.keysounds_add_track("Lead", None);
        for (start, velocity) in [(1000.0, 127), (2250.0, 64)] {
            let note = json!({ "kind": "add_note", "trackId": tid, "startMs": start, "endMs": start + 250.0, "pitch": 60, "velocity": velocity });
            app.keysounds_action(&note).unwrap();
        }

        let export = json!({ "kind": "export_keysounds_to_hitsounds", "format": "wav16", "velocityBuckets": buckets });
        let out = bounce_keysounds(&mut app, export).unwrap();
        assert_eq!(out["exportedHitsounds"]["fileCount"], files);
        let moments = app.document().unwrap().composer.hitsounds().moments();
        let [loud, quiet] = [1000.0, 2250.0].map(|time: f64| {
            let mut hits = moments.iter().filter(|m| (m.time().ms() - time).abs() < 1.0).flat_map(|m| m.hits().map(move |lane| (m, lane)));
            let (moment, lane) = hits.find(|(_, lane)| matches!(lane, SampleIdentity::File(_))).expect("the exported hit");
            let peak = app.playback.samples[lane].samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
            (moment.hit_volume(lane), peak)
        });
        assert_eq!([loud.0, quiet.0], volumes, "volumes of the hits with {buckets} buckets");
        let heard = |(volume, peak): (i32, f32)| volume as f32 * peak;
        let ratio = heard(quiet) / heard(loud);
        assert!((ratio - 0.5).abs() < 0.02, "the quiet note plays at {ratio} of the loud one with {buckets} buckets");
    }
}

#[test]
fn a_quiet_note_of_an_sfz_is_as_quiet_in_the_hitsounds_as_in_the_roll() {
    let peak = |clip: &AudioClip| clip.samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
    // Not velocity 8 with one bucket: osu! has no hits below 5 %.
    for (buckets, low) in [(16, 64), (1, 64), (16, 8)] {
        // What a key of a MIDI keyboard plays at this velocity.
        let on_a_key = (low as f32 / 127.0).powf(1.5);
        let scratch = Scratch::new("ks-export-quiet-sfz");
        let map_dir = scratch.path("mapset");
        fs::create_dir_all(&map_dir).unwrap();
        let map_path = map_dir.join("Map.osu");
        let osu = "osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n256,192,2250,1,0,0:0:0:0:\r\n";
        fs::write(&map_path, osu).unwrap();
        let tone: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.03).sin() * 0.7).collect();
        dawsu_audio_instruments::write_wav_i16(&scratch.path("tone.wav"), &tone, KEYSOUND_RENDER_RATE, None).unwrap();
        let sfz = scratch.path("Piano.sfz");
        fs::write(&sfz, "<region> key=60 sample=tone.wav\n").unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.request_open(map_path);
        wait(&mut app);
        app.set_keysounds_playback(true);
        let tid = app.keysounds_add_track("Piano", None);
        app.keysounds_action(&json!({ "kind": "load_soundfont", "trackId": tid, "path": sfz.to_string_lossy() })).unwrap();
        for (start, velocity) in [(1000.0, 127), (2250.0, low)] {
            let note = json!({ "kind": "add_note", "trackId": tid, "startMs": start, "endMs": start + 250.0, "pitch": 60, "velocity": velocity });
            app.keysounds_action(&note).unwrap();
        }

        crate::keysound_ops::settle_cue_clips(&app);
        let cues = crate::keysound_ops::scheduled_keysound_cues(&app);
        let [loud, quiet] = [1000.0, 2250.0].map(|time| {
            let cue = cues.iter().find(|cue| cue.at_ms == time).expect("the note in the roll");
            peak(&cue.clip) * cue.gain
        });
        let roll = quiet / loud;

        bounce_keysounds(&mut app, json!({ "kind": "export_keysounds_to_hitsounds", "format": "wav16", "velocityBuckets": buckets })).unwrap();
        let moments = app.document().unwrap().composer.hitsounds().moments();
        let [loud, quiet] = [1000.0, 2250.0].map(|time: f64| {
            let mut hits = moments.iter().filter(|m| (m.time().ms() - time).abs() < 1.0).flat_map(|m| m.hits().map(move |lane| (m, lane)));
            let (moment, lane) = hits.find(|(_, lane)| matches!(lane, SampleIdentity::File(_))).expect("the exported hit");
            peak(&app.playback.samples[lane]) * moment.hit_volume(lane) as f32
        });
        let hitsounds = quiet / loud;
        assert!(
            (roll - on_a_key).abs() < 0.01 && (hitsounds - on_a_key).abs() < 0.01,
            "with {buckets} buckets a note of velocity {low} plays at {roll} of the loud one in the roll and at {hitsounds} in the hitsounds, on a key at {on_a_key}"
        );
    }
}
