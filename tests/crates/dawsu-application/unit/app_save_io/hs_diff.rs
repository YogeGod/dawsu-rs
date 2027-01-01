use crate::Application;
use crate::project;
use crate::tests::open;
use dawsu_test_support::{RANKED_SOURCE as SOURCE, Scratch, ranked_copy};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const WAV: &[u8] = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\x00\x40";

/// Polls until the job is done, at the latest at `deadline`. It may end with an error.
#[track_caller]
fn wait_until(app: &mut Application, deadline: Instant) {
    while app.jobs.busy {
        app.poll();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_hitsounds_difficulty_that_cannot_be_made_writes_nothing() {
    // Keysounds are being written.
    let mut app = Application::headless();
    let (_tx, rx) = std::sync::mpsc::channel();
    app.jobs.async_jobs.keysounds_bounce = Some(rx);
    assert!(app.begin_create_hitsound_diff("unused.osu".into(), project::HsStarterMode::Default12).is_err());
    assert!(app.jobs.jobs.is_none());

    // The copy of the originals cannot be made.
    let scratch = Scratch::new("hs-create-failed");
    let folder = ranked_copy(&scratch);
    let mut app = Application::headless();
    app.shell.data_root = scratch.path("data");
    std::fs::create_dir_all(&app.shell.data_root).unwrap();
    std::fs::write(app.shell.data_root.join("original-snapshots"), b"blocked").unwrap();
    let before = names(&folder);
    app.begin_create_hitsound_diff(folder.join(SOURCE), project::HsStarterMode::Default12).unwrap();
    wait_until(&mut app, Instant::now() + Duration::from_secs(10));
    assert!(app.shell.error.is_some());
    assert_eq!(names(&folder), before);

    // The open difficulty has unsaved edits.
    let scratch = Scratch::new("hs-diff-no-mixes-dirty");
    let folder = ranked_copy(&scratch);
    let before = names(&folder);

    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, folder.join(SOURCE));
    assert!(app.toggle_step_hit(0, 1250.0), "the edit lands");
    assert!(app.has_dirty_beatmap());
    let error = app.create_hitsound_diff_from_current().unwrap_err();
    assert!(error.starts_with("Save the difficulty first"), "{error}");
    assert_eq!(names(&folder), before, "nothing is written");
}

#[test]
fn delayed_capture_blocks_only_the_worker_and_creates_once() {
    for mode in [project::HsStarterMode::CustomOnly, project::HsStarterMode::Default12] {
        let scratch = Scratch::new("hs-create-locked");
        let folder = ranked_copy(&scratch);
        let mut app = Application::headless();
        app.shell.data_root = scratch.path("data");
        let guard = crate::original_snapshot::lock(&app.shell.data_root, &folder).unwrap();
        let before = names(&folder);
        app.begin_create_hitsound_diff(folder.join(SOURCE), mode).unwrap();
        assert!(app.begin_create_hitsound_diff(folder.join(SOURCE), mode).is_err());
        for _ in 0..5 {
            app.poll();
            assert!(app.is_busy());
        }
        assert_eq!(names(&folder), before);
        drop(guard);
        wait_until(&mut app, Instant::now() + Duration::from_secs(30));
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        assert!(app.doc_session.document.is_some());
        assert_eq!(names(&folder).difference(&before).count(), 1);
    }
}

#[test]
fn failed_snapshot_does_not_leave_starter_settings_for_the_next_attempt() {
    for existing in [false, true] {
        let scratch = Scratch::new("hs-late-failure");
        let folder = ranked_copy(&scratch);
        let target = folder.join("Trial.osu");
        let projects = scratch.path("projects");
        let data = scratch.path("blocked");
        std::fs::write(&data, b"not a directory").unwrap();
        let cancel = super::AtomicBool::new(false);
        let mut session = PathBuf::new();
        let mut before = None;
        let result = super::create_file(&data, &target, b"trial", &cancel, |path| {
            let mut proj = project::Project::load(&projects, None, path)?;
            session = proj.path().to_owned();
            if existing {
                let mut old = proj.settings.clone();
                old.zoom = Some(0.7);
                proj.save(old)?;
                before = Some(std::fs::read(&session).unwrap());
            }
            let mut settings = proj.settings.clone();
            settings.starter_mode = Some(project::HsStarterMode::Vst3Kit);
            Ok(Some((proj, settings)))
        });
        assert!(result.is_err());
        assert!(!target.exists());
        assert_eq!(std::fs::read(&session).ok().as_ref().map(Vec::len), before.as_ref().map(Vec::len));
        assert_eq!(std::fs::read(&session).ok(), before);
        assert_eq!(session.with_extension("offset-v2").exists(), existing);
        let good = scratch.path("retry-data");
        let _guard = crate::original_snapshot::writer(&good, &folder).unwrap();
        super::create_file(&good, &target, b"retry", &cancel, |path| {
            let proj = project::Project::load(&projects, None, path)?;
            let mut settings = proj.settings.clone();
            assert!(settings.starter_mode.is_none());
            settings.starter_mode = Some(project::HsStarterMode::Default12);
            Ok(Some((proj, settings)))
        })
        .unwrap();
        let saved = project::Project::load(&projects, None, &target.canonicalize().unwrap()).unwrap();
        assert_eq!(saved.settings.starter_mode, Some(project::HsStarterMode::Default12));
    }
}

#[test]
fn cancelling_configured_starter_preserves_concurrent_changes() {
    let scratch = Scratch::new("hs-late-cancel");
    let folder = ranked_copy(&scratch);
    let target = folder.join("Trial.osu");
    let projects = scratch.path("projects");
    let data = scratch.path("data");
    let cancel = super::AtomicBool::new(false);
    let mut session = PathBuf::new();
    let err = super::create_file(&data, &target, b"trial", &cancel, |path| {
        let proj = project::Project::load(&projects, None, path)?;
        session = proj.path().to_owned();
        let mut settings = proj.settings.clone();
        settings.starter_mode = Some(project::HsStarterMode::Vst3Kit);
        std::fs::write(path, b"external map").unwrap();
        cancel.store(true, super::Ordering::Relaxed);
        Ok(Some((proj, settings)))
    })
    .unwrap_err();
    assert!(err.contains("cancelled"));
    assert!(!session.exists());
    assert_eq!(std::fs::read(&target).unwrap(), b"external map");

    let mut proj = project::Project::load(&projects, None, &target.canonicalize().unwrap()).unwrap();
    let mut settings = proj.settings.clone();
    settings.starter_mode = Some(project::HsStarterMode::CustomOnly);
    let error = proj
        .save_and_finish(settings, || {
            std::fs::write(&session, b"external settings").unwrap();
            Err("snapshot failed".into())
        })
        .unwrap_err();
    assert!(error.contains("Could not safely restore"));
    assert_eq!(std::fs::read(session).unwrap(), b"external settings");
}

#[test]
fn cancelled_generate_releases_reservation_and_retry_opens_once() {
    let scratch = Scratch::new("generate-cancel");
    let folder = ranked_copy(&scratch);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, folder.join(SOURCE));
    let before = names(&folder);
    let guard = crate::original_snapshot::lock(&app.shell.data_root, &folder).unwrap();
    app.generate_hitsound_diff();
    app.poll();
    assert!(app.is_busy());
    app.cancel_job();
    drop(guard);
    let deadline = Instant::now() + Duration::from_secs(60);
    wait_until(&mut app, deadline);
    assert_eq!(names(&folder), before);
    app.shell.error = None;
    app.generate_hitsound_diff();
    wait_until(&mut app, deadline);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(names(&folder).difference(&before).count(), 1);
    assert!(app.take_created_difficulty());
    assert!(!app.take_created_difficulty());
}
fn names(folder: &Path) -> BTreeSet<String> {
    std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
}

