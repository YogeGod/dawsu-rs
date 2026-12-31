use super::*;

#[test]
fn cancelled_publish_reports_a_sample_it_could_not_remove() {
    let scratch = dawsu_test_support::Scratch::new("mix-rollback-report");
    let first = scratch.path("first.wav");
    let second = scratch.path("second.wav");
    let staged = [
        StagedMix { path: first.clone(), wav: vec![1], reuse: false, overwrite_digest: None, index: None, notes: MixNotes::default(), default_copy: None },
        StagedMix { path: second.clone(), wav: vec![2], reuse: false, overwrite_digest: None, index: None, notes: MixNotes::default(), default_copy: None },
    ];
    let result = publish(&staged, None, &|| {
        if !first.exists() {
            return false;
        }
        fs::write(&first, b"externally edited").unwrap();
        true
    });
    let error = result.err().expect("publishing was cancelled");
    assert!(error.contains("cancelled"), "{error}");
    assert!(error.contains("first.wav"), "{error}");
    assert_eq!(fs::read(first).unwrap(), b"externally edited");
    assert!(!second.exists());
}

/// The check after a write must see that a new file changes a hit that took that sound from the
/// skin, so only a hit with a mix finds it.
#[test]
fn a_new_file_that_another_hit_would_play_is_not_expected() {
    let map = "osu file format v14\n[General]\nMode:0\nSampleSet:Soft\n[TimingPoints]\n0,500,4,2,1,80,1,0\n[HitObjects]\n";
    let objects = "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n";
    let Decompiled::Done(hits) = decompile(&OsuFile::read(format!("{map}{objects}").into_bytes()).file, &[], &|| false, &mut |_, _| {}) else { panic!() };
    let blank = [StagedMix::indexed_bytes(Path::new("map"), "soft-hitnormal.wav", 1, crate::STANDARD_SILENT_WAV.to_vec())];
    let place = |id| mix_place(hits.moment(MomentId(id)).place()).unwrap();
    let hitnormal = dawsu_hitsounding::rules::read_sample_file_name("soft-hitnormal.wav").unwrap();
    for (places, found) in [(BTreeSet::from([place(0)]), false), (BTreeSet::from([place(0), place(1)]), true)] {
        let mut expected = hits.clone();
        stage::add_new_files(&mut expected, &places, blank.iter());
        let source = &expected.lane(&hitnormal).unwrap().source;
        assert_eq!(*source == dawsu_hitsounding::LaneSource::File("soft-hitnormal.wav".into()), found, "{source:?}");
    }
}

#[test]
fn a_mix_never_takes_a_pending_only_index_or_name() {
    let scratch = dawsu_test_support::Scratch::new("mix-skips-pending");
    let root = scratch.path("mapset");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("normal-hitnormal2.wav"), [0]).unwrap();
    let mut pending = Pending::for_mapset(&scratch.path("data"), &root);
    pending.add("soft-hitclap3.wav", &[1]).unwrap();
    // Another window's claim for the same mapset counts too.
    let mut other = Pending::for_mapset(&scratch.path("data"), &root);
    other.add("drum-hitfinish4.wav", &[2]).unwrap();
    let mut indexes = read_indexed_mixes(&root, &OsuFile::read(Vec::new()).file, &[], 2, &pending, BTreeMap::new()).unwrap();
    assert_eq!(indexes.reserve().unwrap(), 5);
    let names = reserved_mix_names(&root, &[], &pending).unwrap();
    assert!(names.contains("soft-hitclap3.wav") && names.contains("drum-hitfinish4.wav"));
    // Publishing checks the mapset alone, so a pending file never blocks its own write.
    assert!(!occupied_indexes(&root, &Pending::default()).unwrap().contains(&3));
}

#[test]
fn a_rollback_keeps_the_ledger_entry_of_a_file_it_could_not_remove() {
    let scratch = dawsu_test_support::Scratch::new("mix-rollback-locked");
    let root = scratch.path("mapset");
    fs::create_dir(&root).unwrap();
    let ledger = Pending::for_mapset(&scratch.path("data"), &root).ledger().unwrap();
    let staged = [
        StagedMix::pending_with_overwrite(&root, "dawsu-mix-a-1.wav", vec![1], false),
        StagedMix::pending_with_overwrite(&root, "dawsu-mix-b-1.wav", vec![2], false),
    ];
    let publication = publish(&staged, Some(&ledger), &|| false).unwrap();
    // One file can't be removed: it stays, and so does its entry, so a cleanup can retry it.
    // Windows: another program holds it open without sharing deletion. Unix: the file can't be
    // read, so the rollback can't confirm it is still ours (a read-only folder would keep both).
    let locked = &staged[0].path;
    #[cfg(windows)]
    let holder = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new().read(true).share_mode(1).open(locked).unwrap()
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(locked, fs::Permissions::from_mode(0o000)).unwrap();
    }
    drop(publication);
    #[cfg(windows)]
    drop(holder);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(locked, fs::Permissions::from_mode(0o644)).unwrap();
    }
    assert!(locked.exists(), "locked stays");
    assert!(!staged[1].path.exists(), "the other goes");
    let names: Vec<_> = ledger.entries().unwrap().into_iter().map(|entry| entry.name).collect();
    assert_eq!(names, ["dawsu-mix-a-1.wav"]);
}

