use super::super::view::View;
use super::*;

fn s(start: f64, end: f64) -> Section {
    Section { start, end, kind: SectionKind::Bookmark }
}

#[test]
fn section_hit_test_finds_section_by_time_even_when_sub_pixel() {
    // A 10 ms section in a 10-minute song: far under one pixel on a 1000 px lane.
    let sections = [s(0.0, 300_000.0), s(300_000.0, 300_010.0), s(300_010.0, 600_000.0)];
    let view = View::default();
    let m = view.mapping(0.0, 1000.0, 600_000.0);
    assert!(m.x_of(300_010.0) - m.x_of(300_000.0) < 1.0, "the middle section is sub-pixel");
    assert_eq!(section_at(&sections, 300_005.0), Some(1));
    assert_eq!(section_at(&sections, 300_000.0), Some(1), "a start belongs to its own section");
    assert_eq!(section_at(&sections, 300_010.0), Some(2), "an end belongs to the next section");
    assert_eq!(section_at(&sections, 0.0), Some(0));
    assert_eq!(section_at(&sections, 600_000.0), Some(2), "the song's end is in the last section");
    assert_eq!(section_at(&sections, -1.0), None);
    assert_eq!(section_at(&sections, 600_001.0), None);
    assert_eq!(section_at(&sections, f64::NAN), None);
    assert_eq!(section_at(&[], 5.0), None);
}

#[test]
fn neighbour_sections_get_different_shades_and_names() {
    let p = crate::theme::palette();
    let (a, b) = (fill(SectionKind::Bookmark, 1, &p), fill(SectionKind::Bookmark, 2, &p));
    assert_ne!(a, b, "neighbours never share a shade");
    // Clearly apart, not a near-identical grey (the r1 render read as one plain bar).
    assert!(a.a().abs_diff(b.a()) >= 20 || a.r().abs_diff(b.r()) >= 20, "{a:?} vs {b:?}");
    assert_eq!(fill(SectionKind::Kiai, 3, &p), super::super::rows::KIAI);
    assert_eq!(name(SectionKind::Lead, 0), "Start");
    assert_eq!(name(SectionKind::Kiai, 2), "Kiai");
    assert_eq!(name(SectionKind::Bookmark, 4), "Section 5");
}
