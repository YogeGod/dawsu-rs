#[test]
fn export_leaves_out_a_removed_lane_and_its_hits() {
    let scratch = Scratch::new("export-removed-lane");
    let header = "osu file format v14\n[General]\nMode:0\n[Metadata]\nArtist:Artist\nTitle:Title\nCreator:Mapper\nVersion:Test\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n";
    let source = scratch.path("source.osu");
    let target = scratch.path("target.osu");
    // A finish on the map's own normal-hitfinish.wav, and a whistle.
    std::fs::write(&source, format!("{header}256,192,1000,1,4,1:0:1:0:\n256,192,1500,1,2,0:0:0:0:\n")).unwrap();
    std::fs::write(&target, format!("{header}100,100,1000,1,0,0:0:0:0:\n100,100,1500,1,0,0:0:0:0:\n")).unwrap();
    std::fs::write(scratch.path("normal-hitfinish.wav"), b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40")
        .unwrap();
    let mut app = opened(&source.canonicalize().unwrap());
    let lane = dawsu_hitsounding::rules::read_sample_file_name("normal-hitfinish.wav").unwrap();
    let path = app.document().unwrap().path.clone();
    let revision = app.document().unwrap().composer.history.version();
    app.delete_lane(&path, &lane, revision).unwrap();
    let options = ExportOptions { targets: vec![target.canonicalize().unwrap()], ..ExportOptions::default() };
    app.request_export_preview(options).unwrap();
    wait_preview(&mut app);
    let status = app.export_status();
    assert_eq!(status.error, None);
    let preview = status.preview.expect("a finished preview");
    let written = String::from_utf8(preview.plan.files[0].file.to_bytes()).unwrap();
    assert!(written.contains("100,100,1000,1,0,"), "no finish at 1000: {written}");
    assert!(written.contains("100,100,1500,1,2,"), "the whistle stays: {written}");
    assert!(preview.plan.mixes.is_empty());
}

#[test]
fn export_with_ogg_vorbis_and_wav32f_stages_publishes_and_reuses_mixes() {
    let (scratch, source, target, _) = mixed_mapset("export-mix-formats");
    for (name, value) in [("one.wav", 8192), ("two.wav", 16384)] {
        std::fs::write(scratch.path(name), wav16(48_000, 1, &[value; 2048])).unwrap();
    }
    let mut app = opened(&source);

    // 1. Ogg Vorbis: stages .ogg, publishes, decodes cleanly, and re-export reuses it.
    let ogg_opts = ExportOptions { targets: vec![target.clone()], mix_format: crate::MixFormat::OggVorbis, ..ExportOptions::default() };
    let id = app.request_export_preview(ogg_opts.clone()).unwrap();
    wait_preview(&mut app);
    assert_eq!(app.export_status().error, None);
    let ogg_paths: Vec<PathBuf> = app.export_status().preview.unwrap().plan.mix_paths().map(PathBuf::from).collect();
    assert_eq!(ogg_paths.len(), 1);
    assert_eq!(ogg_paths[0].extension().and_then(|e| e.to_str()), Some("ogg"));
    assert_eq!(app.document().unwrap().export_choices().unwrap().mix_format, crate::MixFormat::OggVorbis);
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert!(ogg_paths[0].exists());
    assert_eq!(&std::fs::read(&ogg_paths[0]).unwrap()[0..4], b"OggS");
    assert!(dawsu_audio::decode(&ogg_paths[0]).is_ok());
    settle_folder_watch(&mut app);

    // Re-exporting identical mix with OggVorbis reuses the existing .ogg file byte-for-byte.
    app.request_export_preview(ogg_opts).unwrap();
    wait_preview(&mut app);
    let preview = app.export_status().preview.unwrap();
    assert_eq!(preview.plan.mixes.len(), 1);
    assert!(preview.plan.mixes[0].is_reused(), "identical Ogg Vorbis mix should be reused");

    // 2. 32-bit float WAV: stages IEEE float WAV (format tag = 3) and publishes cleanly.
    let wav32f_opts = ExportOptions { targets: vec![target], mix_format: crate::MixFormat::Wav32f, ..ExportOptions::default() };
    let id = app.request_export_preview(wav32f_opts).unwrap();
    wait_preview(&mut app);
    assert_eq!(app.export_status().error, None);
    let float_paths: Vec<PathBuf> = app.export_status().preview.unwrap().plan.mix_paths().map(PathBuf::from).collect();
    assert_eq!(float_paths.len(), 1);
    assert_eq!(float_paths[0].extension().and_then(|e| e.to_str()), Some("wav"));
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    let bytes = std::fs::read(&float_paths[0]).unwrap();
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 3, "IEEE float format tag");
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 32, "32 bits per sample");
    assert!(dawsu_audio::decode(&float_paths[0]).is_ok());
}

/// Owner Q11 (2026-12-11): a repeat Export keeps an older dawsu!'s tiny slider-node mix of an
/// unchanged hit at its custom index, so "Allow new custom indexes" off does not refuse.
#[test]
fn a_locked_export_keeps_an_earlier_tiny_slider_node_mix() {
    let scratch = Scratch::new("export-keep-earlier-node");
    let header = "osu file format v14\n[General]\nMode:0\n[Metadata]\nArtist:Artist\nTitle:Title\nCreator:Mapper\nVersion:Test\n[Difficulty]\nSliderMultiplier:1\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n";
    let (source, target) = (scratch.path("source.osu"), scratch.path("target.osu"));
    std::fs::write(&source, format!("{header}256,192,1000,1,0,1:0:3:0:\n300,192,1000,1,0,2:0:4:0:\n")).unwrap();
    std::fs::write(&target, format!("{header}100,100,1000,2,0,L|200:100,1,100\n")).unwrap();
    std::fs::write(scratch.path("normal-hitnormal3.wav"), dawsu_export::mixdown::encode_wav16(&[0.25; 2]).unwrap()).unwrap();
    std::fs::write(scratch.path("soft-hitnormal4.wav"), dawsu_export::mixdown::encode_wav16(&[0.125; 2]).unwrap()).unwrap();
    let (source, target) = (source.canonicalize().unwrap(), target.canonicalize().unwrap());
    let mut app = opened(&source);
    let export = ExportOptions { targets: vec![target.clone()], ..ExportOptions::default() };
    let id = app.request_export_preview(export.clone()).unwrap();
    wait_preview(&mut app);
    assert_eq!(app.export_status().error, None);
    let first = previewed_names(&app);
    let [node] = &first[..] else { panic!("one slider-node mix: {first:?}") };
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    settle_folder_watch(&mut app);
    let index: u32 = node.trim_start_matches("normal-hitnormal").trim_end_matches(".wav").parse().unwrap();
    let mastered = dawsu_audio::decode(&scratch.path(node)).unwrap().samples.to_vec();
    assert!(mastered.len() >= 2 * 1200 && mastered[2..].iter().all(|sample| *sample == 0.0), "padded");
    // An older dawsu! wrote the one frame unpadded at the same index, and its schema holds it.
    let old = dawsu_export::mixdown::encode_wav16(&mastered[..2]).unwrap();
    assert!(old.len() < 1024);
    std::fs::write(scratch.path(node), &old).unwrap();
    app.doc_session.document.as_mut().unwrap().export_index_schema = [(dawsu_foundation::digest::sha256_hex(&old), index)].into();
    let written = std::fs::read(&target).unwrap();

    let locked = ExportOptions { allow_schema_growth: false, ..export };
    let id = app.request_export_preview(locked).unwrap();
    wait_preview(&mut app);
    assert_eq!(app.export_status().error, None, "no new custom index is needed");
    assert_eq!(previewed_names(&app), first);
    assert!(app.export_status().preview.unwrap().plan.mixes.iter().all(|mix| mix.is_reused()), "the earlier file is kept");
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(std::fs::read(scratch.path(node)).unwrap(), old, "byte for byte");
    assert_eq!(std::fs::read(&target).unwrap(), written);
}

