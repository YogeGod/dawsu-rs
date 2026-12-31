use super::*;
use dawsu_foundation::{CustomIndex, SongTime};
use dawsu_hitsounding::integrity::PileUp;
use dawsu_hitsounding::model::Place;

fn whistle() -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(1) }
}

fn finding(ms: f64, kind: FindingKind) -> Finding {
    Finding {
        time: SongTime::from_ms(ms),
        place: Place::NoObject,
        kind,
        add: vec![whistle()],
        remove: vec![whistle()],
        volume: Some((70, 80)),
        mixed_gains: false,
    }
}

fn report() -> IntegrityReport {
    IntegrityReport {
        findings: vec![
            finding(1000.0, FindingKind::Missing),
            finding(2000.0, FindingKind::Extra),
            finding(3000.0, FindingKind::MissingAndExtra),
            finding(4000.0, FindingKind::ChildOnly),
            finding(5000.0, FindingKind::VolumeOnly),
        ],
        missing: 2,
        extra: 2,
        child_only: 1,
        volume_only: 1,
        compared: 4,
        covered: 4,
        child_objects: 5,
        ..IntegrityReport::default()
    }
}

#[test]
fn the_words_give_the_count_the_kind_and_the_reason() {
    let p = crate::theme::DARK;
    let say = |integrity: RowIntegrity| verdict(&integrity, false, &p).unwrap();
    let count = say(RowIntegrity::Report(report().into()));
    assert_eq!((count.text.as_str(), count.ink), ("4 differences", p.warning));
    assert!(count.tip.starts_with("4 differences from the main difficulty: 2 missing · 2 extra · 1 only in this difficulty · 1 volume only"), "{}", count.tip);
    let missing = IntegrityReport { findings: vec![finding(1000.0, FindingKind::Missing)], missing: 1, ..clean() };
    assert_eq!(say(RowIntegrity::Report(missing.into())).text, "1 missing");
    let matches = say(RowIntegrity::Report(clean().into()));
    assert_eq!((matches.text.as_str(), matches.ink), ("✓ Matches", p.play));
    let blocked = say(RowIntegrity::Report(IntegrityReport { blocking: 2, ..clean() }.into()));
    assert_eq!(blocked.text, "Copy blocked");
    assert!(blocked.tip.starts_with("Copy blocked: 2 objects need a green-line fix first"), "{}", blocked.tip);
    let layered = IntegrityReport { pile_ups: vec![PileUp { time: SongTime::from_ms(1.0), place: Place::NoObject, layers: vec![] }], ..clean() };
    let layered = say(RowIntegrity::Report(layered.into()));
    assert_eq!(layered.text, "1 difference", "a layered moment counts, never clean");
    assert!(layered.tip.contains("1 layered, not compared"), "{}", layered.tip);
    let why = say(RowIntegrity::NotChecked("it is empty".into()));
    assert_eq!((why.text.as_str(), why.tip.as_str()), ("Not compared", "Not compared: it is empty"));
    assert_eq!(say(RowIntegrity::Pending).tip, CHECKING);
    assert_eq!(verdict(&RowIntegrity::Master, false, &p), None);
    assert_eq!(verdict(&RowIntegrity::NoMaster, false, &p), None);
    let stale = verdict(&RowIntegrity::Report(report().into()), true, &p).unwrap();
    assert!(stale.tip.starts_with(CHECKING) && stale.ink != p.warning, "dimmed with Checking…");
}

fn clean() -> IntegrityReport {
    IntegrityReport { covered: 3, compared: 3, child_objects: 3, ..IntegrityReport::default() }
}

#[test]
fn blocked_slider_heads_name_the_slider_head_not_a_sample_mix() {
    let p = crate::theme::DARK;
    let heads = IntegrityReport { blocking: 2, blocking_slider_heads: 2, ..clean() };
    let tip = verdict(&RowIntegrity::Report(heads.into()), false, &p).unwrap().tip;
    assert!(tip.starts_with("Copy blocked: 2 slider heads need a fix first. A slider body shares one green line with its head"), "{tip}");
    assert!(tip.contains("sliderslide, slidertick or sliderwhistle file") && !tip.contains("sample mix on a green line"), "{tip}");
    assert!(!tip.contains("objects need"), "no other blocked objects: {tip}");
    let both = IntegrityReport { blocking: 3, blocking_slider_heads: 1, ..clean() };
    let tip = verdict(&RowIntegrity::Report(both.into()), false, &p).unwrap().tip;
    assert!(tip.starts_with("Copy blocked: 1 slider head needs a fix first."), "{tip}");
    assert!(tip.contains("2 objects need a green-line fix first. osu! cannot play the main difficulty's sounds there"), "{tip}");
}

#[test]
fn nothing_to_import_names_each_real_reason() {
    let text = |reports: &[IntegrityReport]| nothing_to_import_in(reports.iter());
    let heads = IntegrityReport { blocking: 1, blocking_slider_heads: 1, ..clean() };
    let objects = IntegrityReport { blocking: 1, ..clean() };
    let offset = IntegrityReport { child_objects: 3, uncovered_neutral: 3, ..IntegrityReport::default() };
    let own = IntegrityReport { child_only: 1, ..clean() };
    assert_eq!(
        text(&[heads.clone(), heads, objects, offset, own.clone(), own, clean()]),
        "Nothing to copy:\n\
             • 2 difficulties are blocked by slider heads that need a fix first (hover their \"Copy blocked\")\n\
             • 1 difficulty is blocked by objects that need a green-line fix first (hover its \"Copy blocked\")\n\
             • 1 difficulty: the main difficulty's hits do not line up with any of its objects (check the offset)\n\
             • 2 difficulties only have sounds of their own left: Copy keeps them, remove them by hand"
    );
    assert_eq!(text(&[clean()]), "Nothing to copy: no difficulty differs from the main one in a way Copy can fix");
}

#[test]
fn findings_read_as_osu_timestamps() {
    assert_eq!(stamp(61_234.0), "01:01:234");
    assert_eq!(finding_text(&finding(1000.0, FindingKind::Missing)), "Missing soft whistle");
    assert_eq!(finding_text(&finding(1000.0, FindingKind::MissingAndExtra)), "Missing soft whistle, extra soft whistle");
    assert_eq!(finding_text(&finding(1000.0, FindingKind::VolumeOnly)), "Volume 70%, main 80%");
    let clap3 = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(3) };
    assert_eq!(sound_name(&clap3), "drum clap 3");
}
