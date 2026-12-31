use super::*;
use dawsu_foundation::SongTime;

fn found(written: usize, left_out: usize, no_object: usize) -> Found {
    Found { hits: HitCounts { written, left_out, no_object, ..HitCounts::default() }, ..Found::default() }
}

#[test]
fn every_case_has_its_own_status() {
    use Tone::*;
    assert_eq!(status(&found(18, 0, 0)), [(Good, "✓ all 18 hits".into())]);
    assert_eq!(status(&found(1, 0, 0)), [(Good, "✓ 1 hit".into())]);
    assert_eq!(status(&found(200, 0, 1300)), [(Good, "✓ 200 hits".into()), (Quiet, "1,300 have no object here".into())]);
    assert_eq!(status(&found(16, 2, 0)), [(Warning, "16 of 18 hits".into())]);
    assert_eq!(status(&found(0, 1, 1)), [(Warning, "0 of 1 hit".into()), (Quiet, "1 has no object here".into())]);
    assert_eq!(status(&Found { nearest_ms: Some(12.4), ..found(0, 0, 5) }), [(Warning, "no hits land here, the nearest object is 12 ms away".into())]);
    assert_eq!(status(&found(0, 0, 5)), [(Warning, "this difficulty has no objects".into())]);
    assert_eq!(status(&found(0, 0, 0)), [(Quiet, "no hits to copy".into())]);
    let mania = Found { skipped: Some("osu!mania difficulty, not supported".into()), ..Found::default() };
    assert_eq!(status(&mania), [(Quiet, "osu!mania difficulty, not supported".into())]);
    assert_eq!(status(&Found { failed: Some("a clap is gone".into()), ..found(18, 0, 0) }), [(Error, MISTAKE.into())]);
    let later = Found { hits: HitCounts { written: 4, replaced: 2, ..HitCounts::default() }, ..Found::default() };
    assert_eq!(status(&later), [(Good, "✓ 4 hits".into()), (Quiet, "2 gave way to later hits".into())]);
}

#[test]
fn missing_objects_are_counted_from_every_hit() {
    assert_eq!(no_object(&HitCounts { written: 4, ..HitCounts::default() }), None);
    let hits = HitCounts { written: 300, left_out: 10, kept: 12, replaced: 6, no_object: 640, others_left_out: 99 };
    assert!(no_object(&hits).unwrap().starts_with("640 of 968 hits have no object in this difficulty and are not copied."), "other objects are not hits");
}

#[test]
fn reasons_are_plain_and_carry_the_distance() {
    let t = SongTime::from_ms(0.0);
    assert_eq!(why(&MomentOutcome::OutsideTolerance { nearest_target: t, distance_ms: 6.0 }), "No object here. The nearest is 6 ms away.");
    let no_room = MomentOutcome::DoesNotFit { target_time: t, target_place: dawsu_hitsounding::Place::NoObject, reason: ProblemKind::LookupWindowTaken };
    assert_eq!(why(&no_room), "Doesn't fit: another green line or hit is too close. The map keeps its sound here.");
    assert_eq!(do_not_fit(2, &reason(&ProblemKind::LookupWindowTaken)), "2 hits don't fit: another green line or hit is too close.");
    assert_eq!(others_keep(1, "x"), "1 other object keeps its sound: x.");
    assert_eq!(extras(0, 0, 0), None);
    assert_eq!(extras(6, 1, 0).as_deref(), Some("6 slider ends muted · 1 object without a hit gets the extra sound"));
    assert_eq!((time(27_750.0).as_str(), time(-250.0).as_str()), ("00:27.750", "-00:00.250"));
}

#[test]
fn the_button_says_how_many_and_what_holds_it_back() {
    assert_eq!([0, 1, 3].map(export_label), ["Export", "Export to 1 difficulty", "Export to 3 difficulties"]);
    assert_eq!(blocked(Block::default()), None);
    assert_eq!(blocked(Block { checking: true, ..Block::default() }), Some("Checking…"));
    assert_eq!(blocked(Block { checking: true, busy: true, ..Block::default() }), Some("Another job is still running"));
    assert_eq!(blocked(Block { none_on: true, checking: true, ..Block::default() }), Some("Switch on a difficulty first"));
    assert_eq!(blocked(Block { writing: true, checking: true, ..Block::default() }), Some("Exporting…"));
    assert_eq!(blocked(Block { failed: true, ..Block::default() }), Some("Switch the difficulty with the mistake off first"));
    assert_eq!(blocked(Block { none_written: true, ..Block::default() }), Some("None of these difficulties can be written"));
}
