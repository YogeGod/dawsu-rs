use super::*;
use std::cell::Cell;

const EMPTY_OSU: &[u8] = b"osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Empty\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";
const ONE_HIT_OSU: &[u8] =
    b"osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Test\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,2,0:0:0:0:\n";

/// What a check sees of a mapset without other files, where every sample check gives `sample_result`.
fn input<'a>(root: &'a Path, sample_result: Result<(), &'static str>) -> VerificationInput<'a> {
    VerificationInput {
        root: Some(root),
        is_hitsound_only: false,
        planned_write_names: Vec::new(),
        planned_write_lower: HashSet::new(),
        after_disk_files: Vec::new(),
        check_samples: Box::new(move |_, _, _| sample_result.map_err(str::to_owned)),
    }
}

#[test]
fn planned_file_replace_file_resets_diff_cache() {
    let raw_old = b"osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Test\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    let file1 = OsuFile::read(raw_old.to_vec()).file;
    let mut planned = PlannedFile::new(PathBuf::from("test.osu"), file1, Some(raw_old.to_vec()), VerifyExpectation::NewEmptyDiff, false, None, None);
    assert!(planned.diff_summary().is_empty());
    planned.verification = Some(FileVerificationReport { passed: true, ..Default::default() });
    assert!(planned.verification().is_some());

    let raw_new = b"osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Test\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:0:0:80:\n";
    let file2 = OsuFile::read(raw_new.to_vec()).file;
    planned.replace_file(file2);
    assert!(planned.verification().is_none());
    let updated = planned.diff_summary();
    assert_eq!(updated.added, 1);
    assert_eq!(updated.removed, 1);
}

#[test]
fn validate_staged_samples_checks_safety_and_non_empty() {
    assert_eq!(validate_staged_samples([(Path::new("mix/normal-hitnormal2.wav"), b"RIFF".as_slice())]), None);
    assert!(validate_staged_samples([(Path::new("normal-hitnormal2.wav"), b"".as_slice())]).unwrap().contains("0 bytes"));
    assert!(validate_staged_samples([(Path::new(".."), b"RIFF".as_slice())]).unwrap().contains("missing a valid filename"));
}

#[test]
fn verify_single_planned_file_passes_for_matching_hitsounds_and_empty_diff() {
    let scratch = dawsu_test_support::Scratch::new("verify-pass");
    let root = scratch.path("");
    let file = OsuFile::read(ONE_HIT_OSU.to_vec()).file;
    let expected_hits = match dawsu_hitsounding::decompile(&file, &[], &|| false, &mut |_, _| {}) {
        dawsu_hitsounding::Decompiled::Done(h) => h,
        _ => panic!("expected decompile to succeed"),
    };
    let planned = PlannedFile::new(
        scratch.path("map.osu"),
        file.clone(),
        Some(ONE_HIT_OSU.to_vec()),
        VerifyExpectation::Hitsounds(expected_hits),
        false,
        Some(&file),
        None,
    );
    let input = input(&root, Ok(()));
    let report = verify_single_planned_file(&planned, None, &input);
    assert!(report.passed, "expected pass, got: {report:?}");
    assert_eq!(report.checks.len(), 4);
    assert!(report.checks.iter().all(|c| c.passed));

    let empty_file = OsuFile::read(EMPTY_OSU.to_vec()).file;
    let empty_planned = PlannedFile::new(scratch.path("empty.osu"), empty_file.clone(), None, VerifyExpectation::NewEmptyDiff, false, Some(&empty_file), None);
    let empty_report = verify_single_planned_file(&empty_planned, None, &input);
    assert!(empty_report.passed, "expected empty diff pass, got: {empty_report:?}");
}

