use super::*;

/// Tauri's shared-base test cases.
#[test]
fn the_shared_base_words_read_as_tauri_s() {
    assert_eq!((DEFAULT_LENIENCY_MS, MAX_LENIENCY_MS), (5.0, 50.0));
    for (input, want) in [("5", 5.0), ("12", 12.0), ("-4", 0.0), ("120", 50.0), ("abc", 5.0), ("", 5.0), ("8", 8.0)] {
        assert_eq!(clamp_leniency(input), want, "{input}");
    }
    assert_eq!(status_line(&SharedBaseStatus::default()), "No Shared Base captured for this mapset yet.");
    let status = |source: &str, count| SharedBaseStatus {
        has_base: true,
        source_difficulty: Some(source.into()),
        base_moment_count: count,
        ..SharedBaseStatus::default()
    };
    assert_eq!(status_line(&status("Insane", 42)), "Base from Insane · 42 moments");
    assert_eq!(status_line(&status("Hard", 1)), "Base from Hard · 1 moment");
    assert_eq!(apply_summary(12, 2, 3), "Applied to 12 moments · 2 overrides kept · 3 unmatched. Press Ctrl+Z to undo in one step.");
    assert_eq!(apply_summary(1, 0, 0), "Applied to 1 moment. Press Ctrl+Z to undo in one step.");
    assert_eq!(apply_all_summary(3, 40, 1, 1), "Updated 3 diffs (40 moments) · 1 override kept · 1 diff skipped with issues.");
    assert_eq!(unique_lane_names(["a", "b", "a", "", "c"].map(String::from)), vec!["a", "b", "c"]);
}

/// R-UX-SHAREDBASE-SETS M2: Apply to all names the leniency it uses and says this difficulty changes too.
#[test]
fn apply_to_all_says_the_typed_leniency_and_that_this_difficulty_changes() {
    let (_, body, _) = ask_text(Ask::ApplyAll, &SharedBaseStatus::default(), 2, 12.0);
    assert_eq!(
        body,
        "Applies the Shared Base to this difficulty (Ctrl+Z undoes that) and writes it into 2 other difficulty files on disk, matching hits within 12 ms. Ctrl+Z does not undo the files on disk. dawsu! keeps backups: File › Revert mapset to original…"
    );
    assert!(
        ask_text(Ask::ApplyAll, &SharedBaseStatus::default(), 1, clamp_leniency("120"))
            .1
            .contains("1 other difficulty file on disk, matching hits within 50 ms")
    );
}

/// R-UX-SHAREDBASE-SETS L6: Match hits within says when it does not use what was typed.
#[test]
fn match_within_says_when_it_uses_another_value() {
    assert_eq!(leniency_note("5"), None);
    assert_eq!(leniency_note(" 0 "), None);
    assert_eq!(leniency_note("50"), None);
    assert_eq!(leniency_note("120").as_deref(), Some("Using 50 ms (0 to 50 ms)"));
    assert_eq!(leniency_note("-4").as_deref(), Some("Using 0 ms (0 to 50 ms)"));
    assert_eq!(leniency_note("abc").as_deref(), Some("Not a number: using 5 ms"));
    assert_eq!(leniency_note("").as_deref(), Some("Not a number: using 5 ms"));
}

/// R-UX-SHAREDBASE-SETS L6: a time that is not a number and an empty With say what to fix
/// instead of saving 0 ms or doing nothing.
#[test]
fn the_rule_form_says_what_to_fix() {
    let form = |op: usize| SharedBase { rule_op: op, rule_lane: "soft-hitclap".into(), rule_volume: "80".into(), ..SharedBase::default() };
    let mut add = form(2);
    add.rule_time = "1:20".into();
    assert_eq!(add.rule().unwrap_err(), "Type the time in ms, such as 1500.");
    add.rule_time = "1500".into();
    assert_eq!(add.rule().unwrap(), BaseRule::AddHit { lane: "soft-hitclap".into(), time_ms: 1500, volume: 80 });
    add.rule_volume = "loud".into();
    assert_eq!(add.rule().unwrap_err(), "Type a volume from 5 to 100.");
    let mut replace = form(1);
    assert_eq!(replace.rule().unwrap_err(), "Choose the lane to replace it with.");
    replace.rule_to = "soft-hitwhistle".into();
    replace.rule_range = true;
    replace.rule_start = "1000".into();
    assert_eq!(replace.rule().unwrap_err(), "Type the end time in ms, such as 1500.");
    replace.rule_end = "2000".into();
    assert!(matches!(replace.rule().unwrap(), BaseRule::ReplaceLane { range: Some(TimeRangeMs { start_ms: 1000, end_ms: 2000 }), .. }));
    let mut remove = form(3);
    remove.rule_range = true;
    remove.rule_time = "400".into();
    assert_eq!(remove.rule().unwrap(), BaseRule::RemoveHit { lane: "soft-hitclap".into(), time_ms: 400 }, "a hidden range is not read");
    let mut slider = SharedBase { rule_op: 4, rule_time: "1200".into(), rule_sample_set: "soft".into(), rule_whistle: true, ..SharedBase::default() };
    assert_eq!(slider.rule().unwrap(), BaseRule::SliderBody { slider_time_ms: 1200, sample_set: "soft".into(), whistle: true });
    slider.rule_time = "bad".into();
    assert_eq!(slider.rule().unwrap_err(), "Type the slider time in ms, such as 1500.");
}

