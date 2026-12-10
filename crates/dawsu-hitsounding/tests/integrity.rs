//! Cross-difficulty integrity (P3-03 S2) against real files and through a real Import write.

use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, SliderSound, Sound};
use dawsu_hitsounding::copy::{CopyOutcome, TargetOutcome, TargetPlan, copy_hitsounds};
use dawsu_hitsounding::integrity::{IntegrityOutcome, IntegrityReport, check, import_options};
use dawsu_hitsounding::{Decompiled, Hitsounds, decompile};
use dawsu_osu_format::OsuFile;

fn read(bytes: Vec<u8>) -> OsuFile {
    OsuFile::read(bytes).file
}

fn pack(name: &str) -> OsuFile {
    read(dawsu_test_support::save_pack_bytes(name))
}

fn dec(file: &OsuFile, folder: &[String]) -> Hitsounds {
    match decompile(file, folder, &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        other => panic!("{other:?}"),
    }
}

fn report(master: &Hitsounds, master_file: &OsuFile, child: &OsuFile, folder: &[String]) -> IntegrityReport {
    match check(master, master_file, child, folder, &import_options(), &|| false) {
        IntegrityOutcome::Report(r) => r,
        other => panic!("{other:?}"),
    }
}

fn plan(master: &Hitsounds, master_file: &OsuFile, child: &OsuFile, folder: &[String]) -> TargetPlan {
    match copy_hitsounds(master, master_file, std::slice::from_ref(child), folder, &import_options(), &|| false, &mut |_, _| {}) {
        CopyOutcome::Targets(mut t) => match t.remove(0) {
            TargetOutcome::Planned(p) => *p,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// The custom-index sample files the master names (index 2 and up), as a folder listing would
/// hold them: the catalyst master's own custom samples.
fn custom_files(master: &Hitsounds) -> Vec<String> {
    let mut names: Vec<String> = master
        .moments()
        .iter()
        .flat_map(|m| m.hits().cloned().collect::<Vec<_>>())
        .filter_map(|lane| match lane {
            SampleIdentity::Standard { set, sound, index } if index.get() >= 2 => {
                let set = match set {
                    SampleSet::Normal => "normal",
                    SampleSet::Soft => "soft",
                    SampleSet::Drum => "drum",
                };
                let sound = match sound {
                    Sound::Hit(Hitsound::Normal) => "hitnormal",
                    Sound::Hit(Hitsound::Whistle) => "hitwhistle",
                    Sound::Hit(Hitsound::Finish) => "hitfinish",
                    Sound::Hit(Hitsound::Clap) => "hitclap",
                    Sound::Slider(SliderSound::Slide) => "sliderslide",
                    Sound::Slider(SliderSound::Whistle) => "sliderwhistle",
                    Sound::Slider(SliderSound::Tick) => "slidertick",
                };
                Some(format!("{set}-{sound}{}.wav", index.get()))
            }
            _ => None,
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The S1 step 0 probe's numbers on the save-pack catalyst pair under `import_options()`:
/// clean single green-line placement (no `+6 ms` / `+7 ms` restore stacks) drops blocking
/// `LookupWindowTaken` problems to 0, with or without the master's custom files.
#[test]
fn catalyst_pair_reports_real_blocking_count() {
    let master_file = pack("owner/catalyst-hitsound-diff.osu");
    let child_file = pack("owner/catalyst-impetus-std.osu");
    let folder = custom_files(&dec(&master_file, &[]));
    assert_eq!(folder.len(), 32, "{folder:?}");
    let master = dec(&master_file, &folder);
    let r = report(&master, &master_file, &child_file, &folder);
    eprintln!(
        "catalyst: blocking={} not_checked={} missing={} extra={} volume_only={} child_only={} uncovered_neutral={} pile_ups={} covered={} child_objects={}",
        r.blocking,
        r.not_checked,
        r.missing,
        r.extra,
        r.volume_only,
        r.child_only,
        r.uncovered_neutral,
        r.pile_ups.len(),
        r.covered,
        r.child_objects
    );
    assert_eq!((r.blocking, r.not_checked), (0, 0), "{r:?}");
    assert!(r.pile_ups.is_empty());
    assert!(!r.is_clean() && r.import_would_change(), "unblocked dirty row can be imported");
    assert_eq!((r.findings.len(), r.discrepancies()), (811, 811), "each MissingAndExtra moment counts once");
    let empty = report(&dec(&master_file, &[]), &master_file, &child_file, &[]);
    assert_eq!(empty.blocking, 0, "{empty:?}");
}

/// Check, Import (the plan's file written and read back), check again: clean. The pair has no
/// blocking problem, no pile-up and no child-only sound.
#[test]
fn import_then_check_is_clean() {
    let master_file = read(map(
        "256,192,1000,1,8,0:0:2:70:\r\n256,192,2000,1,2,2:0:0:0:\r\n100,100,3000,2,4,L|300:100,1,200,8|2,1:0|2:0,0:0:0:0:\r\n256,192,5000,1,0,0:0:0:0:\r\n256,192,6000,1,0,0:0:0:0:",
    ));
    let child_file = read(map(
        "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n100,100,3000,2,0,L|300:100,1,200,0|0,0:0|0:0,0:0:0:0:\r\n256,192,5000,1,2,0:0:0:0:\r\n256,192,6000,1,0,0:0:0:40:",
    ));
    let folder = vec!["soft-hitclap2.wav".to_string()];
    let master = dec(&master_file, &folder);
    let before = report(&master, &master_file, &child_file, &folder);
    assert!(before.missing > 0 && before.extra > 0 && before.volume_only > 0, "the first check must be dirty: {before:?}");
    assert_eq!((before.blocking, before.child_only, before.unresolved_pile_ups()), (0, 0, 0), "{before:?}");
    assert!(before.import_would_change() && !before.is_clean());

    let imported = read(plan(&master, &master_file, &child_file, &folder).file.to_bytes());
    let after = report(&master, &master_file, &imported, &folder);
    assert!(after.is_clean(), "{after:?}");
    assert_eq!(after.discrepancies(), 0);
    assert!(!after.import_would_change(), "{after:?}");
    assert_eq!(after.not_checked, before.not_checked);
}

/// The real catalyst pair, now that clean single green-line placement unblocks every moment:
/// Import, read back, check again: every moment plays as the master's (no lost volume, index or
/// sample-set change behind the rewritten copy snapshot).
#[test]
fn catalyst_import_then_check_is_clean() {
    let master_file = pack("owner/catalyst-hitsound-diff.osu");
    let child_file = pack("owner/catalyst-impetus-std.osu");
    let folder = custom_files(&dec(&master_file, &[]));
    let master = dec(&master_file, &folder);
    let p = plan(&master, &master_file, &child_file, &folder);
    assert!(p.problems.is_empty(), "{:?}", p.problems);
    let imported = read(p.file.to_bytes());
    let after = report(&master, &master_file, &imported, &folder);
    assert!(after.is_clean(), "{after:?}");
    assert_eq!(after.discrepancies(), 0);
    assert!(!after.import_would_change(), "{after:?}");

    // The same check on the copy snapshot's own run (Merge defaults, no folder listing).
    let snapshot = read(std::fs::read(dawsu_test_support::workspace_root().join("tests/fixtures/copy-snapshots/catalyst-merge.osu")).unwrap());
    let merge = dawsu_hitsounding::copy::CopyOptions::default();
    let master = dec(&master_file, &[]);
    let after = match check(&master, &master_file, &snapshot, &[], &merge, &|| false) {
        IntegrityOutcome::Report(r) => r,
        other => panic!("{other:?}"),
    };
    assert!(after.is_clean() && after.discrepancies() == 0, "{after:?}");
}

fn map(objects: &str) -> Vec<u8> {
    format!("osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\nMode: 0\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[Events]\r\n\r\n[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n\r\n[HitObjects]\r\n{objects}\r\n")
        .into_bytes()
}

/// m9: one check on the catalyst pair, timed. Run with `--ignored --nocapture`.
#[test]
#[ignore]
fn catalyst_check_timing() {
    let master_file = pack("owner/catalyst-hitsound-diff.osu");
    let child_file = pack("owner/catalyst-impetus-std.osu");
    let folder = custom_files(&dec(&master_file, &[]));
    let master = dec(&master_file, &folder);
    let started = std::time::Instant::now();
    let r = report(&master, &master_file, &child_file, &folder);
    eprintln!("catalyst check took {} ms (blocking={})", started.elapsed().as_millis(), r.blocking);
}
