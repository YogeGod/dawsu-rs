use super::*;
use std::time::Instant;

#[test]
fn a_lane_keeps_its_sound_when_the_first_of_two_samples_cannot_be_read() {
    let scratch = dawsu_test_support::Scratch::new("import-first-unreadable");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40".to_vec();
    std::fs::write(folder.join("kick.wav"), &wav).unwrap();
    *wav.last_mut().unwrap() = 0x20;
    let snare = scratch.path("snare.wav");
    std::fs::write(&snare, &wav).unwrap();
    let map = folder.join("Test - Import (Me) [Hard].osu");
    let text = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Test\nTitle:Import\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:kick.wav\n";
    std::fs::write(&map, text).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.document().is_none() || app.is_busy() || app.is_shared_base_scanning() {
        app.poll();
        assert!(Instant::now() < deadline, "the map did not open: {:?}", app.error());
        std::thread::sleep(Duration::from_millis(5));
    }
    let kick = SampleIdentity::File("kick.wav".into());
    let lanes = app.document().unwrap().composer.lanes.clone();
    app.set_active_lane(lanes.iter().position(|l| *l == kick).unwrap());

    let map = app.document().unwrap().path.clone();
    let job = StageJob::done(vec![Err("broken.wav could not be read".into()), Ok(snare)]);
    let mut browser = Browser::default();
    let generation = app.document_generation();
    browser.pending_imports.push(PendingImport { map, generation, files: vec![], then: ImportThen::AddLanes { replace: Some(kick.clone()) }, job });
    poll(&egui::Context::default(), &mut app, &mut browser);

    let composer = &app.document().unwrap().composer;
    assert!(composer.hitsounds().moments()[0].has_hit(&kick), "the lane keeps its sound");
    assert_eq!(composer.lanes.len(), lanes.len() + 1, "the second sample is a new lane");
}

/// A 48 kHz mono file with `lead` silent frames, so "Start at hit" has a worker cut it.
fn late_wav(lead: usize) -> Vec<u8> {
    let pcm: Vec<i16> = (0..lead).map(|_| 0).chain((0..2_000).map(|i| if i % 40 < 20 { 9_000 } else { -9_000 })).collect();
    dawsu_test_support::wav16(48_000, 1, &pcm)
}

fn open_map(scratch: &dawsu_test_support::Scratch) -> (Application, PathBuf) {
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("Test - Import (Me) [Hard].osu");
    let text = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Test\nTitle:Import\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    std::fs::write(&map, text).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    wait_open(&mut app, 0);
    let map = app.document().unwrap().path.clone();
    (app, map)
}

fn wait_open(app: &mut Application, before: u64) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.document().is_none() || app.document_generation() == before || app.is_busy() || app.is_shared_base_scanning() {
        app.poll();
        assert!(Instant::now() < deadline, "the map did not open: {:?}", app.error());
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn land(app: &mut Application, browser: &mut Browser) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !browser.pending_imports.is_empty() {
        poll(&egui::Context::default(), app, browser);
        assert!(Instant::now() < deadline, "the import never landed");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_sample_still_being_cut_does_not_land_in_a_reopened_difficulty_or_after_its_file_changed() {
    // The difficulty is opened again meanwhile.
    {
        let scratch = dawsu_test_support::Scratch::new("import-reopened");
        let (mut app, map) = open_map(&scratch);
        let late = scratch.path("late.wav");
        std::fs::write(&late, late_wav(4_800)).unwrap();
        let lanes = app.document().unwrap().composer.lanes.len();
        let mut browser = Browser::default();
        queue(&mut app, &mut browser, map.clone(), vec![ImportSource { path: late.clone(), trim: true }], ImportThen::AddLane);
        assert!(!browser.pending_imports.is_empty(), "a worker cuts it");
        let before = app.document_generation();
        app.request_open(map.clone());
        wait_open(&mut app, before);
        land(&mut app, &mut browser);
        assert_eq!(app.document().unwrap().composer.lanes.len(), lanes, "the sample was for the difficulty before the reopen");
        assert!(app.error().is_some(), "the mapper is told");

        app.set_error(None);
        queue(&mut app, &mut browser, map, vec![ImportSource { path: late, trim: true }], ImportThen::AddLane);
        land(&mut app, &mut browser);
        assert_eq!(app.document().unwrap().composer.lanes.len(), lanes + 1, "adding it again works");
    }

    // The file changes meanwhile.
    {
        let scratch = dawsu_test_support::Scratch::new("import-file-changed");
        let (mut app, map) = open_map(&scratch);
        let late = scratch.path("late.wav");
        std::fs::write(&late, late_wav(4_800)).unwrap();
        let lanes = app.document().unwrap().composer.lanes.len();
        let mut browser = Browser::default();
        queue(&mut app, &mut browser, map, vec![ImportSource { path: late.clone(), trim: true }], ImportThen::AddLane);
        std::fs::write(&late, late_wav(9_600)).unwrap();
        land(&mut app, &mut browser);
        assert_eq!(app.document().unwrap().composer.lanes.len(), lanes);
        assert!(app.error().is_some_and(|e| e.contains("late.wav")), "{:?}", app.error());
    }
}