#[test]
fn kittest_slider_body_rule_form_adds_and_displays_rule_even_with_empty_lane() {
    use crate::smoke_tests::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
    use egui_kittest::kittest::Queryable;
    let scratch = dawsu_test_support::Scratch::new("kittest-shared-base-slider-rule");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1600.0, 620.0));
    open_copied_map(&mut harness, source);
    harness.state_mut().shared_base.show_window();
    harness.run_steps(3);
    harness.query_all_by_label("Rules").last().unwrap().click();
    harness.run_steps(2);
    {
        let sb = &mut harness.state_mut().shared_base;
        sb.rule_op = 4;
        sb.rule_lane.clear();
        sb.rule_time = "1000".into();
        sb.rule_sample_set = "drum".into();
        sb.rule_whistle = true;
    }
    harness.run_steps(2);
    assert!(harness.query_by_label("Sample set").is_some());
    assert!(harness.query_by_label("Whistle").is_some());
    harness.query_all_by_label("Add rule").last().unwrap().click();
    harness.run_steps(3);
    let rules = harness.state().app.shared_base_rules(None);
    assert_eq!(rules, vec![BaseRule::SliderBody { slider_time_ms: 1000, sample_set: "drum".into(), whistle: true }]);
    assert!(harness.query_by_label("Slider body at 1000 ms: drum + whistle").is_some());
}

/// R-UX-SHAREDBASE-SETS L6 and L7 in the window: an empty With says so, and in a short window
/// the question at the bottom of the body scrolls into view instead of hiding under the footer.
#[test]
fn kittest_the_window_shows_rule_errors_and_keeps_the_question_in_view() {
    use crate::smoke_tests::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
    use egui_kittest::kittest::Queryable;
    let scratch = dawsu_test_support::Scratch::new("kittest-shared-base-feedback");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1600.0, 440.0));
    open_copied_map(&mut harness, source);
    harness.state_mut().shared_base.show_window();
    harness.run_steps(3);
    let click = |harness: &mut egui_kittest::Harness<'_, crate::Native>, label: &str| {
        harness.query_all_by_label(label).last().unwrap_or_else(|| panic!("missing {label:?}")).click();
        harness.run_steps(3);
    };
    click(&mut harness, "Capture this difficulty as the Base");
    click(&mut harness, "Apply to all difficulties");
    let confirm = harness.query_by_label("Apply to all").expect("the confirm button").rect();
    let footer = harness.query_all_by_label("Close").last().expect("the footer").rect();
    assert!(confirm.bottom() <= footer.top(), "the confirm button {confirm:?} is scrolled into view above the footer {footer:?}");
    click(&mut harness, "Cancel");

    click(&mut harness, "Rules");
    {
        let sb = &mut harness.state_mut().shared_base;
        sb.rule_op = 1;
        sb.rule_lane = "soft-hitclap".into();
    }
    harness.run_steps(2);
    click(&mut harness, "Add rule");
    assert!(harness.query_by_label("Choose the lane to replace it with.").is_some(), "an empty With says what to fix");
}

