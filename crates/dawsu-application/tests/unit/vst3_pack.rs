use super::*;
use crate::app_drum_vst::tests::row;
use dawsu_foundation::{Hitsound, SampleSet, Sound};
use dawsu_test_support::Scratch;
use std::collections::BTreeMap;

fn sound(set: SampleSet, hit: Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(hit), index: CustomIndex::new(index) }
}

fn map(rows: Vec<DrumRow>) -> DrumMap {
    DrumMap { id: "map".into(), name: "Kit".into(), rows, audio: Vec::new() }
}

fn pack_row(name: &str, note: u8, target: Option<SampleIdentity>, velocity: u8) -> PackRow {
    PackRow { name: name.into(), note: Some(note), channel: 9, target, velocity, gain_db: 0.0, extra: false, piece: None }
}

#[test]
fn rows_keep_their_lane_and_take_the_defaults_otherwise() {
    let kit = map(vec![
        row("Kick", Some("Skin|drum-hitnormal"), Some(36)),
        row("Kick Alt", Some("BeatmapFile|drum-hitnormal.wav"), Some(35)),
        row("Snare", None, Some(38)),
        row("FX", None, None),
    ]);
    let rows = pack_rows(&kit, &BTreeMap::new());
    assert_eq!(rows.len(), 4, "every instrument is listed");
    assert_eq!(rows[0].target, Some(sound(SampleSet::Drum, Hitsound::Normal, 1)), "a skin lane is saved as its index-1 file");
    assert_eq!(rows[1].target, None, "an alias of an earlier row's lane starts on Skip");
    let snare = rows[2].target.clone().expect("the snare gets a default sound");
    assert!(target_file_name(&snare).is_some());
    assert_ne!(target_file_name(&snare), target_file_name(&rows[0].target.clone().unwrap()), "a default never takes a lane in use");
    assert_eq!(rows[3].target, None, "a row without a note cannot be rendered");
    assert!(rows.iter().all(|r| r.velocity == DEFAULT_VELOCITY));
}

#[test]
fn a_kit_without_lanes_is_pre_filled_from_the_drum_sound_defaults() {
    let kit = map(vec![row("Kick", None, Some(36)), row("Snare", None, Some(38)), row("Closed Hi-Hat", None, Some(42))]);
    let table = DrumFamily::sound_table(&BTreeMap::new());
    let names = ["Kick", "Snare", "Closed Hi-Hat"];
    let expected: Vec<Option<SampleIdentity>> = DrumFamily::osu_lanes_with(&names, &HashSet::new(), &table).into_iter().map(pack_target).collect();
    let rows = pack_rows(&kit, &BTreeMap::new());
    assert_eq!(rows.iter().map(|r| r.target.clone()).collect::<Vec<_>>(), expected);
    assert!(rows.iter().all(|r| r.target.is_some()));
}

#[test]
fn the_sounds_of_one_drum_are_its_extra_lanes() {
    let of = |piece: &str, name: &str, note| DrumRow { piece: Some(piece.into()), ..row(name, None, Some(note)) };
    let kit = map(vec![of("Snare", "Snare", 38), of("Snare", "Ghost", 38), of("Ride", "Ride", 51), row("Kick", None, Some(36))]);
    let rows = pack_rows(&kit, &BTreeMap::new());
    assert_eq!(rows.iter().map(|r| r.extra).collect::<Vec<_>>(), [false, true, false, false]);
    let snare_table = DrumFamily::sound_table(&BTreeMap::new());
    let expected = DrumFamily::osu_lanes_with(&["Snare", "Snare Ghost", "Ride", "Kick"], &HashSet::new(), &snare_table);
    assert_eq!(rows[1].target, pack_target(expected[1].clone()), "a ghost note of the snare gets a snare sound");
    let plan = plan_pack(&rows);
    assert_eq!(plan.iter().map(|f| f.piece.as_deref()).collect::<Vec<_>>(), [Some("Snare"), Some("Snare"), Some("Ride"), None]);
    // A file with a ride in it as well is no longer one of the snare's sounds.
    let mut layered = rows.clone();
    layered[2].target = layered[1].target.clone();
    assert_eq!(plan_pack(&layered).iter().map(|f| f.piece.as_deref()).collect::<Vec<_>>(), [Some("Snare"), None, None]);
}

