use super::*;
use dawsu_application::mapset_overview::sections::SectionKind;

fn items_at(times: &[f64]) -> Vec<Item> {
    times.iter().map(|&ms| Item { ms, text: String::new(), missing: false }).collect()
}

#[test]
fn items_stand_under_their_section() {
    let s = |start, end, kind| Section { start, end, kind };
    let sections = [s(0.0, 1000.0, SectionKind::Lead), s(1000.0, 2000.0, SectionKind::Kiai), s(2000.0, 3000.0, SectionKind::Bookmark)];
    let items = items_at(&[100.0, 999.0, 2000.0, 3500.0]);
    let heading = |name: &str, from, to, count| Line::Section { name: name.into(), from, to, count };
    assert_eq!(
        lines(&items, &sections),
        vec![heading("Start", 0.0, 1000.0, 2), Line::Item(0), Line::Item(1), heading("Section 3", 2000.0, 3000.0, 2), Line::Item(2), Line::Item(3)],
        "a section without differences has no heading, and a time past the end belongs to the last one"
    );
    assert_eq!(lines(&items, &[]).len(), 4, "no sections: no headings");
    assert!(lines(&[], &sections).is_empty());
}

#[test]
fn previous_and_next_go_from_the_playhead_and_round() {
    let items = items_at(&[1000.0, 2000.0, 3000.0]);
    assert_eq!(step(&items, None, 1500.0, true), Some(1));
    assert_eq!(step(&items, None, 1500.0, false), Some(0));
    assert_eq!(step(&items, Some(1), 0.0, true), Some(2));
    assert_eq!((step(&items, Some(2), 0.0, true), step(&items, Some(0), 0.0, false)), (Some(0), Some(2)));
    assert_eq!((step(&items, None, 9000.0, true), step(&items, None, 0.0, false)), (Some(0), Some(2)));
    assert_eq!(step(&items, Some(9), 0.0, true), Some(0), "a stale choice starts from the playhead");
    assert_eq!(step(&[], None, 0.0, true), None);
}