#[test]
fn kittest_closing_modal_mid_apply_all_still_finalizes_and_fires_toast() {
    use crate::smoke_tests::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map, step_until};
    use egui_kittest::kittest::Queryable;
    use std::time::Duration;
    let scratch = dawsu_test_support::Scratch::new("kittest-shared-base-close-mid-apply");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let target_before = std::fs::read(&target).unwrap();
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1600.0, 620.0));
    open_copied_map(&mut harness, source);
    harness.state_mut().shared_base.show_window();
    harness.run_steps(3);
    harness.query_all_by_label("Capture this difficulty as the Base").last().unwrap().click();
    harness.run_steps(2);
    harness.query_all_by_label("Apply to all difficulties").last().unwrap().click();
    harness.run_steps(3);
    harness.query_all_by_label("Apply to all").last().unwrap().click();
    harness.run_steps(1);
    assert!(harness.state().app.is_shared_base_applying_all(), "Apply to all click must start the background worker before modal closes");
    // Close the modal immediately before the next frame polls, so fast CPUs cannot consume
    // the apply-all result inside the open modal before the closed-modal toast fallback runs.
    harness.state_mut().shared_base.open = false;
    harness.state_mut().app.set_shared_base_modal_open(false);
    assert!(!harness.state().shared_base.modal());
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy());
    harness.run_steps(2);
    assert_ne!(std::fs::read(&target).unwrap(), target_before);
    assert!(harness.query_by_label("Shared Base").is_some(), "toast fallback must appear when modal closed mid-apply");
}

/// Build 3 finding 86 (T10): the difficulty tab and this window give one matched count for one
/// map and one leniency. A changed field moves the tab with no scene change, and the tab goes
/// back to the default leniency when the window closes.
#[test]
fn kittest_the_tab_and_the_window_count_the_same_matches() {
    use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map, step_until};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use std::time::Duration;
    let scratch = dawsu_test_support::Scratch::new("kittest-shared-base-matched-agree");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    // Hard's first object sits 3 ms after the Base moment: matched at 5 ms, not at 1 ms.
    let moved = std::fs::read_to_string(&target).unwrap().replace("128,192,1000,", "128,192,1003,");
    std::fs::write(&target, moved).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    // Both workers can change the view token after the map opens, even on an idle frame.
    step_until(&mut harness, Duration::from_secs(30), |n| !n.app.is_song_loading() && n.app.has_original_snapshot());
    harness.state_mut().app.shared_base_capture_current().expect("capture the Base");
    harness.state_mut().app.shared_base_set_enabled(true).expect("use the Base");
    harness.state_mut().shared_base.show_window();
    let hard = |n: &crate::Native| -> (Option<usize>, Option<usize>) {
        let window = n.shared_base.cached_projections.iter().find(|t| t.version == "Hard" && !t.loading).map(|t| t.matched);
        let tab = n.strip_matched.iter().find(|(p, _)| crate::strip::label(p) == "Hard").map(|(_, &c)| c);
        (window, tab)
    };
    let settle = |harness: &mut Harness<'static, crate::Native>| {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while std::time::Instant::now() < deadline
            && (harness.state().app.is_shared_base_scanning() || hard(harness.state()).0.is_none() || hard(harness.state()).1.is_none())
        {
            harness.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        harness.run_steps(3);
        let n = harness.state();
        let window_tabs: Vec<_> = n.shared_base.cached_projections.iter().map(|t| (t.version.clone(), t.matched, t.loading)).collect();
        assert!(hard(n).0.is_some() && hard(n).1.is_some(), "window {window_tabs:?}, tabs {:?}, enabled {}", n.strip_matched, n.app.shared_base_enabled());
    };
    settle(&mut harness);
    assert_eq!(hard(harness.state()), (Some(4), Some(4)), "window and tab agree at the default 5 ms");

    // Only the field changes: the tab follows in the same frame, before any scan of the new leniency.
    // An idle frame with the window open does not rescan the folder (no view change each frame).
    let token = harness.state().app.view_state_token();
    harness.step();
    assert_eq!(harness.state().app.view_state_token(), token, "an idle frame changes nothing");
    harness.state_mut().shared_base.leniency = "1".into();
    harness.step();
    assert_eq!(harness.state().app.view_state_token(), token, "the scene did not change");
    assert_eq!(harness.state().strip_leniency, 1.0, "the tabs count at the window's leniency");
    assert_eq!(hard(harness.state()).1, Some(3), "the Hard tab follows the window's leniency");
    settle(&mut harness);
    let (window, tab) = hard(harness.state());
    assert_eq!(window, Some(3), "the window counts Hard's matches at 1 ms");
    assert_eq!(tab, window, "the Hard tab and the Shared Base window give the same matched count");

    // Closed, the tabs count at the default again (the field resets on the next open).
    // The title bar and the footer both have a Close button; both run the window's close path.
    harness.query_all_by_role_and_label(egui::accesskit::Role::Button, "Close").last().expect("the footer's Close button").click();
    harness.run_steps(3);
    assert!(!harness.state().shared_base.open, "the window's Close button closed it");
    assert_eq!(hard(harness.state()).1, Some(4), "the tabs go back to 5 ms when the window closes");
}
