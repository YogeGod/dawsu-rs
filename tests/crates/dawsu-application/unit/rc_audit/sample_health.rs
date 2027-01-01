use super::*;
use std::time::Duration;
#[test]
fn only_circle_and_slider_head_trigger_mp3_and_delay() {
    let file = OsuFile::read(
        b"osu file format v14\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n\
            256,192,1000,2,0,L|356:192,2,100,0|0|0,1:0|2:0|3:0,1:0:1:0:\n\
            256,192,3000,8,0,4000,2:0:2:0:\n256,192,5000,1,0,1:0:2:0:\n"
            .to_vec(),
    )
    .file;
    let names = ["normal-hitnormal", "soft-hitnormal", "drum-hitnormal", "normal-sliderslide", "soft-hitnormal2", "normal-hitnormal2"];
    let listing: Vec<_> = names.map(|n| format!("{n}.mp3")).into();
    let Decompiled::Done(hits) = decompile(&file, &listing, &|| false, &mut |_, _| {}) else { panic!() };
    let mut uses = Uses::new();
    collect(&mut uses, &hits, &file);
    for (i, name) in listing.iter().enumerate() {
        let mut r = sample_checks::inspect_pcm(name, &[0.4; 2400], 48000, 1, 4844, false);
        r.issues.push(Issue::Mp3ActiveHitsound);
        let mut rows = vec![];
        health(&mut rows, &(r, Some((5, 5))), &uses[name]);
        assert_eq!(rows.len(), if i == 0 || i == 5 { 2 } else { 0 }, "{name}");
    }
}
#[test]
fn the_check_takes_the_open_map_from_memory_and_only_maps_of_its_own_folder() {
    // A map in a subfolder does not belong to the mapset.
    let scratch = dawsu_test_support::Scratch::new("rc-backup");
    let path = scratch.path("test.osu");
    let root = path.parent().unwrap();
    let map = "osu file format v14\n[Metadata]\nVersion:Hard\n[HitObjects]\n256,192,1000,1,0,1:0:1:0:\n";
    fs::write(&path, map).unwrap();
    fs::create_dir(root.join("backup")).unwrap();
    fs::write(root.join("backup/hs.osu"), map.replace("Hard", "Hitsounds")).unwrap();
    let doc = crate::Document::read(&path).unwrap();
    assert!(scan(root, &path, &doc.file, doc.composer.hitsounds(), &doc.pending, &mut Cache::new(), &|| false).is_empty());
    assert!(!disk_state(root).contains_key("backup/hs.osu"));

    // The open map has changed on disk. Windows does not care about upper and lower case.
    if cfg!(windows) {
        let scratch = dawsu_test_support::Scratch::new("rc-case");
        let path = scratch.path("test.osu");
        let root = path.parent().unwrap();
        let map = "osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[HitObjects]\n256,192,1000,1,0,1:0:1:0:\n";
        fs::write(&path, map).unwrap();
        let doc = crate::Document::read(&path).unwrap();
        fs::write(&path, map.replace("Mode:0", "Mode:3")).unwrap();
        assert!(scan(root, &root.join("TEST.OSU"), &doc.file, doc.composer.hitsounds(), &doc.pending, &mut Cache::new(), &|| false).is_empty());
    }

    // A difficulty of another mode cannot be checked, and the report says so.
    let scratch = dawsu_test_support::Scratch::new("rc-other-mode");
    let path = scratch.path("test.osu");
    let root = path.parent().unwrap();
    let map = "osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:1:0:\n";
    fs::write(&path, map).unwrap();
    fs::write(root.join("other.osu"), map.replace("Mode:0", "Mode:3")).unwrap();
    let doc = crate::Document::read(&path).unwrap();
    assert!(scan(root, &path, &doc.file, doc.composer.hitsounds(), &doc.pending, &mut Cache::new(), &|| true).is_empty());
    let rows = scan(root, &path, &doc.file, doc.composer.hitsounds(), &doc.pending, &mut Cache::new(), &|| false);
    assert!(rows.iter().any(|r| r.dawsu_only && r.message.contains("other.osu") && r.time.is_none()));
}

