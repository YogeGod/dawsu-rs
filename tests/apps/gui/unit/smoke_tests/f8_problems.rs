//! P3-01 S5: F8 / Shift+F8 and the status bar's Next problem step through Save's problems.

use super::export_review_list::position;
use super::{build_harness, click_menu_item, copy_synthetic_multi_diff, open_copied_map, settle_jobs};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use std::fs;

#[test]
fn f8_and_shift_f8_step_forward_and_back_through_two_problems() {
    let scratch = Scratch::new("kittest-f8-problems");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.set_output_problems_for_test(&[1000.0, 2000.0]);
    harness.run_steps(2);

    harness.key_press(egui::Key::F8);
    harness.run_steps(2);
    assert_eq!(position(&harness), 1000.0);
    harness.key_press(egui::Key::F8);
    harness.run_steps(2);
    assert_eq!(position(&harness), 2000.0);
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F8);
    harness.run_steps(2);
    assert_eq!(position(&harness), 1000.0);

    // The status bar's button runs the same command, so it continues from the same place.
    harness.get_by_label("Next problem").click();
    harness.run_steps(2);
    assert_eq!(position(&harness), 2000.0);
}

#[test]
fn timeline_arrows_and_f8_share_the_problem_on_screen() {
    let scratch = Scratch::new("kittest-timeline-and-f8");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    // The list can have two warnings at one time and an untimed warning.
    h.state_mut().app.set_output_problems_for_test(&[700., f64::NAN, 1900., 1900.]);
    h.run_steps(3);
    h.get_by_label("Next problem").click();
    h.run_steps(3);
    assert_eq!(position(&h), 700.);
    h.get_by_label("Previous issue").click();
    h.run_steps(3);
    assert_eq!(position(&h), 1900.);
    assert_eq!(h.state().app.shown_problem().unwrap().0, 3);
    assert!(h.query_by_label_contains("4 of 4").is_some());
    h.key_press(egui::Key::F8);
    h.run_steps(3);
    assert_eq!(position(&h), 700.);
    h.get_by_label("Next issue").click();
    h.run_steps(3);
    assert_eq!(h.state().app.shown_problem().unwrap().0, 2);
}

#[test]
fn timeline_explains_which_issues_are_from_save_without_hovering() {
    let scratch = Scratch::new("kittest-timeline-counts");
    let (_, source) = copy_synthetic_multi_diff(&scratch);
    let mut h = super::build_harness_with_size(&scratch, egui::vec2(1280.0, 720.0));
    open_copied_map(&mut h, source);
    assert!(h.query_by_label("No timeline issues").is_some());
    let lanes = h.state().scene.as_ref().unwrap().lanes.len();
    assert!((0..lanes).any(|row| h.state_mut().app.toggle_step_hit(row, 1250.)));
    h.run_steps(3);
    assert!(h.query_by_label("1 hit with no object").is_some());
    h.state_mut().app.set_output_problems_for_test(&[700., 1100., 1600., 1900.]);
    h.run_steps(3);
    let badge = h.get_by_label("5 issues").rect();
    let split = h.get_by_label("4 from Save · 1 hit with no object").rect();
    assert!(split.top() >= badge.bottom() && h.ctx.content_rect().contains_rect(split));
    assert!(h.query_by_label_contains("4 issues to review").is_some());
    // The bottom bar also includes the problem with no time in the song.
    h.state_mut().app.set_output_problems_for_test(&[700., f64::NAN]);
    h.run_steps(3);
    assert!(h.query_by_label("2 issues").is_some());
    assert!(h.query_by_label("1 from Save · 1 hit with no object").is_some());
    assert!(h.query_by_label_contains("2 issues to review").is_some());
}

#[test]
fn a_timeline_only_issue_clears_the_previous_save_explanation() {
    let scratch = Scratch::new("kittest-timeline-without-object");
    let (_, source) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    let lanes = h.state().scene.as_ref().unwrap().lanes.len();
    assert!((0..lanes).any(|row| h.state_mut().app.toggle_step_hit(row, 1250.)));
    h.state_mut().app.set_output_problems_for_test(&[700.]);
    h.run_steps(3);
    assert_eq!(h.state().scene.as_ref().unwrap().orphaned_hits, [1250.]);
    h.key_press(egui::Key::F8);
    h.run_steps(3);
    assert!(h.state().app.shown_problem().is_some());
    h.get_by_label("Next issue").click();
    h.run_steps(3);
    assert_eq!(position(&h), 1250.);
    assert!(h.state().app.shown_problem().is_none());
    h.get_by_label("Next issue").click();
    h.run_steps(3);
    assert_eq!(h.state().app.shown_problem().unwrap().2.time, 700.);
}

#[test]
fn f8_does_nothing_while_export_is_open() {
    let scratch = Scratch::new("kittest-f8-modal");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.set_output_problems_for_test(&[1000.0, 2000.0]);
    harness.run_steps(2);
    click_menu_item(&mut harness, "File", "Export…");
    harness.run_steps(2);
    assert!(harness.state().export.open);
    harness.state_mut().app.set_output_problems_for_test(&[1000.0, 2000.0]);
    harness.run_steps(2);
    assert_eq!(harness.state().app.output_problems().len(), 2, "the problems are still listed");
    let before = position(&harness);
    assert_ne!(before, 1000.0);

    harness.key_press(egui::Key::F8);
    harness.run_steps(2);
    assert_eq!(position(&harness), before, "F8 is ignored while a modal is open");

    // Once Export closes, F8 steps again.
    harness.state_mut().export.open = false;
    harness.run_steps(2);
    harness.key_press(egui::Key::F8);
    harness.run_steps(2);
    assert_eq!(position(&harness), 1000.0);
}