#[test]
fn the_plan_layers_rows_on_one_file_and_leaves_skips_out() {
    let rows = vec![
        pack_row("Kick", 36, Some(sound(SampleSet::Drum, Hitsound::Normal, 0)), 100),
        pack_row("Snare", 38, Some(sound(SampleSet::Soft, Hitsound::Clap, 1)), 90),
        pack_row("Sub", 35, Some(sound(SampleSet::Drum, Hitsound::Normal, 1)), 64),
        pack_row("Ride", 51, None, 100),
        pack_row("Crash", 49, Some(sound(SampleSet::Drum, Hitsound::Clap, 2)), 127),
    ];
    let plan = plan_pack(&rows);
    let names: Vec<&str> = plan.iter().map(|f| f.file_name.as_str()).collect();
    assert_eq!(names, ["drum-hitnormal.wav", "soft-hitclap.wav", "drum-hitclap2.wav"]);
    assert_eq!(
        plan[0].layers,
        vec![PackLayer { channel: 9, note: 36, velocity: 100, gain_db: 0.0 }, PackLayer { channel: 9, note: 35, velocity: 64, gain_db: 0.0 }],
        "index 0 and 1 are one file; each layer keeps its velocity"
    );
    assert_eq!(plan[0].names, ["Kick", "Sub"]);
    assert_eq!(plan[0].slot_key, "BeatmapFile|drum-hitnormal.wav");
    let skin_lane = lane_slot_identity(&crate::drum_preset_jobs::slot_identity("Skin|drum-hitnormal"));
    assert_eq!(crate::drum_preset_jobs::slot_identity(&plan[0].slot_key), skin_lane, "the preset fits a row on the skin's drum-hitnormal");
    assert_eq!(crate::drum_preset_jobs::slot_identity("Skin|drum-hitnormal1"), skin_lane, "and a row on index 1 without its file");
    let batches = file_layer_batches(&plan[0], 1000);
    assert_eq!(batches.iter().flatten().filter(|e| e.frame == 0 && e.status == 0x99).count(), 2, "layers start together");
}

/// The audio of a pack file: the instrument's name comes after it.
fn wav_audio(bytes: &[u8]) -> &[u8] {
    &bytes[44..44 + u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize]
}

fn tone(len: usize, amp: f32) -> Vec<f32> {
    (0..len).map(|i| if i % 4 < 2 { amp } else { -amp }).collect()
}

fn request(folder: PathBuf) -> PackRequest {
    let rows = vec![
        pack_row("Kick", 36, Some(sound(SampleSet::Drum, Hitsound::Normal, 1)), 100),
        pack_row("Snare", 38, Some(sound(SampleSet::Drum, Hitsound::Clap, 1)), 100),
    ];
    PackRequest { preset_name: "My Kit".into(), folder, files: plan_pack(&rows), replace: false, export_settings: PackExportSettings::default() }
}

#[test]
fn silent_layer_cannot_hide_behind_an_audible_row() {
    let scratch = Scratch::new("pack-missing-layer");
    let mut req = request(scratch.path("pack"));
    let snare = req.files.pop().unwrap();
    req.files[0].layers.extend(snare.layers);
    req.files[0].names.extend(snare.names);
    let render = |_: &[Vec<MidiEvent>], _: u32| Ok(vec![tone(4000, 0.4), vec![0.; 4000]]);
    let err = run_pack(&scratch.path("data"), &req, render).unwrap_err();
    assert!(err.contains("Snare") && err.contains("38") && err.contains("drum-hitnormal.wav"), "{err}");
    assert!(!req.folder.join("drum-hitnormal.wav").exists());
    let err = run_pack_preview_with(&req.files[0], render).unwrap_err();
    assert!(err.contains("Snare"), "{err}");
}