/// A silent slider-node mix of an Ogg Vorbis export is the 44-byte blank `.wav` beside the
/// other node's `.ogg`, and a re-export reuses both (osu! ranking, 2026-12-10).
#[test]
fn an_ogg_export_writes_the_blank_wav_for_a_silent_slider_node_and_reuses_it() {
    let scratch = Scratch::new("export-ogg-blank-node");
    let header = "osu file format v14\n[General]\nMode:0\n[Metadata]\nArtist:Artist\nTitle:Title\nCreator:Mapper\nVersion:Test\n[Difficulty]\nSliderMultiplier:1\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n";
    let source = scratch.path("source.osu");
    let target = scratch.path("target.osu");
    let circles = "256,192,1000,1,0,1:0:3:0:\n300,192,1000,1,0,2:0:4:0:\n256,192,1500,1,0,1:0:5:0:\n300,192,1500,1,0,2:0:6:0:\n";
    std::fs::write(&source, format!("{header}{circles}")).unwrap();
    std::fs::write(&target, format!("{header}100,100,1000,2,0,L|200:100,1,100\n")).unwrap();
    let tone = |value: f32| dawsu_export::mixdown::encode_wav16(&[value; 4096]).unwrap();
    for (name, value) in [("normal-hitnormal3.wav", 0.0), ("soft-hitnormal4.wav", 0.0), ("normal-hitnormal5.wav", 0.25), ("soft-hitnormal6.wav", 0.25)] {
        std::fs::write(scratch.path(name), tone(value)).unwrap();
    }
    let (source, target) = (source.canonicalize().unwrap(), target.canonicalize().unwrap());
    let mut app = opened(&source);
    let ogg = ExportOptions { targets: vec![target], mix_format: crate::MixFormat::OggVorbis, ..ExportOptions::default() };
    let id = app.request_export_preview(ogg.clone()).unwrap();
    wait_preview(&mut app);
    assert_eq!(app.export_status().error, None);
    let names = previewed_names(&app);
    let blank = names.iter().find(|name| name.ends_with(".wav")).expect("a blank node file");
    assert!(names.len() == 2 && names.iter().any(|name| name.ends_with(".ogg")), "{names:?}");
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(std::fs::read(scratch.path(blank)).unwrap(), dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV);
    // The blank loads for a listen like any new file; no "could not be read" warning.
    assert!(!app.shell.warnings.iter().any(|w| w.contains("could not be read")), "{:?}", app.shell.warnings);
    settle_folder_watch(&mut app);

    app.request_export_preview(ogg).unwrap();
    wait_preview(&mut app);
    let again = &app.export_status().preview.unwrap().plan;
    assert_eq!(mix_names(&again.mixes), names);
    assert!(again.mixes.iter().all(|mix| mix.is_reused()), "the .ogg and the blank .wav are reused");
}

#[test]
fn hitsound_only_export_writes_isolated_folder_and_leaves_mapset_untouched() {
    let map = mapset("export-hitsound-only");
    std::fs::write(map.scratch.path("song.mp3"), b"fake-audio-bytes").unwrap();
    let src_with_audio = std::fs::read_to_string(&map.source).unwrap().replace("[General]\nMode:0", "[General]\nAudioFilename: song.mp3\nMode:0");
    std::fs::write(&map.source, src_with_audio).unwrap();
    let tgt_with_audio = std::fs::read_to_string(&map.target).unwrap().replace("[General]\nMode:0", "[General]\nAudioFilename: song.mp3\nMode:0");
    std::fs::write(&map.target, &tgt_with_audio).unwrap();

    let destination = Scratch::new("standalone-hs-only");
    let out_dir = destination.path("export");
    let mut app = opened(&map.source);
    let opts = ExportOptions {
        targets: vec![map.target.clone()],
        write_mode: ExportWriteMode::HitsoundOnly,
        hitsound_only_dir: Some(out_dir.clone()),
        ..ExportOptions::default()
    };
    let id = app.request_export_preview(opts).unwrap();
    wait_preview(&mut app);
    assert_eq!(app.export_status().error, None);
    app.run_export(id).unwrap();
    assert!(app.export_status().writing);
    wait_main(&mut app);

    // Isolated folder has target .osu and copied song; real mapset target is untouched.
    assert!(out_dir.join("Target.osu").is_file());
    assert!(out_dir.join("song.mp3").is_file());
    assert_eq!(std::fs::read_to_string(&map.target).unwrap(), tgt_with_audio, "real mapset target must stay byte-identical in HitsoundOnly mode");
}

#[test]
fn hitsound_only_export_is_the_last_export_open_folders_shows() {
    let map = mapset("export-last-export-folder");
    let destination = Scratch::new("last-hs-only");
    let out_dir = destination.path("export");
    let mut app = opened(&map.source);
    assert_eq!(app.last_hitsound_only_export(), None, "nothing exported yet");
    let opts = ExportOptions {
        targets: vec![map.target.clone()],
        write_mode: ExportWriteMode::HitsoundOnly,
        hitsound_only_dir: Some(out_dir.clone()),
        ..ExportOptions::default()
    };
    let id = app.request_export_preview(opts.clone()).unwrap();
    wait_preview(&mut app);
    app.run_export(id).unwrap();
    app.cancel_export_preview();
    assert!(app.has_active_background_jobs());
    wait_main(&mut app);
    assert_eq!(app.last_hitsound_only_export(), Some(out_dir.as_path()));
    // Closing Export (ExportClose) forgets the preview, never where the files went.
    app.cancel_export_preview();
    assert_eq!(app.last_hitsound_only_export(), Some(out_dir.as_path()));
    // A Direct preview afterwards keeps it too.
    app.request_export_preview(ExportOptions { write_mode: ExportWriteMode::Direct, ..opts }).unwrap();
    assert_eq!(app.last_hitsound_only_export(), Some(out_dir.as_path()));
}

#[test]
fn hitsound_only_export_retries_an_unchanged_preview_after_a_conflict() {
    let map = mapset("export-hitsound-retry");
    let destination = Scratch::new("hitsound-retry-destination");
    let out_file = destination.path("Target.osu");
    std::fs::write(&out_file, b"other contents").unwrap();
    let mut app = opened(&map.source);
    let options = ExportOptions {
        targets: vec![map.target.clone()],
        write_mode: ExportWriteMode::HitsoundOnly,
        hitsound_only_dir: Some(destination.dir().to_path_buf()),
        ..ExportOptions::default()
    };
    let id = app.request_export_preview(options.clone()).unwrap();
    wait_preview(&mut app);

    let first = app.run_export(id).unwrap();
    assert!(app.is_busy());
    assert!(app.run_export(id).is_err());
    wait_main(&mut app);
    let status = app.export_status();
    assert_eq!(status.write_id, Some(first));
    assert!(status.write_error.unwrap().contains("Target.osu"));
    assert_eq!(status.preview.unwrap().id, id);
    assert!(!status.stale);
    assert_eq!(std::fs::read(&out_file).unwrap(), b"other contents");
    assert_eq!(app.last_hitsound_only_export(), None);

    std::fs::remove_file(&out_file).unwrap();
    let second = app.run_export(id).unwrap();
    wait_main(&mut app);
    let status = app.export_status();
    assert_ne!(first, second);
    assert_eq!(status.write_id, Some(second));
    assert_eq!(status.written, Some(1));
    assert_eq!(status.write_error, None);
    assert!(out_file.is_file());
    assert_eq!(std::fs::read_to_string(&map.target).unwrap(), map.target_bytes);

    // A newer options request during a failed write must win over the worker's old preview.
    std::fs::write(&out_file, b"other contents again").unwrap();
    let before_change = app.request_export_preview(options.clone()).unwrap();
    wait_preview(&mut app);
    app.run_export(before_change).unwrap();
    let after_change = app.request_export_preview(ExportOptions { hitsound_only_dir: Some(destination.path("other")), ..options }).unwrap();
    wait_main(&mut app);
    wait_preview(&mut app);
    assert_eq!(app.export_status().preview.unwrap().id, after_change);
    assert!(app.run_export(before_change).is_err());
}