#[test]
fn changed_and_deleted_samples_are_rechecked() {
    let scratch = dawsu_test_support::Scratch::new("rc-replace");
    let path = scratch.path("test.osu");
    let root = path.parent().unwrap();
    let bytes =
        b"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,3,80,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:3:0:\n";
    fs::write(&path, bytes).unwrap();
    let sample = root.join("normal-hitnormal3.wav");
    fs::write(&sample, b"broken").unwrap();
    fs::write(root.join("unused.wav"), b"broken").unwrap();
    let doc = crate::Document::read(&path).unwrap();
    let mut cache = Cache::new();
    let mut check = || scan(root, &path, &doc.file, doc.composer.hitsounds(), &doc.pending, &mut cache, &|| false);
    let first = check();
    assert_eq!(first.len(), 1);
    assert!(first[0].message.contains("Error checking"));
    std::thread::sleep(Duration::from_millis(35));
    fs::write(&sample, sample_checks::encode_pcm16_wav(&[0.4; 2400], 48000, 1).unwrap()).unwrap();
    assert!(check().is_empty());
    fs::write(&sample, b"broken again").unwrap();
    assert_eq!(check().len(), 1);
    fs::remove_file(&sample).unwrap();
    assert!(check().is_empty());
    assert!(cache.is_empty());
}
#[test]
fn each_sample_problem_is_reported_as_serious_as_it_is() {
    use Level::*;
    for (issue, level, local) in [
        (Issue::TooShort { duration_ms: 24. }, Problem, false),
        (Issue::Mp3ActiveHitsound, Problem, false),
        (Issue::NonStandardSilence { bytes: 500 }, Problem, false),
        (Issue::SilentChannel { side: "left" }, Warning, false),
        (Issue::StereoImbalance { ratio: 2., louder: "right" }, Minor, false),
        (Issue::TruePeakHot { true_peak_dbtp: 1. }, Warning, true),
        (Issue::TooSmallForStable { bytes: 500 }, Warning, true),
        (Issue::SampleRateTooHigh { hz: 96000 }, Warning, true),
        (Issue::Unreadable, Warning, false),
    ] {
        let mut r = sample_checks::inspect_pcm("a.wav", &[0.4; 2400], 48000, 1, 4844, true);
        r.issues = vec![issue];
        let mut rows = vec![];
        health(&mut rows, &(r, None), &[Usage { active_edge: true, ..Default::default() }]);
        assert_eq!((rows[0].level, rows[0].dawsu_only), (level, local));
    }
    for (delay, level) in [((1, 1), Minor), ((4, 4), Minor), ((5, 4), Warning), ((5, 5), Problem)] {
        let r = sample_checks::inspect_pcm("a.wav", &[0.4; 2400], 48000, 1, 4844, true);
        let mut rows = vec![];
        health(&mut rows, &(r, Some(delay)), &[Usage { active_edge: true, ..Default::default() }]);
        assert_eq!(rows[0].level, level);
    }

    // Almost silent: a problem of the file here, but not for the editor's audio.
    for peak in [0., 0.0099, 0.01] {
        let r = sample_checks::inspect_pcm("quiet.wav", &[peak; 2400], 48000, 1, 4844, true);
        assert_eq!(r.is_healthy(), peak != 0.);
        let mut rows = vec![];
        health(&mut rows, &(r, None), &[]);
        assert_eq!(rows.len(), usize::from(peak < 0.01));
    }

    // Uneven channels give only a stereo notice.
    let samples = [0.25, 0.1].repeat(4800);
    let report = sample_checks::inspect_pcm("stereo.wav", &samples, 48000, 2, 19244, true);
    assert!(matches!(report.issues.as_slice(), [Issue::StereoImbalance { .. }]));
}
#[test]
fn names_and_density() {
    for name in ["Hit Sounds", "_hs_", "HiT more SOUND"] {
        assert_eq!(stray(name, true).unwrap().level, Level::Problem)
    }
    assert!(stray("HS", true).unwrap().dawsu_only);
    assert!(stray("Hard", false).unwrap().dawsu_only);
    assert!(stray("Hard", true).is_none());
    let mut usage = Usage { first: 0., drain: 200000., times: vec![0.; 6], active_edge: false };
    assert!(!usage.frequent(2.));
    usage.times.push(0.);
    assert!(usage.frequent(2.));
    usage.times = vec![0., 100000.];
    assert!(!usage.frequent(2.));
    usage.drain = 20000.;
    assert!(usage.frequent(2.));
}