#[test]
fn a_pack_writes_the_named_files_and_a_preset_with_their_audio() {
    let scratch = Scratch::new("vst3-pack-run");
    let data_root = scratch.path("data");
    let folder = scratch.path("pack");
    let req = request(folder.clone());
    // Twelve seconds of tone: the 10 s cap must cut it.
    let status = run_pack(&data_root, &req, |batches, rate| {
        assert_eq!(batches.len(), 2);
        Ok(batches.iter().map(|_| tone(rate as usize * 2 * 12, 0.25)).collect())
    })
    .unwrap();
    assert!(status.contains("sample preset \"My Kit\""), "{status}");
    assert!(status.contains("tail") && status.contains("drum-hitnormal.wav") && status.contains("drum-hitclap.wav"), "{status}");
    for name in ["drum-hitnormal.wav", "drum-hitclap.wav"] {
        let bytes = std::fs::read(folder.join(name)).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        let audio = wav_audio(&bytes);
        let frames = audio.len() / 4;
        assert!(frames <= (PACK_SAMPLE_RATE as usize * PACK_MAX_MS as usize) / 1000, "capped at 10 s");
        let peak = audio.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap();
        let want = (10f32.powf(-1.0 / 20.0) * 32767.0) as u16;
        assert!(peak.abs_diff(want) <= 2, "peak {peak} at -1 dBFS ({want})");
        let instrument = if name == "drum-hitnormal.wav" { &req.files[0] } else { &req.files[1] }.names.join(" + ");
        assert_eq!(dawsu_audio::read_wav_title(&folder.join(name)), Some(instrument), "the file knows its instrument");
    }
    let item = drum_sample_presets::list(&data_root).into_iter().find(|p| p.name == "My Kit").expect("preset saved");
    let preset = drum_sample_presets::read_preset(&data_root, &item.id).unwrap();
    assert_eq!(preset.rows.iter().map(|r| (r.midi_note, r.midi_channel)).collect::<Vec<_>>(), [(Some(36), Some(10)), (Some(38), Some(10))]);
    let mut slots: Vec<&str> = preset.audio.iter().map(|a| a.slot.as_str()).collect();
    slots.sort_unstable();
    assert_eq!(slots, ["BeatmapFile|drum-hitclap.wav", "BeatmapFile|drum-hitnormal.wav"]);
    assert_eq!(preset.audio.iter().find(|a| a.slot.ends_with("hitnormal.wav")).unwrap().bytes, std::fs::read(folder.join("drum-hitnormal.wav")).unwrap());
}

#[test]
fn a_folder_inside_the_open_mapset_is_refused() {
    let scratch = Scratch::new("vst3-pack-mapset");
    let mapset = scratch.path("mapset");
    std::fs::create_dir_all(mapset.join("pack")).unwrap();
    let osu = mapset.join("Map.osu");
    for folder in [mapset.clone(), mapset.join("pack"), mapset.join("new-pack")] {
        let error = PackReview::check(request(folder), Some(&osu)).err().expect("the folder is refused");
        assert!(error.contains("outside the open mapset"), "{error}");
    }
}

#[test]
fn separate_outputs_freeze_distinct_takes_for_the_same_note() {
    let scratch = Scratch::new("alternate-takes");
    let mut files = request(scratch.path("pack")).files;
    files[1].layers = files[0].layers.clone();
    let batch = file_layer_batches(&files[0], PACK_SAMPLE_RATE);
    let mut cache = pack_takes::Takes::default();
    for (index, file) in files.iter().enumerate() {
        cache.resolve(std::slice::from_ref(file), &batch, true, |_| Ok(vec![tone(200, if index == 0 { 0.25 } else { 0.75 })])).unwrap();
    }
    let both = [batch[0].clone(), batch[0].clone()];
    let clips = cache.resolve(&files, &both, false, |_| panic!("lost a take")).unwrap();
    assert_eq!((clips[0][0], clips[1][0]), (0.25, 0.75));
}

#[test]
fn pack_retry_uses_the_preview_take_and_only_renders_missing_layers() {
    let scratch = Scratch::new("pack-takes");
    let req = request(scratch.path("pack"));
    let data = scratch.path("data");
    let mut takes = pack_takes::Takes::default();
    let kick = file_layer_batches(&req.files[0], PACK_SAMPLE_RATE);
    let sample = tone(4_000, 0.4);
    let raw = takes.resolve(&req.files, &kick, true, |_| Ok(vec![sample.clone()])).unwrap();
    assert_eq!(raw[0], sample);
    std::fs::create_dir(&data).unwrap();
    let block = data.join("drum-maps");
    std::fs::write(&block, b"blocked").unwrap();
    let first = run_pack(&data, &req, |batches, _| {
        takes.resolve(&req.files, batches, false, |missing| {
            assert_eq!(missing, file_layer_batches(&req.files[1], PACK_SAMPLE_RATE));
            Ok(vec![tone(4_000, 0.3)])
        })
    });
    assert!(first.is_err());
    std::fs::remove_file(block).unwrap();
    run_pack(&data, &req, |batches, _| takes.resolve(&req.files, batches, false, |_| panic!("retry rerendered"))).unwrap();
    let second = takes.resolve(&req.files, &kick, true, |_| Ok(vec![tone(4_000, 0.7)])).unwrap();
    assert_ne!(raw, second);
    assert_eq!(takes.resolve(&req.files, &kick, false, |_| panic!("refresh lost")).unwrap(), second);
}