/// Every moment's time and each hit with its volume, read the way the editor reads them.
fn played(path: &Path, folder_files: &[String]) -> Vec<(i64, Vec<(String, i32)>)> {
    let file = dawsu_osu_format::OsuFile::read(std::fs::read(path).unwrap()).file;
    let dawsu_hitsounding::Decompiled::Done(hits) = dawsu_hitsounding::decompile(&file, folder_files, &|| false, &mut |_, _| {}) else {
        panic!("decompile failed for {}", path.display());
    };
    let mut played: Vec<(i64, Vec<(String, i32)>)> = hits
        .moments()
        .iter()
        .map(|m| {
            let mut layers: Vec<(String, i32)> = m.hits().map(|h| (format!("{h:?}"), m.hit_volume(h))).collect();
            layers.sort();
            ((m.time().ms() * 1000.0).round() as i64, layers)
        })
        .collect();
    // In time order, whichever object plays a moment.
    played.sort();
    played
}

#[test]
fn generating_from_a_ranked_diff_writes_no_sample_files_and_plays_like_the_source() {
    let scratch = Scratch::new("hs-diff-no-mixes");
    let folder = ranked_copy(&scratch);
    let source = folder.join(SOURCE);
    let source_bytes = std::fs::read(&source).unwrap();
    let before = names(&folder);

    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, source.clone());
    let source_moments = app.document().unwrap().composer.hitsounds().moments().to_vec();
    let created = app.create_hitsound_diff_from_current().unwrap();

    assert_eq!(std::fs::read(&source).unwrap(), source_bytes, "the source diff stays byte-identical");
    let after = names(&folder);
    let added: Vec<&String> = after.difference(&before).collect();
    let created_name = created.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(added, vec![&created_name], "only the new .osu is written, no mixes or samples");

    let folder_files = crate::pending::sample_folder(&folder);
    assert_eq!(played(&created, &folder_files), played(&source, &folder_files), "the Hitsounds diff plays like the source");
    let file = dawsu_osu_format::OsuFile::read(std::fs::read(&created).unwrap()).file;
    assert_eq!(file.value("Metadata", "Version").as_deref(), Some("Hitsounds"));
    assert_eq!(file.value("Metadata", "BeatmapID").as_deref(), Some("0"));

    assert_centred_circles_only(&file);

    // Opened in the app, it is a Hitsounds diff that plays the source's moments.
    open(&mut app, created);
    let doc = app.document().unwrap();
    assert!(doc.hs_mode);
    let editor = |moments: &[dawsu_hitsounding::model::Moment]| {
        let mut out: Vec<(i64, Vec<(String, i32)>)> = moments
            .iter()
            .map(|m| {
                let mut layers: Vec<(String, i32)> = m.hits().map(|h| (format!("{h:?}"), m.hit_volume(h))).collect();
                layers.sort();
                (m.time().ms().round() as i64, layers)
            })
            .collect();
        out.sort();
        out
    };
    assert_eq!(editor(doc.composer.hitsounds().moments()), editor(&source_moments), "the editor reads the same moments");
}