#[test]
fn a_rollback_keeps_an_entry_the_ledger_had_before_the_publish() {
    let scratch = dawsu_test_support::Scratch::new("mix-rollback-earlier-entry");
    let root = scratch.path("mapset");
    fs::create_dir(&root).unwrap();
    let ledger = Pending::for_mapset(&scratch.path("data"), &root).ledger().unwrap();
    // The ledger already lists c.wav from an earlier write; this publish lists it again and
    // then fails on its second file.
    ledger.add(&[crate::pending::PendingSample { name: "c.wav".into(), sha256: sha256_hex(&[7]) }]).unwrap();
    let staged = [StagedMix::pending_with_overwrite(&root, "c.wav", vec![3], false), StagedMix::pending_with_overwrite(&root, "c.wav", vec![3], false)];
    assert!(publish(&staged, Some(&ledger), &|| false).is_err());
    let entries: Vec<_> = ledger.entries().unwrap().into_iter().map(|entry| (entry.name, entry.sha256)).collect();
    assert_eq!(entries, [("c.wav".to_string(), sha256_hex(&[7]))], "the earlier entry is back as it was");
    assert!(!root.join("c.wav").exists());
}

#[test]
fn publish_refuses_one_index_file_for_two_sounds() {
    let scratch = dawsu_test_support::Scratch::new("mix-index-twice");
    let path = scratch.path("normal-hitnormal2.wav");
    let mix = |wav: u8, reuse: bool| StagedMix {
        path: path.clone(),
        wav: vec![wav],
        reuse,
        overwrite_digest: None,
        index: Some(2),
        notes: MixNotes::default(),
        default_copy: None,
    };
    for staged in [[mix(1, false), mix(2, false)], [mix(1, false), mix(1, false)]] {
        let error = publish(&staged, None, &|| false).err().expect("refused");
        assert!(error.contains("Sample index 2 would hold two different sounds"), "{error}");
        assert!(!path.exists(), "nothing is written");
    }
}

#[test]
fn staged_mix_preview_uses_the_same_pcm_without_opening_its_output_path() {
    let clip = AudioClip { samples: vec![0.25], channels: 1, sample_rate: dawsu_export::mixdown::MIX_SAMPLE_RATE };
    let wav = dawsu_export::mixdown::render(
        vec![ScheduledSound { at_ms: 0.0, end_ms: None, clip: std::sync::Arc::new(clip), gain: 0.5, strip_id: 0, shape: Default::default() }],
        &|| false,
    )
    .unwrap();
    let staged = StagedMix { path: PathBuf::new(), wav, reuse: false, overwrite_digest: None, index: None, notes: MixNotes::default(), default_copy: None };
    let preview = staged.clip();
    assert_eq!(preview.samples, [0.125, 0.125]);
    assert_eq!(preview.channels, dawsu_export::mixdown::MIX_CHANNELS);
    assert_eq!(preview.sample_rate, dawsu_export::mixdown::MIX_SAMPLE_RATE);
}

/// Export with pair samples for one circle at 1000 ms holding `layers`, in a folder with `files`.
fn pair_export(
    scratch: &dawsu_test_support::Scratch,
    files: &[(&str, Vec<u8>)],
    layers: &[(SampleIdentity, i32)],
    previous: &[String],
) -> (OsuFile, Vec<StagedMix>) {
    let map = scratch.path("Artist - Song (Mapper) [Hard].osu");
    fs::write(
        &map,
        b"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:0:50:\n",
    )
    .unwrap();
    for (name, wav) in files {
        fs::write(scratch.path(name), wav).unwrap();
    }
    let mut document = crate::Document::read(&map).unwrap();
    document.composer.apply("Hits", |h| h.set_moment_state(MomentId(0), 50, layers.iter().cloned()));
    let hits = document.composer.hitsounds();
    let dawsu_hitsounding::generate::GenerateOutcome::Planned { file, problems, .. } =
        dawsu_hitsounding::generate::generate(hits, &document.file, "source.osu", &[], &|| false, &mut |_, _| {})
    else {
        panic!("Generate planned nothing");
    };
    let settings = ExportSettings { pair_samples: true, ..ExportSettings::default() };
    let (file, mixes) =
        stage_in_file(hits, file, &problems, map.parent().unwrap(), &[], Some(&settings), previous, 2, MixFormat::Wav16, &Pending::default(), &|| false)
            .unwrap();
    (file, mixes.staged)
}

