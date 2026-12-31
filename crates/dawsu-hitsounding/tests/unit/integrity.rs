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
fn identical_diffs_have_no_findings() {
    let file = map("256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,2,2:0:0:0:\r\n100,100,3000,2,0,L|300:100,1,200,8|0,0:0|0:0,0:0:0:0:");
    let r = report(&file, &file);
    assert!(r.findings.is_empty() && r.pile_ups.is_empty(), "{r:?}");
    assert_eq!((r.missing, r.extra, r.volume_only, r.blocking, r.not_checked), (0, 0, 0, 0, 0));
    assert_eq!((r.child_objects, r.covered, r.compared), (4, 4, 4));
}

#[test]
fn child_missing_a_master_clap_is_missing() {
    let master = map("256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
    let r = report(&master, &map(PLAIN));
    assert_eq!((r.missing, r.extra, r.volume_only), (1, 0, 0), "{r:?}");
    assert_eq!(r.findings.len(), 1);
    let f = &r.findings[0];
    assert_eq!((f.kind, f.time.ms()), (FindingKind::Missing, 1000.0));
    assert_eq!(f.add, vec![std_lane(SampleSet::Soft, Hitsound::Clap, 1)]);
    assert!(f.remove.is_empty());
}

#[test]
fn child_extra_whistle_is_extra() {
    let child = map("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,2,0:0:0:0:");
    let r = report(&map(PLAIN), &child);
    assert_eq!((r.missing, r.extra, r.volume_only), (0, 1, 0), "{r:?}");
    let f = &r.findings[0];
    assert_eq!((f.kind, f.time.ms()), (FindingKind::Extra, 2000.0));
    assert_eq!(f.remove, vec![std_lane(SampleSet::Soft, Hitsound::Whistle, 1)]);
}

#[test]
fn different_sample_set_is_one_missing_and_extra_moment() {
    let master = map("256,192,1000,1,0,1:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:");
    let r = report(&master, &map(PLAIN));
    assert_eq!(r.findings.len(), 1, "{r:?}");
    assert_eq!((r.missing, r.extra), (1, 1));
    let f = &r.findings[0];
    assert_eq!(f.kind, FindingKind::MissingAndExtra);
    assert_eq!(r.discrepancies(), 1, "one moment, counted once");
    assert_eq!(f.add, vec![std_lane(SampleSet::Normal, Hitsound::Normal, 1)]);
    assert_eq!(f.remove, vec![std_lane(SampleSet::Soft, Hitsound::Normal, 1)]);
}

#[test]
fn master_moment_without_child_object_is_ignored() {
    let master = map("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,8,0:0:0:0:");
    let r = report(&master, &map(PLAIN));
    assert!(r.findings.is_empty(), "{r:?}");
    assert_eq!((r.child_objects, r.covered, r.compared), (2, 2, 2));
}

#[test]
fn custom_index_falling_back_to_skin_has_no_finding() {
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
fn volume_only_difference_is_volume_only() {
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
}

#[test]
fn per_lane_gains_show_mixed_gains() {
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
}

#[test]
fn layered_master_on_unimported_child_is_pile_up() {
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

#[test]
fn moment_count_mismatch_gives_not_checked_never_findings() {
    let file = map(PLAIN);
    let master = dec(&map("256,192,1000,1,8,0:0:0:0:\r\n256,192,2000,1,8,0:0:0:0:"), &[]);
    let p = plan(&master, &file, &file);
    let mut expected = p.expected_hitsounds.clone();
    expected.add_moment(SongTime::from_ms(1500.0), 100);
    let outcome = compare(&expected, &p.moments, &p.problems, &dec(&file, &[]), &[]);
    assert!(matches!(outcome, IntegrityOutcome::NotChecked(_)), "{outcome:?}");
}

#[test]
fn taiko_child_is_unsupported_mode() {
    let master = map(PLAIN);
    let outcome = run_with(&dec(&master, &[]), &master, &map_mode(1, PLAIN), &[]);
    assert_eq!(outcome, IntegrityOutcome::UnsupportedMode { mode: 1 });
}

#[test]
fn all_outside_tolerance_has_nothing_covered() {
    let master = map("256,192,1010,1,8,0:0:0:0:\r\n256,192,2010,1,8,0:0:0:0:");
    let r = report(&master, &map(PLAIN));
    assert_eq!((r.child_objects, r.covered, r.compared), (2, 0, 0), "{r:?}");
    assert!(r.findings.is_empty());
}

#[test]
fn stacked_child_objects_are_both_covered() {
    let child = map("256,192,1000,1,0,0:0:0:0:\r\n300,192,1000,1,0,0:0:0:0:");
    let r = report(&map("256,192,1000,1,0,0:0:0:0:"), &child);
    assert_eq!((r.child_objects, r.covered), (2, 2), "{r:?}");
}

/// A master with circles at 1000 and 3000 ms; no master moment near the slider tail (~3714 ms).
const MASTER_NO_TAIL: &str = "256,192,1000,1,0,0:0:0:0:\r\n100,100,3000,1,0,0:0:0:0:";

/// A child with a circle at 1000 and a slider at 3000 whose tail plays `edge`/`edge_set`.
fn child_with_tail(edge: u8, edge_set: &str) -> OsuFile {
    map(&format!("256,192,1000,1,0,0:0:0:0:\r\n100,100,3000,2,0,L|300:100,1,200,0|{edge},0:0|{edge_set},0:0:0:0:"))
}

#[test]
fn plain_uncovered_slider_tail_does_not_block_clean() {
    let r = report(&map(MASTER_NO_TAIL), &child_with_tail(0, "0:0"));
    assert_eq!((r.child_objects, r.covered, r.uncovered_neutral, r.child_only), (3, 2, 1, 0), "{r:?}");
    assert!(r.findings.is_empty());
    assert!(r.is_clean() && !r.import_would_change());
    assert_eq!(r.discrepancies(), 0);
}

#[test]
fn plain_uncovered_tail_in_another_sample_set_is_neutral() {
    let child = child_with_tail(0, "1:0");
    let tail = dec(&child, &[]).moments().iter().find(|m| matches!(m.place(), Place::SliderNode { node: 1, .. })).unwrap().clone();
    assert_eq!(tail.hits().cloned().collect::<Vec<_>>(), vec![std_lane(SampleSet::Normal, Hitsound::Normal, 1)]);
    let r = report(&map(MASTER_NO_TAIL), &child);
    assert_eq!((r.uncovered_neutral, r.child_only), (1, 0), "{r:?}");
    assert!(r.is_clean(), "{r:?}");
}

#[test]
fn uncovered_child_clap_is_child_only_extra() {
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
fn empty_master_is_nothing_to_compare_never_clean() {
    let r = report(&map(""), &map(PLAIN));
    assert!(r.nothing_to_compare(), "{r:?}");
    assert!(!r.is_clean());
    assert!(!r.import_would_change());
    assert_eq!(r.uncovered_neutral, 2, "plain circles are neutral even with nothing covered");
}

#[test]
fn coverage_counts_child_objects_with_a_master_moment() {
    let r = report(&map("256,192,1000,1,8,0:0:0:0:"), &map(PLAIN));
    assert_eq!((r.child_objects, r.covered, r.uncovered_neutral, r.child_only), (2, 1, 1, 0), "{r:?}");
    assert_eq!(r.missing, 1);
    assert!(!r.is_clean() && r.import_would_change());
}

#[test]
fn decompile_is_deterministic() {
    let files = [
        map("256,192,1000,1,8,0:0:0:0:\r\n100,100,3000,2,2,L|300:100,2,200,8|0|2,1:0|0:0|2:0,0:0:2:60:\r\n256,192,5000,12,4,6000,0:0:0:0:"),
        OsuFile::read(dawsu_test_support::save_pack_bytes("owner/catalyst-impetus-std.osu")).file,
    ];
    for file in &files {
        let (a, b) = (dec(file, &[]), dec(file, &[]));
        assert_eq!(a.moments().len(), b.moments().len());
        for (x, y) in a.moments().iter().zip(b.moments()) {
            assert_eq!((x.time(), x.place()), (y.time(), y.place()));
        }
    }
}
