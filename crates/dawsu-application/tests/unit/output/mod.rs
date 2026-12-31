use super::*;

#[test]
fn a_refused_copy_target_is_named_by_its_difficulty_not_its_path() {
    // `\` separates folders only on Windows, so other systems get a path in their own spelling.
    let path =
        if cfg!(windows) { Path::new(r"\\?\F:\osu!\Songs\1 A - B\A - B (C) [Insane].osu") } else { Path::new("/osu!/Songs/1 A - B/A - B (C) [Insane].osu") };
    let named = OsuFile::read(b"osu file format v14\n[Metadata]\nVersion:Akitoshi's Insane\n".to_vec()).file;
    assert_eq!(difficulty_label(&named, path), "Akitoshi's Insane");
    let unnamed = OsuFile::read(b"osu file format v14\n[Metadata]\nVersion: \n".to_vec()).file;
    assert_eq!(difficulty_label(&unnamed, path), "A - B (C) [Insane]");
}

#[test]
fn volume_clarity_lines_reports_created_and_reused_mixes() {
    let dir = std::env::temp_dir().join("dawsu-output-clarity-test");
    let plan = WritePlan {
        label: "Test".into(),
        files: Vec::new(),
        mixes: vec![mixes::StagedMix::pending_with_overwrite(&dir, "new_mix.wav", vec![1, 2, 3], false)],
        pending: Vec::new(),
        ledger: None,
        combinations: Vec::new(),
        generation: None,
        generated: None,
        include_slider_audio: false,
        cycle: None,
        details: Vec::new(),
        volume_notes: Vec::new(),
        targets: Vec::new(),
        moments: Vec::new(),
        left_out: Vec::new(),
        own: Vec::new(),
        recorded: false,
        skipped: Vec::new(),
        starter: None,
        hs_mode_targets: Vec::new(),
        sample_warnings: Vec::new(),
        sample_notes: Vec::new(),
        export_index_schema: Default::default(),
        tick_writes: Default::default(),
        verification: Default::default(),
        pending_snapshot: None,
        source: dir.join("map.osu"),
        version: 1,
    };
    let lines = plan.volume_clarity_lines();
    assert_eq!(plan.created_mix_paths().count(), 1);
    assert_eq!(plan.reused_mix_paths().count(), 0);
    assert!(lines.iter().any(|l| l.contains("1 new .wav created, 0 existing .wav reused")));
}

#[test]
fn verify_and_finalize_blocks_tampered_output_and_apply_writes_nothing() {
    let scratch = dawsu_test_support::Scratch::new("verify-tamper");
    let map_path = scratch.path("src.osu");
    let target_path = scratch.path("dst.osu");
    let src_bytes = b"osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Src\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,2,0:0:0:0:\n";
    let dst_bytes = b"osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Dst\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    std::fs::write(&map_path, src_bytes).unwrap();
    std::fs::write(&target_path, dst_bytes).unwrap();
    let mut doc = crate::Document::read(&map_path).unwrap();
    let source = Source::from_document(&doc);
    let mut diagnostics = Vec::new();
    let mut plan =
        copy_report(&source, Path::new(""), std::slice::from_ref(&target_path), &CopyOptions::default(), &|| false, &mut diagnostics, &mut |_, _| {}).unwrap();
    // Tamper with the planned file so verification catches the hitsound mismatch.
    let tampered_bytes = b"osu file format v14\n\n[General]\nMode:0\nAudioFilename:a.mp3\n\n[Metadata]\nVersion:Dst\n\n[Events]\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    plan.files[0].replace_file(OsuFile::read(tampered_bytes.to_vec()).file);
    let summary = plan.verify_and_finalize(&source, &HashMap::new(), false);
    assert!(!summary.passed);
    assert_eq!(summary.failed_files, 1);
    let err = plan.apply(&scratch.path("backups"), &|| false).unwrap_err();
    assert!(err.contains("Save verification stopped"), "unexpected error: {err}");
    assert_eq!(std::fs::read(&target_path).unwrap(), dst_bytes);
    let _ = &mut doc;
}