/// Copy's mixes (no export settings): Save's per-role rule (Yoge 2026-11-20) holds for Export
/// too, so osu!'s editor still shows the circle's Finish.
#[test]
#[allow(clippy::disallowed_methods)]
fn copy_mixes_a_hitnormal_and_a_finish_per_role_and_keeps_the_finish_flag() {
    let scratch = dawsu_test_support::Scratch::new("copy-mix-per-role");
    let map = scratch.path("Artist - Song (Mapper) [Hard].osu");
    fs::write(
        &map,
        b"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,2,0,75,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
    )
    .unwrap();
    fs::write(scratch.path("soft-hitnormal3.wav"), tiny_wav(4096)).unwrap();
    fs::write(scratch.path("normal-hitfinish3.wav"), tiny_wav(8192)).unwrap();
    let normal = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(3) };
    let finish = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Finish), index: CustomIndex::new(3) };
    let mut document = crate::Document::read(&map).unwrap();
    document.composer.apply("Hits", |h| h.set_moment_state(MomentId(0), 75, [(normal, 75), (finish, 41)]));
    let hits = document.composer.hitsounds();
    let Compiled::Done { file, problems } = compile(&document.file, hits, Placement::GreenLines, &|| false, &mut |_, _| {}) else {
        panic!("cancelled");
    };
    assert!(matches!(problems.as_slice(), [SaveProblem { kind: ProblemKind::NeedsSampleMix(_), .. }]), "{problems:?}");
    let expected = fs::read(&map).unwrap();
    let (file, mixes) = stage_in_file_with_options(
        hits,
        None,
        file,
        &problems,
        map.parent().unwrap(),
        Path::new(""),
        &expected,
        Placement::GreenLines,
        &[],
        None,
        &[],
        100,
        MixFormat::Wav16,
        &Pending::default(),
        false,
        crate::export_manifest::SingleSampleFormat::default(),
        &BTreeMap::new(),
        Silence::by_sounds(&crate::SilentHitnormals::All),
        &|| false,
    )
    .unwrap();
    let mut names = staged_names(&mixes.staged);
    names.sort();
    assert_eq!(names, ["normal-hitfinish100.wav", "soft-hitnormal100.wav"], "one file per role, not one fused file");
    let circle = String::from_utf8(file.to_bytes()).unwrap().lines().last().unwrap().to_string();
    let fields: Vec<&str> = circle.split(',').collect();
    assert_eq!(fields[4].parse::<i32>().unwrap() & 4, 4, "the Finish flag stays: {circle}");
    let sample: Vec<&str> = fields[5].split(':').collect();
    // The edited hitnormal writes Soft explicitly. Its additions are Normal.
    assert_eq!((sample[0], sample[1], sample[2]), ("2", "1", "100"), "{circle}");
    assert!(!circle.contains(PREFIX), "{circle}");
}

fn tiny_wav(frame: i16) -> Vec<u8> {
    dawsu_test_support::wav16(48_000, 1, &[frame])
}

fn clap(set: SampleSet, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(index) }
}

fn staged_names(staged: &[StagedMix]) -> Vec<String> {
    staged.iter().map(|mix| mix.path.file_name().unwrap().to_string_lossy().into_owned()).collect()
}

#[test]
#[allow(clippy::disallowed_methods)]
fn pair_samples_export_of_a_clap_only_moment_writes_a_blank_and_clap() {
    let scratch = dawsu_test_support::Scratch::new("pair-clap-only");
    let claps = [(clap(SampleSet::Soft, 3), 50), (clap(SampleSet::Drum, 4), 40)];
    let (file, staged) = pair_export(&scratch, &[("soft-hitclap3.wav", tiny_wav(4096)), ("drum-hitclap4.wav", tiny_wav(8192))], &claps, &[]);
    let names = staged_names(&staged);
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names[1].ends_with("-hitclap2.wav"), "{names:?}");
    assert_eq!(names[0], "normal-hitnormal2.wav");
    assert_eq!(staged[0].wav, crate::STANDARD_SILENT_WAV);
    assert_eq!(file.hit_objects()[0].hit_sample().unwrap().index, 2);
    let hitnormal_at_2 = dawsu_osu_format::list_folder(&scratch.path("")).unwrap().iter().any(|name| name.ends_with("-hitnormal2.wav"));
    assert!(!hitnormal_at_2);
    let objects = file.hit_objects();
    let sample = objects[0].hit_sample().unwrap();
    assert!(matches!(sample.normal_set, 0 | 1), "{sample:?}");
}