#[test]
fn rollback_preserves_files_changed_by_another_writer() {
    let scratch = Scratch::new("pack-rollback-conflict");
    let req = request(scratch.path("pack"));
    let batch = pack_publish::Batch::review(&req).unwrap();
    let first = req.folder.join(&req.files[0].file_name);
    let last = req.folder.join(&req.files[1].file_name);
    let error = batch
        .publish(
            &scratch.path("data"),
            &[vec![1], vec![2]],
            |_| Ok(()),
            || {
                std::fs::write(&first, b"other editor").unwrap();
                Err::<(), _>("preset failed".into())
            },
        )
        .unwrap_err();
    assert!(error.contains(&req.files[0].file_name));
    assert!(error.contains(&req.files[1].file_name) && error.contains("Missing") && error.contains("Conflicting"), "{error}");
    assert_eq!(std::fs::read(first).unwrap(), b"other editor");
    assert!(!last.exists());
}

#[test]
fn pack_progress_cancel_stops_before_commit_and_expires_with_worker() {
    let mut app = Application::headless();
    let job = std::sync::Arc::new(PackProgress { count: 3, ..Default::default() });
    app.jobs.async_jobs.vst3_pack_preview.export = std::sync::Arc::downgrade(&job);
    assert_eq!(app.vst3_pack_progress(), Some(("Rendering 3 sounds…".into(), true)));
    job.check(3).unwrap();
    assert_eq!(app.vst3_pack_progress(), Some(("Writing WAV 2 of 3…".into(), true)));
    app.cancel_vst3_pack();
    assert!(job.check(4).is_err());
    assert!(!app.vst3_pack_progress().unwrap().1);
    drop(job);
    assert!(app.vst3_pack_progress().is_none());
}

#[test]
fn cancelled_pack_rolls_back_first_middle_last_and_precommit() {
    for stop in 1..=4 {
        let scratch = Scratch::new("pack-cancel-stage");
        let mut req = request(scratch.path("pack"));
        req.replace = true;
        req.files.extend(plan_pack(&[pack_row("Ride", 51, Some(sound(SampleSet::Normal, Hitsound::Finish, 2)), 100)]));
        std::fs::create_dir(&req.folder).unwrap();
        let first = req.folder.join(&req.files[0].file_name);
        std::fs::write(&first, b"old").unwrap();
        let batch = pack_publish::Batch::review(&req).unwrap();
        let job = PackProgress::default();
        let result: Result<(), String> = batch.publish(
            &scratch.path("data"),
            &[vec![1], vec![2], vec![3]],
            |i| {
                if i == stop {
                    job.cancel.cancel();
                }
                job.check(i)
            },
            || panic!("preset committed after cancellation"),
        );
        assert!(result.unwrap_err().contains("cancelled"));
        assert_eq!(std::fs::read(first).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(&req.folder).unwrap().count(), 1);
    }
}

#[test]
fn failed_wav_write_restores_the_batch_and_allows_retry() {
    for stop in 1..=3 {
        let scratch = Scratch::new("pack-write-failure");
        let mut req = request(scratch.path("pack"));
        req.replace = true;
        req.files.extend(plan_pack(&[pack_row("Ride", 51, Some(sound(SampleSet::Normal, Hitsound::Finish, 2)), 100)]));
        std::fs::create_dir(&req.folder).unwrap();
        let first = req.folder.join(&req.files[0].file_name);
        if stop > 1 {
            std::fs::write(&first, b"old").unwrap();
        }
        let blocked = req.folder.join(&req.files[stop - 1].file_name);
        let batch = pack_publish::Batch::review(&req).unwrap();
        let wavs = [vec![1], vec![2], vec![3]];
        let data = scratch.path("data");
        let result: Result<(), String> = batch.publish(
            &data,
            &wavs,
            |i| {
                if i == stop {
                    std::fs::create_dir(&blocked).unwrap();
                }
                Ok(())
            },
            || panic!("preset committed after a failed write"),
        );
        assert!(result.unwrap_err().contains("Preset not saved"));
        assert!(blocked.is_dir());
        if stop > 1 {
            assert_eq!(std::fs::read(&first).unwrap(), b"old");
        }
        std::fs::remove_dir(&blocked).unwrap();
        assert_eq!(std::fs::read_dir(&req.folder).unwrap().count(), usize::from(stop > 1));
        batch.publish(&data, &wavs, |_| Ok(()), || Ok(())).unwrap();
        for (file, wav) in req.files.iter().zip(wavs) {
            assert_eq!(std::fs::read(req.folder.join(&file.file_name)).unwrap(), wav);
        }
    }
}

