use super::*;
use crate::copy::TargetPlan;
use crate::model::MomentId;
use crate::test_hits::std as std_lane;
use dawsu_foundation::{Hitsound, SampleSet};

fn read(text: &str) -> OsuFile {
    OsuFile::read(text.as_bytes().to_vec()).file
}

fn map_mode(mode: u8, objects: &str) -> OsuFile {
    read(&format!(
        "osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\nMode: {mode}\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[Events]\r\n\r\n[TimingPoints]\r\n0,500,4,2,1,60,1,0\r\n\r\n[HitObjects]\r\n{objects}\r\n"
    ))
}

fn map(objects: &str) -> OsuFile {
    map_mode(0, objects)
}

fn dec(file: &OsuFile, folder: &[String]) -> Hitsounds {
    match decompile(file, folder, &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        other => panic!("{other:?}"),
    }
}

fn run_with(master: &Hitsounds, master_file: &OsuFile, child: &OsuFile, folder: &[String]) -> IntegrityOutcome {
    check(master, master_file, child, folder, &import_options(), &|| false)
}

fn report_with(master: &Hitsounds, master_file: &OsuFile, child: &OsuFile, folder: &[String]) -> IntegrityReport {
    match run_with(master, master_file, child, folder) {
        IntegrityOutcome::Report(r) => r,
        other => panic!("{other:?}"),
    }
}

fn report(master: &OsuFile, child: &OsuFile) -> IntegrityReport {
    report_with(&dec(master, &[]), master, child, &[])
}