/// A previous blank replaced with a real hitnormal must not be reused.
#[test]
fn pair_samples_export_skips_an_index_with_a_hitnormal_file() {
    let claps = [(clap(SampleSet::Soft, 3), 50), (clap(SampleSet::Drum, 4), 40)];
    let inputs = [("soft-hitclap3.wav", tiny_wav(4096)), ("drum-hitclap4.wav", tiny_wav(8192))];
    let first = dawsu_test_support::Scratch::new("pair-clap-render");
    let (_, staged) = pair_export(&first, &inputs, &claps, &[]);
    let previous = staged_names(&staged);
    let mut files = inputs.to_vec();
    files.extend(previous.iter().zip(&staged).map(|(name, mix)| (name.as_str(), mix.wav.clone())));

    let reused = dawsu_test_support::Scratch::new("pair-clap-reuse");
    let (file, staged) = pair_export(&reused, &files, &claps, &previous);
    assert_eq!(file.hit_objects()[0].hit_sample().unwrap().index, 2, "the earlier clap is reused");
    assert!(staged[0].reuse);

    files[inputs.len()].1 = tiny_wav(1024);
    let blocked = dawsu_test_support::Scratch::new("pair-clap-hitnormal");
    let (file, staged) = pair_export(&blocked, &files, &claps, &previous);
    assert_eq!(file.hit_objects()[0].hit_sample().unwrap().index, 5);
    assert_eq!(staged_names(&staged).len(), 2);
    assert!(!staged[0].reuse);
}

/// P3-03 C1: Copy's refusal rule (`can_render`) and the integrity check's blocking rule
/// (`problem_is_mixable`) are one rule, pinned here as a literal table.
#[test]
fn can_render_and_problem_is_mixable_agree() {
    let file = OsuFile::read(b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n100,100,2000,2,0,L|300:100,1,200\r\n256,192,3000,12,0,3500,0:0:0:0:\r\n".to_vec()).file;
    let Decompiled::Done(hits) = decompile(&file, &[], &|| false, &mut |_, _| {}) else {
        panic!("decompile failed");
    };
    let place = |want: fn(&Place) -> bool| hits.moments().iter().map(|m| m.place()).find(want).unwrap();
    let circle = place(|p| matches!(p, Place::Circle(_)));
    let node = place(|p| matches!(p, Place::SliderNode { .. }));
    let spinner = place(|p| matches!(p, Place::SpinnerEnd(_)));
    let mix = ProblemKind::NeedsSampleMix(vec![(clap(SampleSet::Soft, 1), 50)]);
    // (place, kind, placement, mixable)
    let table = [
        (circle, mix.clone(), Placement::GreenLines, true),
        (circle, mix.clone(), Placement::OnObjects, true),
        (spinner, mix.clone(), Placement::GreenLines, true),
        (spinner, mix.clone(), Placement::OnObjects, true),
        (node, mix.clone(), Placement::GreenLines, true),
        (node, mix.clone(), Placement::OnObjects, false),
        (Place::NoObject, mix.clone(), Placement::GreenLines, false),
        (circle, ProblemKind::NeedsSampleMix(Vec::new()), Placement::GreenLines, false),
        (circle, ProblemKind::LookupWindowTaken, Placement::GreenLines, false),
        (node, ProblemKind::BodyVolumeNeedsHead, Placement::GreenLines, false),
        (circle, ProblemKind::NeedsGreenLine, Placement::OnObjects, false),
        (circle, ProblemKind::LineRefused, Placement::GreenLines, false),
        (circle, ProblemKind::NoObject, Placement::GreenLines, false),
        (circle, ProblemKind::SliderSoundOnHit(clap(SampleSet::Soft, 1)), Placement::GreenLines, false),
    ];
    for (place, kind, placement, mixable) in table {
        let problem = SaveProblem { time: dawsu_foundation::SongTime::from_ms(1000.0), place, kind };
        assert_eq!(can_render(&problem, placement), mixable, "can_render {problem:?} {placement:?}");
        assert_eq!(dawsu_hitsounding::compile::problem_is_mixable(&problem, placement), mixable, "problem_is_mixable {problem:?} {placement:?}");
    }
}