#[test]
fn oversized_existing_pack_audio_is_refused_before_rendering() {
    let scratch = Scratch::new("pack-oversized");
    let mut req = request(scratch.path("pack"));
    req.replace = true;
    std::fs::create_dir(&req.folder).unwrap();
    let file = std::fs::File::create(req.folder.join(&req.files[0].file_name)).unwrap();
    file.set_len(96 * 1024 * 1024 + 1).unwrap();
    assert!(pack_publish::Batch::review(&req).is_err());
}

#[test]
fn frozen_pack_rejects_changed_kit_instead_of_silently_rendering_again() {
    let mut dialog = PackPreviewJobState::default();
    let frozen = dialog.takes_for_request("A", Some("state"), [0; 128]).unwrap();
    dialog.preview_open = true;
    for (instance, state, choke) in [("A", Some("new"), [0; 128]), ("B", Some("state"), [0; 128]), ("A", Some("state"), [1; 128]), ("A", None, [0; 128])] {
        assert!(dialog.takes_for_request(instance, state, choke).is_err());
    }
    assert!(std::sync::Arc::ptr_eq(&frozen, &dialog.takes_for_request("A", Some("state"), [0; 128]).unwrap()));
    dialog.preview_open = false;
    assert!(!std::sync::Arc::ptr_eq(&frozen, &dialog.takes_for_request("A", Some("new"), [0; 128]).unwrap()));
}

#[test]
fn take_cache_separates_kit_state_instance_and_choke() {
    let mut cache = pack_takes::Cache::default();
    let first = cache.for_kit("A", Some("state"), [0; 128]);
    assert!(std::sync::Arc::ptr_eq(&first, &cache.for_kit("A", Some("state"), [0; 128])));
    let choke = cache.for_kit("A", Some("state"), [1; 128]);
    let changed = cache.for_kit("A", Some("changed"), [1; 128]);
    let swapped = cache.for_kit("B", Some("changed"), [1; 128]);
    let missing = cache.for_kit("B", None, [1; 128]);
    for (old, new) in [(&first, &choke), (&choke, &changed), (&changed, &swapped), (&missing, &cache.for_kit("B", None, [1; 128]))] {
        assert!(!std::sync::Arc::ptr_eq(old, new));
    }
}

#[test]
fn failed_pack_preset_restores_replacements_and_removes_only_new_wavs() {
    let scratch = Scratch::new("pack-preset-failure");
    let data = scratch.path("blocked");
    std::fs::create_dir(&data).unwrap();
    std::fs::write(data.join("drum-maps"), b"not a folder").unwrap();
    let mut req = request(scratch.path("pack"));
    req.replace = true;
    std::fs::create_dir(&req.folder).unwrap();
    let first = req.folder.join(&req.files[0].file_name);
    std::fs::write(&first, b"original").unwrap();
    let result = run_pack(&data, &req, |batches, _| Ok(batches.iter().map(|_| tone(4000, 0.5)).collect()));
    assert!(result.is_err());
    assert!(std::fs::read(first).unwrap() == b"original");
    assert!(!req.folder.join(&req.files[1].file_name).exists());
}