#[test]
fn export_choices_sent_just_before_close_are_kept() {
    // The Export window's close sends a pending preview, then ExportClose at once:
    // request_export_preview stores the choices before it starts the background preview.
    let map = mapset("export-choices-before-close");
    let mut app = opened(&map.source);
    let opts = ExportOptions { targets: vec![map.target.clone()], base: true, ..ExportOptions::default() };
    app.request_export_preview(opts).unwrap();
    app.cancel_export_preview();
    let choices = app.document().unwrap().export_choices().unwrap();
    assert!(choices.base);
    assert!(choices.left_out.is_empty());
}

/// Draws a volume curve that is `volume` percent over the whole map.
fn set_flat_curve(app: &mut Application, volume: u32) {
    use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope, VolumePoint};
    let curve = VolumeEnvelope { points: vec![VolumePoint { time_ms: 0, volume, curve: CurveKind::Step }] };
    app.shared_base_set_volume_envelope(None, curve).unwrap();
}

/// Writes Source.osu and Target.osu and returns their full paths.
fn two_maps(scratch: &Scratch, source: &str, target: &str) -> (PathBuf, PathBuf) {
    let write = |name: &str, text: &str| {
        std::fs::write(scratch.path(name), text).unwrap();
        scratch.path(name).canonicalize().unwrap()
    };
    (write("Source.osu", source), write("Target.osu", target))
}

#[test]
fn export_applies_volume_envelope_without_creating_extra_mixes() {
    let map = mapset("export-volume-envelope");
    let mut app = opened(&map.source);
    set_flat_curve(&mut app, 50);

    let opts = ExportOptions { targets: vec![map.target.clone()], apply_volume_envelope: true, ..ExportOptions::default() };
    let _id = app.request_export_preview(opts).unwrap();
    wait_preview(&mut app);
    let status = app.export_status();
    assert_eq!(status.error, None);
    let preview = status.preview.unwrap();
    assert_eq!(preview.plan.mixes.len(), 0, "volume curve must create 0 extra sample mixes");
    let target_plan = preview.plan.files.iter().find(|f| f.path == map.target).unwrap();
    assert!(target_plan.file.timing_points().iter().any(|tp| tp.volume() == Some(50)), "expected green/timing line scaled to 50% by volume curve");
}

#[test]
fn export_renders_slider_ticks_and_restores_on_repeat_export() {
    let scratch = Scratch::new("export-tick-render");
    // Write a real 16-bit PCM WAV sample for the source tick sound.
    let mut wav = Vec::from(dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV);
    let samples = [0i16, 12000, -12000, 8000, -8000, 0, 0, 0];
    let data_bytes = (samples.len() * 2) as u32;
    wav[4..8].copy_from_slice(&(36 + data_bytes).to_le_bytes());
    wav[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    for s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(scratch.path("tick.wav"), &wav).unwrap();

    // Source has a hit at 1500 ms (matches the target slider's midpoint tick!).
    let source_osu = concat!(
        "osu file format v14\n\n",
        "[General]\nMode:0\n\n",
        "[Metadata]\nVersion:Source\n\n",
        "[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
        "[TimingPoints]\n0,500,4,1,0,100,1,0\n\n",
        "[HitObjects]\n",
        "256,192,1000,1,0,0:0:0:80:\n",
        "256,192,1500,1,0,0:0:0:85:tick.wav\n",
    );
    // Target has a 2-beat slider starting at 1000 ms -> tick at 1500 ms!
    let target_osu = concat!(
        "osu file format v14\n\n",
        "[General]\nMode:0\n\n",
        "[Metadata]\nVersion:Target\n\n",
        "[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n",
        "[TimingPoints]\n0,500,4,1,0,100,1,0\n\n",
        "[HitObjects]\n",
        "100,192,1000,2,0,L|380:192,1,280,0|0,0:0|0:0,0:0:0:0:\n",
    );
    let (source, target) = two_maps(&scratch, source_osu, target_osu);

    let mut app = opened(&source);
    let opts = ExportOptions { targets: vec![target.clone()], tick_policy: TickPolicy::Render, ..ExportOptions::default() };
    let id = app.request_export_preview(opts.clone()).unwrap();
    wait_preview(&mut app);
    let preview = app.export_status().preview.unwrap();
    assert!(preview.plan.mixes.iter().any(|m| m.path.to_string_lossy().contains("normal-slidertick")), "expected staged normal-slidertick custom file");
    let planned_target = preview.plan.files.iter().find(|f| f.path == target).unwrap();
    let tps = planned_target.file.timing_points();
    assert!(
        tps.iter().any(|tp| (tp.time() - 1500.0).abs() <= 1.0 && tp.sample_index().unwrap_or(0) >= 100),
        "expected tick green line at 1500 ms with custom index >= 100, got: {tps:?}"
    );
    assert!(tps.iter().any(|tp| (tp.time() - 1505.0).abs() <= 1.0), "expected +5 ms revert green line at 1505 ms");

    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);

    // Repeat export restores previous tick green lines cleanly without duplicating them.
    let id2 = app.request_export_preview(opts).unwrap();
    wait_preview(&mut app);
    let preview2 = app.export_status().preview.unwrap();
    let planned_target2 = preview2.plan.files.iter().find(|f| f.path == target).unwrap();
    let tick_lines_count =
        planned_target2.file.timing_points().iter().filter(|tp| (tp.time() - 1500.0).abs() <= 1.0 && tp.sample_index().unwrap_or(0) >= 100).count();
    assert_eq!(tick_lines_count, 1, "repeat export must restore prior ticks instead of stacking duplicates (id2={id2})");
}

#[test]
fn failed_direct_export_keeps_previously_owned_samples_and_unselected_diff_samples() {
    let map = mapset("export-manifest-deferred");
    let stale_path = map.scratch.path("dawsu-mix-old.wav");
    let sibling_used_path = map.scratch.path("dawsu-mix-sibling.wav");
    std::fs::write(&stale_path, b"RIFFold").unwrap();
    std::fs::write(&sibling_used_path, b"RIFFsib").unwrap();
    let sibling_osu = map.scratch.path("Sibling.osu");
    std::fs::write(&sibling_osu, MAP.replace("DIFF", "Sibling").replace("EVENTS", "Sample,1000,0,\"dawsu-mix-sibling.wav\",80")).unwrap();

    let mut app = opened(&map.source);
    let root = map.source.parent().unwrap().to_path_buf();
    let manifest = export_manifest::ExportOwnershipManifest {
        version: export_manifest::MANIFEST_VERSION,
        owned_samples: BTreeMap::from([
            ("dawsu-mix-old.wav".into(), dawsu_foundation::digest::sha256_hex(b"RIFFold")),
            ("dawsu-mix-sibling.wav".into(), dawsu_foundation::digest::sha256_hex(b"RIFFsib")),
        ]),
        ..Default::default()
    };
    export_manifest::save_manifest(&app.shell.data_root, &root, &manifest).unwrap();

    // 1. If Target is modified externally before write completes, Export fails and MUST NOT delete owned samples.
    let id = app.request_export_preview(ExportOptions { targets: vec![map.target.clone()], ..ExportOptions::default() }).unwrap();
    wait_preview(&mut app);
    let modified_target = format!("{}// external edit\n", map.target_bytes);
    std::fs::write(&map.target, &modified_target).unwrap();
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert!(app.export_status().write_error.is_some());
    assert!(stale_path.is_file(), "failed export must not clean up previously owned samples");
    assert!(sibling_used_path.is_file());

    // 2. Re-preview and succeed: stale owned sample is removed, while unselected sibling sample is kept!
    let id2 = app.request_export_preview(ExportOptions { targets: vec![map.target.clone()], ..ExportOptions::default() }).unwrap();
    wait_preview(&mut app);
    let planned = &app.export_status().preview.unwrap().stale_cleanup;
    assert_eq!(planned.stale_mixes, vec!["dawsu-mix-old.wav"], "the review lists the mix it will move");
    assert!(planned.mapper_samples.is_empty());
    assert!(stale_path.is_file(), "previewing moves nothing");
    app.run_export(id2).unwrap();
    wait_main(&mut app);
    assert_eq!(app.export_status().write_error, None);
    let cleanup = app.export_status().cleanup.expect("the write reports its clean-up");
    assert_eq!(cleanup.moved_to_removed, vec!["dawsu-mix-old.wav"]);
    assert_eq!(cleanup.error, None);
    assert!(!stale_path.is_file(), "stale unused dawsu-mix should be archived");
    assert!(sibling_used_path.is_file(), "sample still referenced by unselected sibling diff must be preserved");
}