/// Every hit object is a hit circle (type 1, no new combo) at the playfield centre.
fn assert_centred_circles_only(file: &dawsu_osu_format::OsuFile) {
    let objects = file.hit_objects();
    assert!(!objects.is_empty());
    for o in &objects {
        let text = file.line_text(o.line()).unwrap();
        assert!(matches!(o.kind(), dawsu_osu_format::ObjectKind::Circle), "only circles: {text}");
        assert_eq!((o.x(), o.y(), o.type_bits()), (256.0, 192.0, 1), "a centred circle, no new combo: {text}");
    }
    let times: Vec<f64> = objects.iter().map(|o| o.time()).collect();
    assert!(times.windows(2).all(|w| w[0] <= w[1]), "circles are in time order: {times:?}");
}

const SLIDERS: &str = "osu file format v14\r\n\r\n[General]\r\nAudioFilename: audio.mp3\r\nSampleSet: Soft\r\nMode: 0\r\n\r\n\
[Metadata]\r\nTitle:Song\r\nArtist:Artist\r\nCreator:Mapper\r\nVersion:Insane\r\nBeatmapID:77\r\n\r\n\
[Difficulty]\r\nHPDrainRate:5\r\nCircleSize:4\r\nOverallDifficulty:7\r\nApproachRate:9\r\nSliderMultiplier:1\r\nSliderTickRate:1\r\n\r\n\
[TimingPoints]\r\n0,500,4,2,1,70,1,0\r\n4800,-100,4,1,2,45,0,0\r\n7500,-100,4,3,0,85,0,0\r\n8800,-100,4,2,1,60,0,0\r\n\r\n\
[HitObjects]\r\n\
256,192,3000,5,2,0:0:0:0:\r\n\
100,100,4000,6,0,L|200:100,3,100,2|8|4|0,1:2|2:3:2:60|0:0|3:0,0:0:0:0:\r\n\
300,300,6000,2,8,B|350:300,1,100,,,2:3:2:70:clap-custom.wav\r\n\
256,192,7000,12,4,8000,1:0:0:0:\r\n\
50,50,8500,5,8,2:2:0:0:\r\n\
400,200,9000,1,2,0:0:0:0:\r\n\
120,80,9000,1,8,3:0:0:0:\r\n";

