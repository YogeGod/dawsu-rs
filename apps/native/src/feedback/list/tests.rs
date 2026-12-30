use super::*;
use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map, palette_lock, wheel};
use dawsu_test_support::Scratch;
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

struct Checklist {
    notes: Notes,
    review: Review,
    selected: usize,
}

fn pasted(scratch: &Scratch, text: &str) -> Harness<'static, Checklist> {
    let (path, _) = copy_synthetic_multi_diff(scratch);
    let mut editor = build_harness(scratch);
    open_copied_map(&mut editor, path);
    let revision = editor.state().app.notes_revision().unwrap();
    let mut notes = Notes { key: revision.key.clone(), comments: vec![], reminder: None };
    notes.add(text).unwrap();
    // Isolate the actual list from difficulty scoring and asynchronous refresh.
    let review = Review { revision, selection: None, scores: vec![], total: 0, skipped: 0, choices: vec![] };
    Harness::builder().with_size(vec2(640., 800.)).with_context_setup(theme::apply).allow_missing_glyphs().build_ui_state(
        |ui, s: &mut Checklist| checklist(ui, &mut s.notes, &s.review, &mut None, &mut false, &mut s.selected),
        Checklist { notes, review, selected: 0 },
    )
}

#[test]
fn review406_kittest_long_shared_comment_bounds_preview_only() {
    let _palette = palette_lock();
    let scratch = Scratch::new("notes-long-preview");
    // A few targets suffice to expose unbounded layout without forcing 512 huge galleys in CI.
    let text = format!("Mira: 01:32:000 01:33:000 01:34:000 01:35:000 {}end of original", "é ".repeat(20_000));
    let mut h = pasted(&scratch, &text);
    h.run_steps(2);
    assert_eq!(h.state().notes.comments[0].rows.len(), 4);
    let first = h.get_by_label_contains("Comment 1 ·");
    let bytes = first.accesskit_node().label().unwrap().len();
    let preview = h
        .output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("Mira:") => Some(t.galley.text().len()),
            _ => None,
        })
        .max()
        .expect("visible comment preview");
    assert!(preview <= 2048 && bytes <= 2304, "preview {preview} bytes, button {bytes} bytes");
    h.get_by_label("Original conversation").click();
    h.run_steps(5);
    assert_eq!(h.state().notes.comments[0].text, text);
    assert!(h.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == text)));
}

#[test]
fn review406_kittest_feedback_only_builds_nearby_targets_and_scrolls_to_last() {
    let _palette = palette_lock();
    let scratch = Scratch::new("notes-many-targets");
    let text = (0..512).map(|i| format!("00:01:{i:03} check\n")).collect::<String>();
    let mut h = pasted(&scratch, &text);
    h.run_steps(2);
    assert_eq!(h.state().notes.comments.len(), 512);
    // The 280-point viewport fits about five cards. Allow overscan, count actual
    // widget labels and laid-out text, including shapes outside the clip rect.
    let labels = h.query_all_by_label_contains("Comment ").count();
    let previews = h.output().shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("check"))).count();
    assert!((1..=16).contains(&previews) && (1..=16).contains(&labels), "{labels} labels, {previews} previews");
    let pos = h.get_by_label_contains("Comment 1 ·").rect().center();
    wheel(&mut h, pos, egui::MouseWheelUnit::Point, vec2(0., -100_000.), egui::Modifiers::NONE);
    h.run_steps(8);
    h.get_by_label_contains("Comment 512 ·").click();
    h.run_steps(3);
    assert_eq!(h.state().selected, 511);
    h.get_by_label("Intentional").click();
    h.run_steps(3);
    let groups = &h.state().notes.comments;
    assert!(groups[511].rows[0].decision == Decision::Intentional);
    assert!(groups[0].rows[0].decision == Decision::Open);
    assert_eq!(groups.iter().map(|g| g.text.as_str()).collect::<String>(), text);
}