/// Archive unused mapper samples moves the mapper's unused hitsound sample (backed up), lists
/// it in the preview, and never the song or a sample a difficulty still plays.
#[test]
fn archive_unused_mapper_samples_lists_and_moves_only_unused_hitsound_samples() {
    let map = mapset("export-takeover");
    let unused = map.scratch.path("soft-hitclap9.wav");
    let played = map.scratch.path("soft-hitclap5.wav");
    let song = map.scratch.path("audio.ogg");
    for path in [&unused, &played, &song] {
        std::fs::write(path, b"RIFFmapper").unwrap();
    }
    std::fs::write(map.scratch.path("Sibling.osu"), MAP.replace("DIFF", "Sibling").replace("EVENTS", "Sample,1000,0,\"soft-hitclap5.wav\",80")).unwrap();
    // The archive guard watches every .osu below the mapset. Keep the background
    // snapshot and backups outside it, just as they are for a real Songs folder.
    let data = Scratch::new("export-takeover-data");
    let mut app = Application::headless_with_projects(data.path("data"));
    app.request_open(map.source.clone());
    wait_main(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    let options = ExportOptions { targets: vec![map.target.clone()], take_over_samples: true, ..ExportOptions::default() };
    let id = app.request_export_preview(options).unwrap();
    wait_preview(&mut app);
    let planned = &app.export_status().preview.unwrap().stale_cleanup;
    assert_eq!(planned.mapper_samples, vec!["soft-hitclap9.wav"]);
    assert!(planned.stale_mixes.is_empty());
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert_eq!(app.export_status().write_error, None);
    let cleanup = app.export_status().cleanup.expect("the write reports its clean-up");
    assert_eq!(cleanup.moved_to_removed, vec!["soft-hitclap9.wav"], "cleanup={cleanup:?}");
    assert!(!unused.is_file());
    assert!(
        app.shell
            .data_root
            .join("backups")
            .join("takeover-samples")
            .join(crate::project::path_digest(&map.target.parent().unwrap().canonicalize().unwrap()))
            .join("soft-hitclap9.wav")
            .is_file()
    );
    assert!(played.is_file() && song.is_file());
}

#[test]
fn export_preview_volume_envelope_and_lt5_untouched_pass_verification() {
    let scratch = Scratch::new("export-envelope-verify");
    let src_bytes = "osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Source\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,2,0:0:0:80:\n256,192,2000,1,0,0:0:0:3:\n";
    let dst_bytes = "osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Target\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:3:\n";
    let (source, target) = two_maps(&scratch, src_bytes, dst_bytes);

    let mut app = opened(&source);
    set_flat_curve(&mut app, 75);
    let id = app.request_export_preview(ExportOptions { targets: vec![target], apply_volume_envelope: true, ..ExportOptions::default() }).unwrap();
    wait_preview(&mut app);
    let preview = app.save_export.export.preview.as_ref().expect("preview should finish");
    assert!(preview.plan.verification.passed, "expected envelope preview to verify cleanly, got: {:?}", preview.plan.verification.files);
    let diff = preview.plan.files[0].diff_summary();
    assert!(diff.added > 0);
    assert!(preview.plan.files[0].verification().is_some_and(|v| v.passed));
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert_eq!(app.export_status().write_error, None);
}

#[test]
fn export_preview_tick_render_and_clean_greenlines_pass_verification() {
    let scratch = Scratch::new("export-tick-clean-verify");
    let mut wav = Vec::from(dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV);
    let samples = [0i16, 10000, -10000, 5000, -5000, 0];
    let data_bytes = (samples.len() * 2) as u32;
    wav[4..8].copy_from_slice(&(36 + data_bytes).to_le_bytes());
    wav[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    for s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(scratch.path("normal-hitclap.wav"), &wav).unwrap();
    std::fs::write(scratch.path("normal-hitnormal.wav"), &wav).unwrap();
    let src_bytes = "osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Source\n\n[Difficulty]\nSliderTickRate:1\nSliderMultiplier:1.4\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n500,-100,4,1,0,100,0,0\n500,-100,4,1,0,100,0,0\n\n[HitObjects]\n256,192,1000,1,2,0:0:0:80:\n256,192,1250,1,2,0:0:0:80:\n";
    let dst_bytes = "osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Target\n\n[Difficulty]\nSliderTickRate:1\nSliderMultiplier:1.4\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,2,0,B|356:192,1,280\n";
    let (source, target) = two_maps(&scratch, src_bytes, dst_bytes);

    let mut app = opened(&source);
    let id = app
        .request_export_preview(ExportOptions {
            targets: vec![target],
            tick_policy: dawsu_hitsounding::tick_render::TickPolicy::Render,
            ..ExportOptions::default()
        })
        .unwrap();
    wait_preview(&mut app);
    let preview = app.save_export.export.preview.as_ref().expect("preview should exist");
    assert!(preview.plan.verification.passed, "tick render + cleanup should pass read-back verification: {:?}", preview.plan.verification.files);
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert_eq!(app.export_status().write_error, None);
}

#[test]
fn export_preview_preserves_legacy_map_warnings_and_blocks_corrupted_write() {
    let scratch = Scratch::new("export-legacy-warn-and-gate");
    let src_bytes = "osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Source\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,2,0:0:0:0:\n";
    // Include a pre-existing malformed line in [Events] so baseline has a legacy ReadWarning.
    let dst_bytes = "osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Target\n\n[Events]\nmalformed_legacy_event\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    let (source, target) = two_maps(&scratch, src_bytes, dst_bytes);

    let mut app = opened(&source);
    let id = app.request_export_preview(ExportOptions { targets: vec![target], ..ExportOptions::default() }).unwrap();
    wait_preview(&mut app);
    {
        let preview = app.save_export.export.preview.as_mut().expect("preview should finish");
        assert!(preview.plan.verification.passed, "legacy baseline warning must not fail verification: {:?}", preview.plan.verification.files);
        // Simulate a failed verification check to test hard pre-write gate & modal preservation.
        preview.plan.verification.passed = false;
        preview.plan.verification.failed_files = 1;
        if let Some(first) = preview.plan.verification.files.first_mut() {
            first.passed = false;
            first.checks[2].passed = false;
            first.checks[2].detail = "Injected read-back mismatch".into();
        }
    }
    let err = app.run_export_in(id, scratch.path("backups")).expect_err("export must block write when verification fails");
    assert!(err.contains("Read-back check failed"), "unexpected error: {err}");
    assert!(app.save_export.export.preview.is_some(), "failed export must preserve preview so modal keeps diagnostics");
}

#[test]
fn export_preview_hitsound_only_with_custom_wav_passes_verification() {
    let scratch = Scratch::new("export-hsonly-custom-wav");
    std::fs::write(scratch.path("drum-hitclap5.wav"), dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV).unwrap();
    let src_bytes = "osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Source\n\n[Events]\n\n[TimingPoints]\n0,500,4,3,5,100,1,0\n\n[HitObjects]\n256,192,1000,1,2,0:0:0:0:\n";
    let dst_bytes = "osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Target\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    let (source, target) = two_maps(&scratch, src_bytes, dst_bytes);

    let destination = Scratch::new("isolated-out");
    let request_into = |app: &mut Application, folder: &Path| {
        app.request_export_preview(ExportOptions {
            targets: vec![target.clone()],
            write_mode: export_manifest::ExportWriteMode::HitsoundOnly,
            hitsound_only_dir: Some(folder.to_path_buf()),
            ..ExportOptions::default()
        })
        .unwrap()
    };
    let out_dir = destination.path("export");
    let mut app = opened(&source);
    let id = request_into(&mut app, &out_dir);
    wait_preview(&mut app);
    let preview = app.save_export.export.preview.as_ref().expect("preview should finish");
    assert!(preview.plan.verification.passed, "HitsoundOnly with existing mapset sample must verify cleanly: {:?}", preview.plan.verification.files);
    let samples_check = preview.plan.verification.files[0].checks.iter().find(|c| c.id == "samples").unwrap();
    assert!(samples_check.detail.contains("hitsound-only"));
    app.run_export_in(id, scratch.path("backups")).unwrap();
    wait_main(&mut app);
    assert!(out_dir.join("Target.osu").is_file());

    // Also confirm HitsoundOnly blocks run_export_in if read-back verification fails.
    let blocked_dir = destination.path("blocked-out");
    let blocked_id = request_into(&mut app, &blocked_dir);
    wait_preview(&mut app);
    if let Some(preview) = app.save_export.export.preview.as_mut() {
        preview.plan.verification.passed = false;
        preview.plan.verification.failed_files = 1;
        if let Some(first) = preview.plan.verification.files.first_mut() {
            first.passed = false;
            first.checks[0].passed = false;
            first.checks[0].detail = "Injected HitsoundOnly header failure".into();
        }
    }
    let err = app.run_export_in(blocked_id, scratch.path("backups")).expect_err("HitsoundOnly must also block writes when verification fails");
    assert!(err.contains("Read-back check failed"), "unexpected error: {err}");
    assert!(!blocked_dir.exists(), "blocked HitsoundOnly export must not create the output folder");
    assert!(app.save_export.export.preview.is_some(), "blocked HitsoundOnly export must preserve preview diagnostics");

    // Post-preview tampering of HitsoundOnly PlannedFile (valid header, wrong hitsound)
    // must be caught by run_export_in even if cached plan.verification.passed is true.
    let tampered_dir = destination.path("tampered-out");
    let tampered_id = request_into(&mut app, &tampered_dir);
    wait_preview(&mut app);
    if let Some(preview) = app.save_export.export.preview.as_mut() {
        let tampered_osu = b"osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Target\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        preview.plan.files[0].replace_file(dawsu_osu_format::OsuFile::read(tampered_osu.to_vec()).file);
    }
    app.run_export_in(tampered_id, scratch.path("backups")).unwrap();
    wait_main(&mut app);
    let err = app.export_status().write_error.expect("HitsoundOnly must block post-preview hitsound tampering");
    assert!(err.contains("Save verification stopped"), "unexpected error: {err}");
    assert!(!tampered_dir.exists(), "tampered HitsoundOnly must not write directory");
    assert!(app.save_export.export.preview.is_some(), "tampered HitsoundOnly must preserve preview");
}

/// What a Direct write into the mapset `root` commits when it wrote no sample: the clean-up of
/// stale mixes is on, and nothing is in use.
fn commit_of(root: &Path, scratch: &Scratch) -> PendingManifestCommit {
    PendingManifestCommit {
        mapset_root: root.to_path_buf(),
        backups: scratch.path("backups"),
        staged_manifest_entries: Vec::new(),
        active_sample_names: BTreeSet::new(),
        retained_names: BTreeSet::new(),
        auto_cleanup_stale: true,
        take_over_samples: false,
        tick_writes: BTreeMap::new(),
        keep: Default::default(),
    }
}

/// Export's state right after that write: its records are saved and its clean-up waits.
fn committed(data_root: &Path, commit: PendingManifestCommit) -> Slot {
    Slot { cleanup_work: transaction::commit(data_root, commit).unwrap(), ..Default::default() }
}

#[test]
fn clear_while_writing_detaches_the_window_and_missing_folder_aborts_stale_cleanup() {
    let scratch = Scratch::new("export-pending-manifest-guard");
    let missing_root = scratch.path("missing-mapset");
    std::fs::create_dir_all(&missing_root).unwrap();
    let data_root = scratch.path("data");

    // Closing the Export window while writing detaches the window (`writing = false`).
    let mut state = Slot { writing: true, ..Default::default() };
    state.clear();
    assert!(!state.writing, "clear() must detach the closed Export window from write status");

    // Committing when list_folder/reservations fails must still save ownership entries cleanly.
    let staged_manifest_entries = vec![("soft-hitclap2.wav".into(), "abc123".into())];
    state.cleanup_work = transaction::commit(&data_root, PendingManifestCommit { staged_manifest_entries, ..commit_of(&missing_root, &scratch) }).unwrap();
    std::fs::remove_dir(&missing_root).unwrap();
    state.finish_cleanup();
    assert_eq!(state.cleanup.as_ref().and_then(|r| r.error.as_deref()), Some(export_manifest::CLEANUP_UNCHECKED), "a skipped clean-up says why");
    let manifest = export_manifest::load_manifest(&data_root, &missing_root);
    assert_eq!(manifest.owned_samples.get("soft-hitclap2.wav").map(String::as_str), Some("abc123"));
}

#[test]
fn corrupt_recovery_copy_aborts_stale_sample_cleanup_during_commit() {
    let scratch = Scratch::new("export-corrupt-recovery-guard");
    let mapset_root = scratch.path("mapset");
    let data_root = scratch.path("data");
    std::fs::create_dir_all(&mapset_root).unwrap();
    std::fs::create_dir_all(data_root.join("recovery")).unwrap();

    // A valid mapset with one previously owned sample on disk.
    let sample_bytes = b"RIFFstale-sample".to_vec();
    let sample_path = mapset_root.join("dawsu-mix-old.wav");
    std::fs::write(&sample_path, &sample_bytes).unwrap();
    let digest = dawsu_foundation::digest::sha256_hex(&sample_bytes);
    let mut prior = export_manifest::load_manifest(&data_root, &mapset_root);
    prior.owned_samples.insert("dawsu-mix-old.wav".into(), digest);
    export_manifest::save_manifest(&data_root, &mapset_root, &prior).unwrap();

    // Unreadable/corrupt recovery file forces `recovery::copies_play` to return Err.
    std::fs::write(data_root.join("recovery").join("corrupt-copy.json"), b"{not json").unwrap();

    let mut state = committed(&data_root, commit_of(&mapset_root, &scratch));
    state.finish_cleanup();
    assert!(sample_path.exists(), "corrupt recovery copy must abort stale cleanup rather than quarantining samples");
    assert_eq!(state.cleanup.as_ref().and_then(|r| r.error.as_deref()), Some(export_manifest::CLEANUP_UNCHECKED));
}

/// While another dawsu! session has the mapset open, the write's clean-up moves nothing, as
/// the sweep does, and says why.
#[test]
fn another_live_session_stops_the_write_cleanup() {
    let scratch = Scratch::new("export-others-live");
    let mapset_root = scratch.path("mapset");
    let data_root = scratch.path("data");
    std::fs::create_dir_all(&mapset_root).unwrap();
    let sample_bytes = b"RIFFstale-sample".to_vec();
    let sample_path = mapset_root.join("dawsu-mix-old.wav");
    std::fs::write(&sample_path, &sample_bytes).unwrap();
    let mut prior = export_manifest::load_manifest(&data_root, &mapset_root);
    prior.owned_samples.insert("dawsu-mix-old.wav".into(), dawsu_foundation::digest::sha256_hex(&sample_bytes));
    export_manifest::save_manifest(&data_root, &mapset_root, &prior).unwrap();
    let mine = crate::pending::Presence::enter(&data_root, &mapset_root).unwrap();
    let _other = crate::pending::Presence::enter(&data_root, &mapset_root).unwrap();

    let keep = export_manifest::KeepContext { presence: Some(Arc::new(mine)), ..Default::default() };
    let commit = PendingManifestCommit { take_over_samples: true, keep, ..commit_of(&mapset_root, &scratch) };
    let mut state = committed(&data_root, commit);
    state.finish_cleanup();
    assert!(sample_path.is_file(), "nothing moves while another session is live");
    assert_eq!(state.cleanup.as_ref().and_then(|r| r.error.as_deref()), Some(export_manifest::MAP_CHANGED));
}

/// A clean-up that moved nothing does not save its copy of the manifest: a record written
/// meanwhile (another session's write) stays on disk.
#[test]
fn a_cleanup_that_moved_nothing_keeps_a_record_written_meanwhile() {
    let scratch = Scratch::new("export-cleanup-no-save");
    let mapset_root = scratch.path("mapset");
    let data_root = scratch.path("data");
    std::fs::create_dir_all(&mapset_root).unwrap();
    let mine = crate::pending::Presence::enter(&data_root, &mapset_root).unwrap();
    let _other = crate::pending::Presence::enter(&data_root, &mapset_root).unwrap();
    let staged_manifest_entries = vec![("dawsu-mix-mine.wav".into(), "a".into())];
    let keep = export_manifest::KeepContext { presence: Some(Arc::new(mine)), ..Default::default() };
    let mut state = committed(&data_root, PendingManifestCommit { staged_manifest_entries, keep, ..commit_of(&mapset_root, &scratch) });
    let mut meanwhile = export_manifest::load_manifest(&data_root, &mapset_root);
    meanwhile.owned_samples.insert("dawsu-mix-theirs.wav".into(), "b".into());
    export_manifest::save_manifest(&data_root, &mapset_root, &meanwhile).unwrap();
    state.finish_cleanup();
    assert_eq!(state.cleanup.as_ref().and_then(|r| r.error.as_deref()), Some(export_manifest::MAP_CHANGED));
    let saved = export_manifest::load_manifest(&data_root, &mapset_root);
    assert!(saved.owned_samples.contains_key("dawsu-mix-theirs.wav") && saved.owned_samples.contains_key("dawsu-mix-mine.wav"), "{saved:?}");
}

impl Slot {
    /// Runs the write's clean-up here and takes its report, as `poll_export` would.
    fn finish_cleanup(&mut self) {
        if let Some(work) = self.take_cleanup_work() {
            work();
        }
        if let Some(job) = self.cleanup_job.take() {
            self.cleanup = Some(job.recv().unwrap());
        }
    }
}

fn own(app: &Application, root: &std::path::Path, files: &[(&str, &[u8])]) {
    let mut manifest = export_manifest::load_manifest(&app.shell.data_root, root);
    for (name, bytes) in files {
        manifest.owned_samples.insert((*name).into(), dawsu_foundation::digest::sha256_hex(bytes));
    }
    export_manifest::save_manifest(&app.shell.data_root, root, &manifest).unwrap();
}

/// The write's clean-up does not run on the editor thread: the commit only hands it to a
/// worker, and the report comes from `poll_export`.
#[test]
fn the_write_cleanup_runs_on_a_worker_and_reports_through_poll() {
    let map = mapset("export-cleanup-worker");
    let stale = map.scratch.path("dawsu-mix-old.wav");
    std::fs::write(&stale, b"RIFFold").unwrap();
    let mut app = opened(&map.source);
    let root = map.source.parent().unwrap().to_path_buf();
    own(&app, &root, &[("dawsu-mix-old.wav", b"RIFFold")]);
    let commit = PendingManifestCommit { keep: app.keep_context(), ..commit_of(&root, &map.scratch) };
    app.save_export.export.written = Some(0); // the Export window shows the write
    app.save_export.export.cleanup_work = transaction::commit(&app.shell.data_root, commit).unwrap();
    assert!(stale.is_file() && app.save_export.export.cleanup.is_none(), "the commit moves nothing itself");
    assert!(app.save_export.export.has_active_work());
    wait_main(&mut app);
    assert_eq!(app.export_status().cleanup.unwrap().moved_to_removed, vec!["dawsu-mix-old.wav"]);
    assert!(!stale.is_file() && !app.save_export.export.has_active_work());
}

/// The clean-up's report frees `busy` only when no open, close or sweep took it meanwhile.
#[test]
fn a_cleanup_report_leaves_busy_to_a_job_that_started_meanwhile() {
    let map = mapset("export-cleanup-busy");
    let mut app = opened(&map.source);
    let report = || export_manifest::StaleCleanupReport { moved_to_removed: vec!["dawsu-mix-old.wav".into()], ..Default::default() };
    app.save_export.export.written = Some(0); // the Export window shows the write
    // An open started while the clean-up ran: its job keeps `busy`.
    let (send, receive) = mpsc::channel();
    app.save_export.export.cleanup_job = Some(receive);
    app.save_export.export.cleanup_holds_busy = true;
    app.jobs.busy = true;
    let (_job_send, job) = mpsc::channel();
    app.jobs.jobs = Some(job);
    send.send(report()).unwrap();
    app.poll_export();
    assert!(app.save_export.export.cleanup.is_some() && !app.save_export.export.cleanup_holds_busy);
    assert!(app.jobs.busy, "the open's job still holds busy");
    // With no other job the report frees it.
    app.jobs.jobs = None;
    let (send, receive) = mpsc::channel();
    app.save_export.export.cleanup_job = Some(receive);
    app.save_export.export.cleanup_holds_busy = true;
    send.send(report()).unwrap();
    app.poll_export();
    assert!(!app.jobs.busy);
}

/// A main job that finishes first and frees `busy` does not free it for the clean-up: the
/// next poll sets it again until the clean-up reports.
#[test]
fn a_main_job_finishing_first_leaves_busy_to_the_cleanup() {
    let map = mapset("export-cleanup-busy-after-job");
    let mut app = opened(&map.source);
    let (send, receive) = mpsc::channel();
    app.save_export.export.cleanup_job = Some(receive);
    app.save_export.export.cleanup_holds_busy = true;
    app.jobs.busy = false; // the main job's arm freed it
    app.poll_export();
    assert!(app.jobs.busy && app.export_status().cleaning_up, "the clean-up still holds busy");
    send.send(export_manifest::StaleCleanupReport::default()).unwrap();
    app.poll_export();
    assert!(!app.jobs.busy && !app.export_status().cleaning_up);
}

/// A report that arrives after the Export window closed shows in the status line, and a
/// stopped clean-up's reason as the error.
#[test]
fn a_late_cleanup_report_shows_in_the_status_line() {
    let map = mapset("export-cleanup-late-report");
    let mut app = opened(&map.source);
    let (send, receive) = mpsc::channel();
    app.save_export.export.cleanup_job = Some(receive);
    app.save_export.export.cleanup_holds_busy = true;
    app.jobs.busy = true;
    app.save_export.export.clear(); // the window closed during the clean-up
    send.send(export_manifest::StaleCleanupReport { moved_to_removed: vec!["dawsu-mix-old.wav".into()], error: Some(export_manifest::MAP_CHANGED.into()) })
        .unwrap();
    app.poll_export();
    assert!(app.shell.status.contains("dawsu-mix-old.wav"), "{}", app.shell.status);
    assert!(app.shell.error.as_deref().is_some_and(|e| e.contains(export_manifest::MAP_CHANGED)), "{:?}", app.shell.error);
}

/// The write's ownership entries are on disk at the commit, before the clean-up runs: a
/// clean-up that never runs (exit, a dead worker) loses none of them.
#[test]
fn the_commit_saves_the_written_ownership_before_the_cleanup() {
    let scratch = Scratch::new("export-commit-saves-first");
    let mapset_root = scratch.path("mapset");
    let data_root = scratch.path("data");
    std::fs::create_dir_all(&mapset_root).unwrap();
    let staged_manifest_entries = vec![("dawsu-mix-new.wav".into(), "digest".into())];
    let state = committed(&data_root, PendingManifestCommit { staged_manifest_entries, ..commit_of(&mapset_root, &scratch) });
    assert!(state.cleaning_up(), "the clean-up waits for a worker");
    let saved = export_manifest::load_manifest(&data_root, &mapset_root);
    assert_eq!(saved.owned_samples.get("dawsu-mix-new.wav").map(String::as_str), Some("digest"));
}

/// The commit's own map-stamp check: a difficulty edited while the clean-up runs stops it
/// before the next move.
#[test]
fn a_difficulty_edited_during_the_write_cleanup_stops_it() {
    let scratch = Scratch::new("export-commit-stamp-guard");
    let mapset_root = scratch.path("mapset");
    let data_root = scratch.path("data");
    std::fs::create_dir_all(&mapset_root).unwrap();
    std::fs::write(mapset_root.join("Target.osu"), MAP.replace("DIFF", "Target").replace("EVENTS", "")).unwrap();
    let stale = mapset_root.join("dawsu-mix-old.wav");
    std::fs::write(&stale, b"RIFFold").unwrap();
    let mut prior = export_manifest::load_manifest(&data_root, &mapset_root);
    prior.owned_samples.insert("dawsu-mix-old.wav".into(), dawsu_foundation::digest::sha256_hex(b"RIFFold"));
    export_manifest::save_manifest(&data_root, &mapset_root, &prior).unwrap();
    fn edit(path: &Path) {
        if path.to_string_lossy().contains("export-commit-stamp-guard") {
            let target = path.with_file_name("Target.osu");
            let text = std::fs::read_to_string(&target).unwrap();
            std::fs::write(&target, text + "// edited in osu!\n").unwrap();
        }
    }
    let _turn = crate::sweep::HOOK_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *crate::sweep::BEFORE_MOVE.lock().unwrap() = Some(edit);
    let mut state = committed(&data_root, commit_of(&mapset_root, &scratch));
    state.finish_cleanup();
    *crate::sweep::BEFORE_MOVE.lock().unwrap() = None;
    assert!(stale.is_file(), "the edit stops the move");
    assert_eq!(state.cleanup.as_ref().and_then(|r| r.error.as_deref()), Some(export_manifest::MAP_CHANGED));
}

/// The preview's live-session check: while another dawsu! session has the mapset open the
/// review lists nothing to archive; once it closed, the same preview lists the stale mix.
#[test]
fn another_live_session_lists_nothing_in_the_preview() {
    let map = mapset("export-preview-others-live");
    std::fs::write(map.scratch.path("dawsu-mix-old.wav"), b"RIFFold").unwrap();
    let mut app = opened(&map.source);
    let root = map.source.parent().unwrap().to_path_buf();
    own(&app, &root, &[("dawsu-mix-old.wav", b"RIFFold")]);
    let options = || ExportOptions { targets: vec![map.target.clone()], take_over_samples: true, ..ExportOptions::default() };
    let other = crate::pending::Presence::enter(&app.shell.data_root, &root).unwrap();
    app.request_export_preview(options()).unwrap();
    wait_preview(&mut app);
    let planned = app.export_status().preview.unwrap().stale_cleanup.clone();
    assert_eq!(planned, export_manifest::StaleCleanupPlan::default(), "nothing is listed while another session is live");
    drop(other);
    app.request_export_preview(options()).unwrap();
    wait_preview(&mut app);
    assert_eq!(app.export_status().preview.unwrap().stale_cleanup.stale_mixes, vec!["dawsu-mix-old.wav"]);
}

/// A stale dawsu! mix only a sibling difficulty's dawsu! project names stays, as in the
/// sweep: the review keeps it and so does the write.
#[test]
fn a_mix_a_sibling_project_names_stays() {
    let map = mapset("export-sibling-project-mix");
    let named = map.scratch.path("dawsu-mix-sibling.wav");
    let stale = map.scratch.path("dawsu-mix-old.wav");
    std::fs::write(&named, b"RIFFsib").unwrap();
    std::fs::write(&stale, b"RIFFold").unwrap();
    let sibling = map.scratch.path("Sibling.osu");
    std::fs::write(&sibling, MAP.replace("DIFF", "Sibling").replace("EVENTS", "")).unwrap();
    let mut app = opened(&map.source);
    let root = map.source.parent().unwrap().to_path_buf();
    let mut project = crate::project::Project::load(app.doc_session.project_root.as_ref().unwrap(), None, &sibling.canonicalize().unwrap()).unwrap();
    let mut settings = project.settings.clone();
    settings.hidden_lanes = Some(BTreeSet::from(["dawsu-mix-sibling".to_string()]));
    project.save(settings).unwrap();
    own(&app, &root, &[("dawsu-mix-sibling.wav", b"RIFFsib"), ("dawsu-mix-old.wav", b"RIFFold")]);
    let id = app.request_export_preview(ExportOptions { targets: vec![map.target.clone()], ..ExportOptions::default() }).unwrap();
    wait_preview(&mut app);
    let planned = app.export_status().preview.unwrap().stale_cleanup.clone();
    assert_eq!(planned.stale_mixes, vec!["dawsu-mix-old.wav"]);
    assert!(planned.skipped_retained.contains(&"dawsu-mix-sibling.wav".to_string()), "{planned:?}");
    app.run_export(id).unwrap();
    wait_main(&mut app);
    assert_eq!(app.export_status().cleanup.unwrap().moved_to_removed, vec!["dawsu-mix-old.wav"]);
    assert!(named.is_file() && !stale.is_file());
}

/// A default copy left out of a write never moves without the review listing it: everything
/// the write's clean-up moves was in the preview's list.
/// - The second preview holds the copy back under a new index (the written one is owned and
///   on disk, so it is not reused), and the older owned copy is a listed stale mix.
/// - When a file under the held name is owned and on disk anyway (planted), the write stops
///   on its own index check ("is now used"), so the clean-up moves nothing.
#[test]
fn a_left_out_default_copy_never_moves_unlisted() {
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    // planted: 0 no, 1 after the review, 2 before the review.
    let cases =
        [(false, true, 0), (true, true, 0), (false, false, 0), (true, false, 0), (false, false, 1), (true, false, 1), (false, false, 2), (true, false, 2)];
    for (take_over_samples, edited, planted) in cases {
        let scratch = Scratch::new(&format!("export-held-copy-{take_over_samples}-{edited}-{planted}"));
        std::fs::write(
            scratch.path("Source.osu"),
            MAP.replace("DIFF", "Source").replace("EVENTS", "").replace("256,192,1000,1,0,0:0:0:0:", "256,192,1000,1,0,1:0:3:100:"),
        )
        .unwrap();
        std::fs::write(scratch.path("Target.osu"), MAP.replace("DIFF", "Target").replace("EVENTS", "")).unwrap();
        let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x04\0\0\0".to_vec();
        wav.extend([0x00, 0x20, 0x00, 0x20]);
        std::fs::write(scratch.path("normal-hitnormal3.wav"), &wav).unwrap();
        let source = scratch.path("Source.osu").canonicalize().unwrap();
        let target = scratch.path("Target.osu").canonicalize().unwrap();
        let mut app = opened(&source);
        let clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(1) };
        app.doc_session.document.as_mut().unwrap().composer.add(1000.0, clap, 100, 1.0);
        let options = ExportOptions {
            targets: vec![target.clone()],
            copy: CopyOptions { leniency: 5.0, ..CopyOptions::default() },
            take_over_samples,
            ..ExportOptions::default()
        };
        // First write: the copy is written, and the manifest owns it.
        let id = app.request_export_preview(options.clone()).unwrap();
        wait_preview(&mut app);
        let name = app.export_status().preview.unwrap().default_copies[0].file_name.clone();
        app.choose_default_copy(Some(&name), true);
        app.run_export(id).unwrap();
        wait_main(&mut app);
        assert!(scratch.path(&name).is_file(), "{name} written");
        let root = source.parent().unwrap();
        assert!(export_manifest::load_manifest(&app.shell.data_root, root).owned_samples.contains_key(&name.to_ascii_lowercase()));
        settle_folder_watch(&mut app);
        // Maybe the mapper changes the copy. The next preview holds one back; it is left out.
        if edited {
            std::fs::write(scratch.path(&name), b"RIFFmapper-edited").unwrap();
        }
        let mut id = app.request_export_preview(options.clone()).unwrap();
        wait_preview(&mut app);
        app.choose_default_copy(None, false);
        let mut preview = app.export_status().preview.unwrap();
        assert!(preview.write_copies.is_empty(), "the copy is left out");
        let [held] = preview.held_copies.as_slice() else { panic!("one held copy: {:?}", preview.held_copies.len()) };
        let held = held.path.file_name().unwrap().to_string_lossy().to_ascii_lowercase();
        assert_ne!(held, name.to_ascii_lowercase(), "the written copy is not reused for the held one");
        if planted == 2 {
            // Built directly, before the review: an owned file on disk under the name the
            // copy would be held as. The review must hold it elsewhere or list the file.
            std::fs::write(scratch.path(&held), b"RIFFplanted").unwrap();
            own(&app, root, &[(held.as_str(), b"RIFFplanted")]);
            id = app.request_export_preview(options).unwrap();
            wait_preview(&mut app);
            app.choose_default_copy(None, false);
            preview = app.export_status().preview.unwrap();
            let [again] = preview.held_copies.as_slice() else { panic!("one held copy: {:?}", preview.held_copies.len()) };
            assert_ne!(again.path.file_name().unwrap().to_string_lossy().to_ascii_lowercase(), held, "a fresh index");
        }
        let mut listed = preview.stale_cleanup.stale_mixes.clone();
        listed.extend(preview.stale_cleanup.mapper_samples.clone());
        if planted == 1 {
            // Built directly, after the review: a file under the held name, owned and on disk.
            std::fs::write(scratch.path(&held), b"RIFFplanted").unwrap();
            own(&app, root, &[(held.as_str(), b"RIFFplanted")]);
            assert!(!listed.contains(&held));
        }
        app.run_export(id).unwrap();
        wait_main(&mut app);
        let status = app.export_status();
        if planted == 1 {
            assert!(status.write_error.is_some_and(|e| e.contains("folder changed in the meantime")), "{:?}", status.write_error);
            assert!(scratch.path(&held).is_file(), "the planted held name stays");
            assert!(status.cleanup.is_none_or(|c| c.moved_to_removed.is_empty()));
            continue;
        }
        assert_eq!(status.write_error, None);
        let moved = status.cleanup.map(|c| c.moved_to_removed.clone()).unwrap_or_default();
        assert!(moved.iter().all(|m| listed.contains(m)), "moved {moved:?}, listed {listed:?}");
        assert!(scratch.path(&name).is_file() || listed.contains(&name.to_ascii_lowercase()), "{name}: moved {moved:?}, listed {listed:?}");
        if planted == 2 {
            assert!(scratch.path(&held).is_file() || listed.contains(&held), "{held}: moved {moved:?}, listed {listed:?}");
        }
    }
}

/// Present behaviour, owner question open (review of 96d965f9, 2026-12-11): an older dawsu!'s
/// tiny per-role hitnormal beside a default copy.
/// - Copy written before: the hit is kept whole at its index, so the review no longer offers
///   the copy to leave out.
/// - Copy left out before (not on disk): nothing is kept; the hit moves to a new index and the
///   copy is offered again.
#[test]
fn a_kept_legacy_hit_keeps_its_written_default_copy() {
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    for written in [true, false] {
        let scratch = Scratch::new(&format!("export-keep-legacy-copy-{written}"));
        std::fs::write(
            scratch.path("Source.osu"),
            MAP.replace("DIFF", "Source").replace("EVENTS", "").replace("256,192,1000,1,0,0:0:0:0:", "256,192,1000,1,0,1:0:3:100:"),
        )
        .unwrap();
        std::fs::write(scratch.path("Target.osu"), MAP.replace("DIFF", "Target").replace("EVENTS", "")).unwrap();
        std::fs::write(scratch.path("normal-hitnormal3.wav"), dawsu_export::mixdown::encode_wav16(&[0.25; 4]).unwrap()).unwrap();
        std::fs::write(scratch.path("soft-hitnormal4.wav"), dawsu_export::mixdown::encode_wav16(&[0.125; 4]).unwrap()).unwrap();
        let source = scratch.path("Source.osu").canonicalize().unwrap();
        let target = scratch.path("Target.osu").canonicalize().unwrap();
        let mut app = opened(&source);
        // Two hitnormals make a mix that mastering pads; the default soft clap is a copy.
        for (set, sound, index) in [(SampleSet::Soft, Hitsound::Normal, 4), (SampleSet::Soft, Hitsound::Clap, 1)] {
            let identity = SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) };
            app.doc_session.document.as_mut().unwrap().composer.add(1000.0, identity, 100, 1.0);
        }
        let options =
            ExportOptions { targets: vec![target.clone()], copy: CopyOptions { leniency: 5.0, ..CopyOptions::default() }, ..ExportOptions::default() };
        let id = app.request_export_preview(options.clone()).unwrap();
        wait_preview(&mut app);
        let copy = app.export_status().preview.unwrap().default_copies[0].file_name.clone();
        app.choose_default_copy(Some(&copy), written);
        let first = previewed_names(&app);
        app.run_export(id).unwrap();
        wait_main(&mut app);
        assert_eq!(app.export_status().write_error, None);
        assert_eq!(scratch.path(&copy).is_file(), written);
        settle_folder_watch(&mut app);
        let hitnormal = first.iter().find(|name| name.contains("hitnormal")).unwrap_or_else(|| panic!("{first:?}")).clone();
        // An older dawsu! wrote the hitnormal unpadded, at the same index.
        let mastered = dawsu_audio::decode(&scratch.path(&hitnormal)).unwrap().samples.to_vec();
        assert!(mastered.len() >= 2 * 1200 && mastered[4..].iter().all(|sample| *sample == 0.0), "padded");
        std::fs::write(scratch.path(&hitnormal), dawsu_export::mixdown::encode_wav16(&mastered[..4]).unwrap()).unwrap();
        settle_folder_watch(&mut app);

        app.request_export_preview(options).unwrap();
        wait_preview(&mut app);
        let preview = app.export_status().preview.unwrap();
        if written {
            assert!(preview.default_copies.is_empty() && preview.held_copies.is_empty(), "the kept copy is not offered");
            let names = previewed_names(&app);
            assert!(names.contains(&hitnormal) && names.contains(&copy), "{names:?}");
            assert!(preview.plan.mixes.iter().all(|mix| mix.is_reused()), "the hit is kept whole");
        } else {
            assert!(!previewed_names(&app).contains(&hitnormal), "a new index: {:?}", previewed_names(&app));
            assert!(preview.default_copies.len() == 1 && preview.default_copies[0].file_name != copy, "offered again at a new index");
        }
    }
}