#[test]
fn generated_diff_is_centred_circles_with_each_moment_of_sliders_and_spinners() {
    let scratch = Scratch::new("hs-diff-circles");
    let folder = ranked_copy(&scratch);
    for name in ["normal-hitclap2.wav", "drum-hitwhistle2.wav", "soft-hitfinish2.wav"] {
        std::fs::write(folder.join(name), WAV).unwrap();
    }
    let source = folder.join("Artist - Song (Mapper) [Insane].osu");
    std::fs::write(&source, SLIDERS).unwrap();
    let before = names(&folder);

    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, source.clone());
    let created = app.create_hitsound_diff_from_current().unwrap();

    assert_eq!(std::fs::read(&source).unwrap(), SLIDERS.as_bytes(), "the source diff stays byte-identical");
    let after = names(&folder);
    let added: Vec<&String> = after.difference(&before).collect();
    let created_name = created.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(added, vec![&created_name], "only the new .osu is written, no mixes or samples");

    let file = dawsu_osu_format::OsuFile::read(std::fs::read(&created).unwrap()).file;
    assert_centred_circles_only(&file);
    // One circle per moment: a circle, 4 edges of the 3-slide slider, 2 edges of the other,
    // the spinner end, a circle, and both circles at 9000.
    let times: Vec<f64> = file.hit_objects().iter().map(|o| o.time()).collect();
    assert_eq!(times, vec![3000.0, 4000.0, 4500.0, 5000.0, 5500.0, 6000.0, 6500.0, 8000.0, 8500.0, 9000.0, 9000.0]);
    let source_file = dawsu_osu_format::OsuFile::read(SLIDERS.as_bytes().to_vec()).file;
    assert_eq!(file.value("General", "StackLeniency").as_deref(), Some("0"), "generated hitsound diff disables stacking");
    let tp_lines = |f: &dawsu_osu_format::OsuFile| -> Vec<Option<String>> { f.timing_points().iter().map(|tp| f.line_text(tp.line())).collect() };
    assert_eq!(tp_lines(&file), tp_lines(&source_file), "timing points are kept byte-for-byte");

    let folder_files = crate::pending::sample_folder(&folder);
    assert_eq!(played(&created, &folder_files), played(&source, &folder_files), "each moment plays the source's hits at its volume");
}