#[test]
fn design_c_narrow_footer_keeps_save_problems_reachable() {
    let scratch = Scratch::new("compact-issues");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = super::build_harness_with_size(&scratch, egui::vec2(617., 948.));
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.state_mut().app.set_output_problems_for_test(&[1000., 2000.]);
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::A);
    h.run_steps(8);
    let next = h.get_by_label("Next problem");
    super::assert_rect_in_viewport(next.rect(), h.ctx.content_rect(), "Next problem at 601");
    next.click();
    h.run_steps(3);
    assert_eq!(position(&h), 1000.);
}

#[test]
fn written_hit_with_late_finish_is_not_reported_as_unsavable() {
    let scratch = Scratch::new("save-finish-advisory");
    let (map, _) = copy_synthetic_multi_diff(&scratch);
    let source = fs::read_to_string(&map).unwrap();
    let (header, _) = source.split_once("[HitObjects]").unwrap();
    fs::write(&map, format!("{header}[HitObjects]\n256,192,2350,1,4,1:0:5:8:\n")).unwrap();
    fs::write(map.with_file_name("normal-hitnormal5.wav"), STANDARD_SILENT_WAV).unwrap();

    // A quiet lead-in above the silence threshold, then a strong attack at 10 ms.
    let mut wav = STANDARD_SILENT_WAV.to_vec();
    let frames = 4410_u32;
    wav[4..8].copy_from_slice(&(36 + frames * 2).to_le_bytes());
    wav[40..44].copy_from_slice(&(frames * 2).to_le_bytes());
    for i in 0..frames {
        let sample: i16 = if i < 441 { 400 } else { 16000 };
        wav.extend(sample.to_le_bytes());
    }
    fs::write(map.with_file_name("normal-hitfinish5.wav"), wav).unwrap();

    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, map.clone());
    let app = &mut h.state_mut().app;
    let normal = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(5) };
    app.command("selectAll");
    app.set_selection_volume_scope(dawsu_application::SelectionVolumeScope::SelectedLanes([normal].into())).unwrap();
    app.selection_volume(13, false);
    assert!(app.is_dirty());
    assert!(app.output_problems().is_empty());
    app.save();
    settle_jobs(&mut h, "save the layered circle");
    h.run_steps(2);

    let app = &h.state().app;
    assert_eq!(app.error(), None);
    assert!(!app.is_dirty());
    assert!(fs::read_to_string(map).unwrap().lines().any(|s| s.starts_with("256,192,2350,1,4,") && s.ends_with(":13:")));
    let issues = app.output_problems();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].time, 2350.0);
    assert!(issues[0].message.contains("hitfinish") && issues[0].message.contains("later than the 5 ms"), "{}", issues[0].message);
    assert!(h.query_by_label_contains("can't be saved").is_none(), "a late Finish was written successfully");
    h.get_by_label_contains("1 issue to review").hover();
    h.run_steps(40);
    assert!(h.query_by_label_contains("later than the 5 ms").is_some(), "the footer tooltip explains the warning");
    h.get_by_label("Next problem").click();
    h.run_steps(2);
    assert_eq!(position(&h), 2350.0);
}

fn is_enabled_button(h: &egui_kittest::Harness<'_, crate::Native>, label: &str) -> bool {
    let node = h.get_by_label(label);
    let node = node.accesskit_node();
    node.role() == egui::accesskit::Role::Button && !node.is_disabled()
}

#[test]
fn the_save_check_count_goes_to_the_next_problem() {
    const COUNT: &str = "⚠ Save check · 2 issues to review";
    let scratch = Scratch::new("kittest-count-next-problem");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.set_output_problems_for_test(&[1000.0, 2000.0]);
    h.run_steps(2);
    assert!(is_enabled_button(&h, COUNT));
    for expected in [1000.0, 2000.0, 1000.0] {
        h.get_by_label(COUNT).click();
        h.run_steps(2);
        assert_eq!(position(&h), expected);
    }
    // From the keyboard, too.
    h.get_by_label(COUNT).focus();
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(position(&h), 2000.0);

    h.state_mut().app.set_busy_for_test(true);
    h.run_steps(1);
    assert!(!is_enabled_button(&h, COUNT), "off with Next problem while a job runs");
    h.get_by_label(COUNT).click();
    h.run_steps(1);
    assert_eq!(position(&h), 2000.0);
    h.state_mut().app.set_busy_for_test(false);
}

#[test]
fn the_objects_overview_count_goes_to_the_next_issue() {
    let scratch = Scratch::new("kittest-badge-next-issue");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source);
    h.state_mut().app.set_output_problems_for_test(&[700.0]);
    h.run_steps(3);
    let app = &h.state().app;
    assert_eq!(app.output_problems().len(), 1);
    let badge = "1 issue";
    assert!(is_enabled_button(&h, badge));
    h.get_by_label("Next issue").click();
    h.run_steps(2);
    let next = position(&h);
    assert_eq!(next, 700.0);
    h.state_mut().app.seek(1500.0);
    h.run_steps(2);
    h.get_by_label(badge).click();
    h.run_steps(2);
    assert_eq!(position(&h), next, "the same step as Next issue, wrapping round");
}