#[test]
fn unchanged_review_replaces_only_the_planned_wavs() {
    let scratch = Scratch::new("pack-verified");
    let req = request(scratch.path("pack"));
    std::fs::create_dir(&req.folder).unwrap();
    let first = req.folder.join(&req.files[0].file_name);
    std::fs::write(&first, b"old").unwrap();
    assert!(PackReview::check(req.clone(), Some(&req.folder.join("map.osu"))).is_err());
    let review = PackReview::check(req.clone(), None).unwrap();
    let other = req.folder.join("unrelated.wav");
    std::fs::write(&other, b"other").unwrap();
    run_pack_job(&scratch.path("data"), &review.request, Some(review.batch), &PackProgress::default(), |batches, _| {
        Ok(batches.iter().map(|_| tone(4000, 0.5)).collect())
    })
    .unwrap();
    assert!(std::fs::read(first).unwrap().starts_with(b"RIFF"));
    assert_eq!(std::fs::read(other).unwrap(), b"other");
}

#[test]
fn a_pack_gets_a_new_folder_in_the_library_that_goes_away_when_nothing_is_written() {
    let scratch = dawsu_test_support::Scratch::new("pack-library-folder");
    let library = scratch.path("library");
    std::fs::create_dir_all(library.join("Kit A")).unwrap();
    std::fs::write(library.join("Kit A").join("drum-hitnormal.wav"), b"mine").unwrap();
    let mut req = request(PathBuf::new());
    req.preset_name = "Kit: A".into();
    let made = library.join("Kit A (2)");

    let review = PackReview::check_in_library(req.clone(), &library, None).unwrap();
    assert!(made.is_dir() && review.existing().is_empty() && review.request().folder.ends_with("Kit A (2)"));
    drop(review);
    assert!(!made.exists(), "Back leaves no empty folder");

    let review = PackReview::check_in_library(req.clone(), &library, None).unwrap();
    run_pack_job(&scratch.path("data"), &review.request, Some(review.batch), &PackProgress::default(), |batches, _| {
        Ok(batches.iter().map(|_| tone(4_000, 0.5)).collect())
    })
    .unwrap();
    assert!(made.join("drum-hitnormal.wav").is_file());
    assert_eq!(std::fs::read(library.join("Kit A").join("drum-hitnormal.wav")).unwrap(), b"mine");
    assert!(PackReview::check_in_library(req, &library, Some(&library.join("map.osu"))).is_err(), "never inside the open mapset");
}

#[test]
fn reviewed_pack_rejects_changes_before_rendering() {
    for change in ["edited", "removed", "created", "folder gone"] {
        let scratch = Scratch::new("pack-review");
        let req = request(scratch.path("pack"));
        std::fs::create_dir(&req.folder).unwrap();
        let first = req.folder.join(&req.files[0].file_name);
        let second = req.folder.join(&req.files[1].file_name);
        std::fs::write(&first, b"old").unwrap();
        let review = PackReview::check(req.clone(), None).unwrap();
        assert_eq!(review.existing(), [req.files[0].file_name.clone()]);
        match change {
            "edited" => std::fs::write(&first, b"new").unwrap(),
            "removed" => std::fs::remove_file(&first).unwrap(),
            "created" => std::fs::write(&second, b"new").unwrap(),
            _ => std::fs::rename(&req.folder, scratch.path("moved")).unwrap(),
        }
        let before = [std::fs::read(&first).ok(), std::fs::read(&second).ok()];
        let result =
            run_pack_job(&scratch.path("data"), &review.request, Some(review.batch), &PackProgress::default(), |_, _| panic!("rendered after {change}"));
        assert!(result.is_err());
        assert_eq!(before, [std::fs::read(&first).ok(), std::fs::read(&second).ok()]);
        assert_eq!(req.folder.exists(), change != "folder gone");
    }
}

#[test]
fn pack_rechecks_external_changes_during_render() {
    let scratch = Scratch::new("pack-race");
    let mut req = request(scratch.path("pack"));
    req.replace = true;
    std::fs::create_dir(&req.folder).unwrap();
    let last = req.folder.join(&req.files.last().unwrap().file_name);
    std::fs::write(&last, b"earlier").unwrap();
    let result = run_pack(&scratch.path("data"), &req, |batches, _| {
        std::fs::write(&last, b"newer").unwrap();
        Ok(batches.iter().map(|_| tone(4000, 0.5)).collect())
    });
    assert!(result.is_err());
    assert!(std::fs::read(last).unwrap() == b"newer");
    assert!(!req.folder.join(&req.files[0].file_name).exists());
}