fn plan(master: &Hitsounds, master_file: &OsuFile, child: &OsuFile) -> TargetPlan {
    match copy_hitsounds(master, master_file, std::slice::from_ref(child), &[], &import_options(), &|| false, &mut |_, _| {}) {
        CopyOutcome::Targets(mut t) => match t.remove(0) {
            TargetOutcome::Planned(p) => *p,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

const PLAIN: &str = "256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:";

#[test]
fn the_check_counts_only_objects_that_the_hitsound_difficulty_reaches() {
    let file = map("256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,2,2:0:0:0:\r\n100,100,3000,2,0,L|300:100,1,200,8|0,0:0|0:0,0:0:0:0:");
    let r = report(&file, &file);
    assert!(r.findings.is_empty() && r.pile_ups.is_empty(), "{r:?}");
    assert_eq!((r.missing, r.extra, r.volume_only, r.blocking, r.not_checked), (0, 0, 0, 0, 0));
    assert_eq!((r.child_objects, r.covered, r.compared), (4, 4, 4));

    // A hit without an object in the difficulty is ignored.
    let master = map("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,8,0:0:0:0:");
    let r = report(&master, &map(PLAIN));
    assert!(r.findings.is_empty(), "{r:?}");
    assert_eq!((r.child_objects, r.covered, r.compared), (2, 2, 2));

    // Stacked objects both count.
    let child = map("256,192,1000,1,0,0:0:0:0:\r\n300,192,1000,1,0,0:0:0:0:");
    let r = report(&map("256,192,1000,1,0,0:0:0:0:"), &child);
    assert_eq!((r.child_objects, r.covered), (2, 2), "{r:?}");

    // 10 ms away is out of reach.
    let master = map("256,192,1010,1,8,0:0:0:0:\r\n256,192,2010,1,8,0:0:0:0:");
    let r = report(&master, &map(PLAIN));
    assert_eq!((r.child_objects, r.covered, r.compared), (2, 0, 0), "{r:?}");
    assert!(r.findings.is_empty());

    // One of two objects reached.
    let r = report(&map("256,192,1000,1,8,0:0:0:0:"), &map(PLAIN));
    assert_eq!((r.child_objects, r.covered, r.uncovered_neutral, r.child_only), (2, 1, 1, 0), "{r:?}");
    assert_eq!(r.missing, 1);
    assert!(!r.is_clean() && r.import_would_change());
}

#[test]
fn a_missing_an_extra_and_another_sound_are_found_at_their_time() {
    // A missing clap.
    let master = map("256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
    let r = report(&master, &map(PLAIN));
    assert_eq!((r.missing, r.extra, r.volume_only), (1, 0, 0), "{r:?}");
    assert_eq!(r.findings.len(), 1);
    let f = &r.findings[0];
    assert_eq!((f.kind, f.time.ms()), (FindingKind::Missing, 1000.0));
    assert_eq!(f.add, vec![std_lane(SampleSet::Soft, Hitsound::Clap, 1)]);
    assert!(f.remove.is_empty());

    // An extra whistle.
    let child = map("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,2,0:0:0:0:");
    let r = report(&map(PLAIN), &child);
    assert_eq!((r.missing, r.extra, r.volume_only), (0, 1, 0), "{r:?}");
    let f = &r.findings[0];
    assert_eq!((f.kind, f.time.ms()), (FindingKind::Extra, 2000.0));
    assert_eq!(f.remove, vec![std_lane(SampleSet::Soft, Hitsound::Whistle, 1)]);

    // Another sample set is one finding.
    let master = map("256,192,1000,1,0,1:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
    let r = report(&master, &map(PLAIN));
    assert_eq!(r.findings.len(), 1, "{r:?}");
    assert_eq!((r.missing, r.extra), (1, 1));
    let f = &r.findings[0];
    assert_eq!(f.kind, FindingKind::MissingAndExtra);
    assert_eq!(r.discrepancies(), 1, "one moment, counted once");
    assert_eq!(f.add, vec![std_lane(SampleSet::Normal, Hitsound::Normal, 1)]);
    assert_eq!(f.remove, vec![std_lane(SampleSet::Soft, Hitsound::Normal, 1)]);

    // Another index that plays the same sound is none.
    let master = map("256,192,1000,1,8,0:0:2:0:\r\n256,192,2000,1,0,0:0:0:0:");
    let child = map("256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
    let r = report(&master, &child);
    assert!(r.findings.is_empty(), "index 2 has no file, so it plays the skin's clap: {r:?}");
    // With the file in the folder, index 2 plays it, and the child's skin clap differs.
    let folder = vec!["soft-hitclap2.wav".to_string()];
    let r = report_with(&dec(&master, &folder), &master, &child, &folder);
    assert_eq!(r.findings.len(), 1, "{r:?}");
    assert_eq!(r.findings[0].kind, FindingKind::MissingAndExtra);
}

#[test]
fn another_volume_is_found_but_leaves_the_difficulty_clean() {
    let master = map("256,192,1000,1,0,0:0:0:80:\r\n256,192,2000,1,0,0:0:0:0:");
    let child = map("256,192,1000,1,0,0:0:0:40:\r\n256,192,2000,1,0,0:0:0:0:");
    let r = report(&master, &child);
    assert_eq!((r.missing, r.extra, r.volume_only), (0, 0, 1), "{r:?}");
    let f = &r.findings[0];
    assert_eq!((f.kind, f.volume, f.mixed_gains), (FindingKind::VolumeOnly, Some((40, 80)), false));
    assert!(f.add.is_empty() && f.remove.is_empty());
    assert!(r.is_clean(), "another volume alone does not block clean");
    assert!(r.import_would_change());
    assert_eq!(r.discrepancies(), 0);

    // Several volumes in one hit.
    // A plan with per-lane gains on one moment: compared through the plan's expected state,
    // since a file child holds one volume per moment.
    let file = map("256,192,1000,1,8,0:0:0:80:\r\n256,192,2000,1,0,0:0:0:0:");
    let master = dec(&file, &[]);
    let p = plan(&master, &file, &file);
    let mut expected = p.expected_hitsounds.clone();
    expected.set_hit_volume(MomentId(0), &std_lane(SampleSet::Soft, Hitsound::Clap, 1), 30);
    let IntegrityOutcome::Report(r) = compare(&expected, &p.moments, &p.problems, &dec(&file, &[]), &[]) else {
        panic!("not a report");
    };
    assert_eq!(r.volume_only, 1, "{r:?}");
    let f = &r.findings[0];
    assert_eq!((f.kind, f.volume, f.mixed_gains), (FindingKind::VolumeOnly, None, true));
}

#[test]
fn blocking_problem_is_counted_not_compared() {
    // Node 1 of a 3.6 ms span slider asks for its own volume: its green line would be read by
    // the head and the body too, so compile refuses it (LookupWindowTaken).
    let file = map("100,100,1000,2,0,L|101:100,3,1");
    let mut master = dec(&file, &[]);
    let node1 = master.moments().iter().position(|m| matches!(m.place(), Place::SliderNode { node: 1, .. })).unwrap();
    master.set_volume(MomentId(node1), 77);
    let r = report_with(&master, &file, &file, &[]);
    assert_eq!(r.blocking, 1, "{r:?}");
    assert_eq!(r.not_checked, 1);
    assert_eq!(r.compared + r.pile_ups.len() + r.not_checked, r.covered);
    assert!(r.findings.is_empty(), "the blocked moment is not compared: {r:?}");
    assert!(r.pile_ups.is_empty());
    assert_eq!(r.missing + r.extra + r.child_only + r.unresolved_pile_ups(), 0, "nothing else to flag: {r:?}");
    assert!(!r.is_clean());
    assert!(!r.import_would_change(), "Copy refuses the plan while a blocking problem is left");

    // Layered sounds that are not imported yet are counted the same way.
    let master = map("256,192,1000,1,0,0:0:0:0:\r\n300,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
    let r = report(&master, &map(PLAIN));
    assert_eq!(r.pile_ups.len(), 1, "{r:?}");
    let pile = &r.pile_ups[0];
    assert_eq!(pile.time.ms(), 1000.0);
    assert_eq!(pile.layers.len(), 3, "hitnormal twice and a clap: {pile:?}");
    assert_eq!((r.blocking, r.not_checked, r.compared), (0, 0, 1));
    assert_eq!(r.compared + r.pile_ups.len() + r.not_checked, r.covered);
    assert!(r.findings.is_empty(), "a pile-up is never compared as Missing or Extra: {r:?}");
    assert_eq!((r.unresolved_pile_ups(), r.missing, r.extra, r.child_only, r.blocking), (1, 0, 0, 0, 0), "{r:?}");
    assert!(!r.is_clean());
    assert!(r.import_would_change());
    assert_eq!(r.discrepancies(), 1);
}

/// A master with circles at 1000 and 3000 ms; no master moment near the slider tail (~3714 ms).
const MASTER_NO_TAIL: &str = "256,192,1000,1,0,0:0:0:0:\r\n100,100,3000,1,0,0:0:0:0:";

/// A child with a circle at 1000 and a slider at 3000 whose tail plays `edge`/`edge_set`.
fn child_with_tail(edge: u8, edge_set: &str) -> OsuFile {
    map(&format!("256,192,1000,1,0,0:0:0:0:\r\n100,100,3000,2,0,L|300:100,1,200,0|{edge},0:0|{edge_set},0:0:0:0:"))
}

#[test]
fn an_uncovered_slider_end_counts_only_when_it_plays_an_addition() {
    let r = report(&map(MASTER_NO_TAIL), &child_with_tail(0, "0:0"));
    assert_eq!((r.child_objects, r.covered, r.uncovered_neutral, r.child_only), (3, 2, 1, 0), "{r:?}");
    assert!(r.findings.is_empty());
    assert!(r.is_clean() && !r.import_would_change());
    assert_eq!(r.discrepancies(), 0);

    // Another sample set alone does not count.
    let child = child_with_tail(0, "1:0");
    let tail = dec(&child, &[]).moments().iter().find(|m| matches!(m.place(), Place::SliderNode { node: 1, .. })).unwrap().clone();
    assert_eq!(tail.hits().cloned().collect::<Vec<_>>(), vec![std_lane(SampleSet::Normal, Hitsound::Normal, 1)]);
    let r = report(&map(MASTER_NO_TAIL), &child);
    assert_eq!((r.uncovered_neutral, r.child_only), (1, 0), "{r:?}");
    assert!(r.is_clean(), "{r:?}");

    // A clap does.
    let r = report(&map(MASTER_NO_TAIL), &child_with_tail(8, "0:0"));
    assert_eq!((r.uncovered_neutral, r.child_only, r.extra, r.missing), (0, 1, 0, 0), "{r:?}");
    assert_eq!(r.findings.len(), 1);
    let f = &r.findings[0];
    assert_eq!(f.kind, FindingKind::ChildOnly);
    assert!(matches!(f.place, Place::SliderNode { node: 1, .. }), "{f:?}");
    assert!(f.add.is_empty());
    assert!(f.remove.contains(&std_lane(SampleSet::Soft, Hitsound::Clap, 1)), "{f:?}");
    assert!(!r.is_clean(), "{r:?}");
    assert!(!r.import_would_change(), "Import keeps child-only sounds: {r:?}");
    assert!(!r.nothing_to_compare());
    assert_eq!(r.discrepancies(), 1);
}

#[test]
fn a_check_that_cannot_compare_says_so_and_is_never_clean() {
    // An empty hitsound difficulty.
    let r = report(&map(""), &map(PLAIN));
    assert!(r.nothing_to_compare(), "{r:?}");
    assert!(!r.is_clean());
    assert!(!r.import_would_change());
    assert_eq!(r.uncovered_neutral, 2, "plain circles are neutral even with nothing covered");

    // Another number of hits than planned.
    let file = map(PLAIN);
    let master = dec(&map("256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,8,0:0:0:0:"), &[]);
    let p = plan(&master, &file, &file);
    let mut expected = p.expected_hitsounds.clone();
    expected.add_moment(SongTime::from_ms(1500.0), 100);
    let outcome = compare(&expected, &p.moments, &p.problems, &dec(&file, &[]), &[]);
    assert!(matches!(outcome, IntegrityOutcome::NotChecked(_)), "{outcome:?}");

    // A taiko difficulty.
    let master = map(PLAIN);
    let outcome = run_with(&dec(&master, &[]), &master, &map_mode(1, PLAIN), &[]);
    assert_eq!(outcome, IntegrityOutcome::UnsupportedMode { mode: 1 });
}

/// Export puts a silent hitnormal under a clap that is drawn alone. It hides nothing else: a sound that
/// is missing, or that should play twice, still shows.
#[test]
fn a_silent_hitnormal_is_no_difference_and_hides_none() {
    let files = ["soft-hitclap5.wav", "soft-hitnormal5.wav", "soft-hitwhistle5.wav"].map(str::to_owned);
    let silent = HashSet::from(["soft-hitnormal5.wav".to_owned()]);
    let heard = |master: &Hitsounds, file: &OsuFile, child: &OsuFile, files: &[String]| match check_heard(
        master,
        file,
        child,
        files,
        &silent,
        &import_options(),
        &|| false,
    ) {
        IntegrityOutcome::Report(report) => report,
        other => panic!("{other:?}"),
    };
    let clap = "256,192,1000,1,8,2:2:5:80:";
    let child = map(clap);
    let mut alone = dec(&child, &files);
    alone.remove_hit(MomentId(0), &std_lane(SampleSet::Soft, Hitsound::Normal, 5));
    let r = heard(&alone, &child, &child, &files);
    assert!(r.is_clean(), "{r:?}");

    // On Linux two files can differ only in capitals, and the first one is the one that plays.
    let mut capitals = vec!["Soft-hitnormal5.wav".to_owned()];
    capitals.extend(files.iter().cloned());
    let r = heard(&alone, &child, &child, &capitals);
    assert!(!r.is_clean(), "the hitnormal that plays can be heard: {r:?}");

    for (what, second) in [("a whistle is missing", "256,192,1000,1,2,2:2:5:40:"), ("the clap plays twice", clap)] {
        let master = map(&format!("{clap}\r\n{second}"));
        let r = heard(&dec(&master, &files), &master, &child, &files);
        assert_eq!((r.is_clean(), r.pile_ups.len()), (false, 1), "{what}: {r:?}");
    }
}