/// A failed reviewed write that keeps one of its new mixes (a rollback that could not remove
/// it) marks that file as published, so the folder watch does not take it in as an edit.
#[test]
fn a_failed_write_that_keeps_a_mix_marks_it_published() {
    let map = mapset("export-failed-write-kept-mix");
    let mut app = opened(&map.source);
    std::fs::write(map.scratch.path("dawsu-mix-kept.wav"), b"RIFF").unwrap();
    app.save_export.export.publishing = vec!["dawsu-mix-kept.wav".into(), "dawsu-mix-removed.wav".into()];
    let (send, receive) = mpsc::channel();
    app.jobs.jobs = Some(receive);
    app.jobs.busy = true;
    send.send(crate::JobResult::Output(Err("Write failed".into()))).unwrap();
    wait_main(&mut app);
    let files = &app.doc_session.document.as_ref().unwrap().files;
    assert!(files.binary_search(&"dawsu-mix-kept.wav".to_string()).is_ok(), "{files:?}");
    assert!(files.binary_search(&"dawsu-mix-removed.wav".to_string()).is_err(), "{files:?}");
    assert!(app.save_export.export.publishing.is_empty());
}

/// A mix-aware write replaces the mapset's index schema: a new schema drops stale keys, an
/// empty one clears it, and a write without mixes (no schema) leaves it as it was.
#[test]
fn a_reviewed_write_replaces_the_index_schema() {
    use std::collections::BTreeMap;
    let map = mapset("export-schema-replace");
    let mut app = opened(&map.source);
    let schema = |pairs: &[(&str, u32)]| pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect::<BTreeMap<_, _>>();
    let finish = |app: &mut Application, written: Option<BTreeMap<String, u32>>| {
        let (send, receive) = mpsc::channel();
        app.jobs.jobs = Some(receive);
        app.jobs.busy = true;
        send.send(crate::JobResult::Output(Ok((0, None, Vec::new(), written, None)))).unwrap();
        wait_main(app);
        app.doc_session.document.as_ref().unwrap().export_index_schema.clone()
    };
    app.doc_session.document.as_mut().unwrap().export_index_schema = schema(&[("stale", 3), ("kept", 4)]);
    assert_eq!(finish(&mut app, Some(schema(&[("kept", 4), ("new", 5)]))), schema(&[("kept", 4), ("new", 5)]));
    assert_eq!(finish(&mut app, None), schema(&[("kept", 4), ("new", 5)]));
    assert_eq!(finish(&mut app, Some(BTreeMap::new())), BTreeMap::new());
}