#[test]
fn existing_files_are_kept_unless_replace_all_and_a_silent_render_writes_nothing() {
    let scratch = Scratch::new("vst3-pack-replace");
    let data_root = scratch.path("data");
    let folder = scratch.path("pack");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("drum-hitnormal.wav"), b"old").unwrap();
    let mut req = request(folder.clone());
    assert_eq!(existing_files(&folder, &req.files), ["drum-hitnormal.wav"]);
    let loud = |batches: &[Vec<MidiEvent>], _rate: u32| Ok(batches.iter().map(|_| tone(4_000, 0.5)).collect());
    assert!(run_pack(&data_root, &req, loud).is_err(), "never overwrites without Replace all");
    assert_eq!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), b"old");

    let silent = |batches: &[Vec<MidiEvent>], _rate: u32| Ok(batches.iter().enumerate().map(|(i, _)| tone(4_000, if i == 1 { 0.0 } else { 0.5 })).collect());
    req.replace = true;
    let error = run_pack(&data_root, &req, silent).unwrap_err();
    assert!(error.contains("Snare") && error.contains("silent"), "{error}");
    assert_eq!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), b"old", "a silent sound stops the pack before any write");

    run_pack(&data_root, &req, loud).unwrap();
    assert_ne!(std::fs::read(folder.join("drum-hitnormal.wav")).unwrap(), b"old", "Replace all replaces");
}

#[test]
fn plan_pack_with_edits_syncs_trim_across_layered_rows_and_run_pack_applies_layer_gain() {
    let scratch = Scratch::new("vst3-pack-layered-gain");
    let data_root = scratch.path("data");
    let folder = scratch.path("pack");
    let target = Some(sound(SampleSet::Drum, Hitsound::Normal, 1));
    let rows = vec![
        PackRow { name: "Kick R".into(), note: Some(36), channel: 9, target: target.clone(), velocity: 100, gain_db: -3.0, extra: false, piece: None },
        PackRow { name: "Kick L".into(), note: Some(35), channel: 9, target, velocity: 100, gain_db: -9.0206, extra: false, piece: None },
    ];
    let custom = SampleEditRecipe { trim_end_ms: Some(200.0), zero_cross_snap: false, ..Default::default() };
    let mut settings_map = BTreeMap::new();
    settings_map.insert("drum-hitnormal.wav".to_owned(), custom.clone());
    let files = plan_pack_with_edits(&rows, &settings_map);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].layers.len(), 2);
    assert_eq!(files[0].recipe, custom);

    let req = PackRequest {
        preset_name: "Layered Kit".into(),
        folder: folder.clone(),
        files: files.clone(),
        replace: false,
        export_settings: PackExportSettings { normalize_mode: PackNormalizeMode::PerSampleThenGain, target_peak_dbfs: -1.0 },
    };
    // Render 2 separate layer batches: layer 0 active in first half, layer 1 in second half.
    let half = (PACK_SAMPLE_RATE as usize / 10) * 2; // 100 ms stereo
    let mut l0 = vec![0.0f32; half * 2];
    let mut l1 = vec![0.0f32; half * 2];
    l0[..half].fill(0.4);
    l1[half..].fill(0.4);
    run_pack(&data_root, &req, |batches, _rate| {
        assert_eq!(batches.len(), 2, "each layer is rendered as its own MIDI batch");
        Ok(vec![l0.clone(), l1.clone()])
    })
    .unwrap();

    let bytes = std::fs::read(folder.join("drum-hitnormal.wav")).unwrap();
    let samples: Vec<i16> = wav_audio(&bytes).as_chunks::<2>().0.iter().map(|&c| i16::from_le_bytes(c)).collect();
    let peak_first = samples[..half].iter().map(|s| s.unsigned_abs()).max().unwrap() as f32;
    let peak_second = samples[half..].iter().map(|s| s.unsigned_abs()).max().unwrap() as f32;
    assert!(((peak_second / peak_first) - 0.5).abs() < 0.01, "layer 2 should be 6 dB below layer 1 ({peak_second} / {peak_first})");
    let want_first = db_to_linear(-4.0) * 32767.0;
    assert!((peak_first - want_first).abs() <= 5.0, "layer 1 peak {peak_first} vs {want_first}");

    // The preview renders the same raw layers.
    let preview = run_pack_preview_with(&files[0], |batches, _| {
        assert_eq!(batches.len(), 2);
        Ok(vec![l0, l1])
    })
    .unwrap();
    assert_eq!(preview.raw_layers.len(), 2);
}