#[test]
fn verify_single_planned_file_catches_parse_structure_hitsounds_and_sample_errors() {
    let scratch = dawsu_test_support::Scratch::new("verify-fail-paths");
    let root = scratch.path("");
    let ok_input = input(&root, Ok(()));

    // 1. Parse failure (missing osu file format header)
    let bad_header = OsuFile::read(b"[Metadata]\nVersion:Broken\n".to_vec()).file;
    let planned_bad = PlannedFile::new(scratch.path("bad.osu"), bad_header, None, VerifyExpectation::NewEmptyDiff, false, None, None);
    let rep = verify_single_planned_file(&planned_bad, None, &ok_input);
    assert!(!rep.passed);
    assert!(!rep.checks[0].passed);
    assert_eq!(rep.checks[0].id, "parse");

    // 2. Structure failure (altered red line + generated base missing Version)
    let base_file = OsuFile::read(EMPTY_OSU.to_vec()).file;
    let altered_red = OsuFile::read(
        b"osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Empty\n\n[TimingPoints]\n0,400,4,1,0,100,1,0\n\n[HitObjects]\n".to_vec(),
    )
    .file;
    let planned_red = PlannedFile::new(scratch.path("red.osu"), altered_red, None, VerifyExpectation::NewEmptyDiff, false, Some(&base_file), None);
    let rep_red = verify_single_planned_file(&planned_red, None, &ok_input);
    assert!(!rep_red.passed);
    assert!(rep_red.checks[0].passed);
    assert!(!rep_red.checks[1].passed);
    assert_eq!(rep_red.checks[1].id, "structure");

    let no_version =
        OsuFile::read(b"osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion: \n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n".to_vec())
            .file;
    let planned_base = PlannedFile::new(scratch.path("base.osu"), no_version.clone(), None, VerifyExpectation::NewEmptyDiff, true, Some(&no_version), None);
    assert!(planned_base.is_generated_base());
    let rep_base = verify_single_planned_file(&planned_base, None, &ok_input);
    assert!(!rep_base.checks[1].passed);
    assert!(rep_base.checks[1].detail.contains("Version"));

    // 3. Hitsounds failure (pre-envelope error and mismatch against NewEmptyDiff)
    let hit_file = OsuFile::read(ONE_HIT_OSU.to_vec()).file;
    let planned_hit = PlannedFile::new(scratch.path("hit.osu"), hit_file.clone(), None, VerifyExpectation::NewEmptyDiff, false, Some(&hit_file), None);
    let rep_hs = verify_single_planned_file(&planned_hit, None, &ok_input);
    assert!(!rep_hs.checks[2].passed);
    assert_eq!(rep_hs.checks[2].id, "hitsounds");

    let pre_err = (Some(1000.0), "Envelope overflow".to_owned());
    let rep_pre = verify_single_planned_file(&planned_hit, Some(&pre_err), &ok_input);
    assert!(!rep_pre.passed);
    assert_eq!(rep_pre.failure_time_ms, Some(1000.0));
    assert!(rep_pre.checks[2].detail.contains("Envelope overflow"));

    // 4. Sample check failure
    let empty_file = OsuFile::read(EMPTY_OSU.to_vec()).file;
    let planned_empty = PlannedFile::new(scratch.path("empty.osu"), empty_file.clone(), None, VerifyExpectation::NewEmptyDiff, false, Some(&empty_file), None);
    let bad_sample_input = input(&root, Err("Missing staged sample"));
    let rep_sample = verify_single_planned_file(&planned_empty, None, &bad_sample_input);
    assert!(!rep_sample.passed);
    assert!(!rep_sample.checks[3].passed);
    assert_eq!(rep_sample.checks[3].detail, "Missing staged sample");
}

#[test]
fn verify_planned_files_pre_write_preserves_three_stage_fail_fast_order() {
    let scratch = dawsu_test_support::Scratch::new("verify-pre-write-order");
    let root = scratch.path("");
    let path = scratch.path("target.osu");
    std::fs::write(&path, EMPTY_OSU).unwrap();
    let file = OsuFile::read(EMPTY_OSU.to_vec()).file;

    // Stage 1: on-disk mismatch fails before cached report or lazy build_input.
    let mut planned = PlannedFile::new(path.clone(), file.clone(), Some(ONE_HIT_OSU.to_vec()), VerifyExpectation::NewEmptyDiff, false, Some(&file), None);
    planned.verification = Some(FileVerificationReport { passed: false, failure_message: Some("Cached preview failure".into()), ..Default::default() });
    let build_calls = Cell::new(0usize);
    let err1 = verify_planned_files_pre_write(std::slice::from_ref(&planned), false, || {
        build_calls.set(build_calls.get() + 1);
        input(&root, Ok(()))
    })
    .unwrap_err();
    assert!(err1.contains("changed since this review"), "got: {err1}");
    assert_eq!(build_calls.get(), 0, "stage 1 must not invoke build_input");

    // Stage 2: cached failed verification fails before lazy build_input (even for hitsound_only).
    let err2 = verify_planned_files_pre_write(std::slice::from_ref(&planned), true, || {
        build_calls.set(build_calls.get() + 1);
        VerificationInput { is_hitsound_only: true, ..input(&root, Ok(())) }
    })
    .unwrap_err();
    assert!(err2.contains("Cached preview failure"), "got: {err2}");
    assert_eq!(build_calls.get(), 0, "stage 2 must not invoke build_input");

    // Stage 3: disk matches and cached report passed -> build_input runs and fresh check catches sample error.
    let mut planned_ok = PlannedFile::new(path.clone(), file.clone(), Some(EMPTY_OSU.to_vec()), VerifyExpectation::NewEmptyDiff, false, Some(&file), None);
    let summary = verify_planned_files(std::slice::from_mut(&mut planned_ok), &HashMap::new(), &input(&root, Ok(())));
    assert!(summary.passed);
    assert!(planned_ok.verification().is_some_and(|v| v.passed));

    let err3 = verify_planned_files_pre_write(std::slice::from_ref(&planned_ok), false, || {
        build_calls.set(build_calls.get() + 1);
        input(&root, Err("Late sample conflict"))
    })
    .unwrap_err();
    assert!(err3.contains("Late sample conflict"), "got: {err3}");
    assert_eq!(build_calls.get(), 1, "stage 3 must invoke build_input exactly once");
}
