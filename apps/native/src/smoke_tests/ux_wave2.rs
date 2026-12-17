//! Headless `egui_kittest` journeys for UX & User-Friendliness Wave 2:
//! - `Ctrl+G` jump to osu! timestamp (`01:23:456 (1,2) -`), select-all replacement, center pan, `Esc` cancel.
//! - `Ctrl+Shift+C` copy osu! timestamp in Editor and on Mapset Overview.
//! - `"What plays here"` Inspector summary card (single/multi selection, no duplicate Audition button).
//! - Difficulty tab `"Mute empty slider ends (N)"` (single Undo step, idempotent, disabled on `[Hitsounds]`).
//! - Export… affected-tail count + `"Divisors & min length…"` disclosure + projected Bancho `.osz` budget bar.
//! - Dirty `Export .osz…` prompt Bancho budget bar + clean 1-click `.osz` export reporting Bancho limit.

use super::{
    CTRL, Scratch, build_harness, click_menu_item, click_submenu_item, copy_fixture_map, copy_synthetic_multi_diff, open_copied_map,
    open_copied_map_to_overview, replace_focused_text, step_until,
};
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

fn write_slider_mapset(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let source_text = concat!(
        "osu file format v14\r\n",
        "[General]\r\nAudioFilename: audio.mp3\r\nMode: 0\r\n",
        "[Metadata]\r\nTitle: Wave2\r\nArtist: dawsu!\r\nCreator: Tests\r\nVersion: Source\r\n",
        "[Difficulty]\r\nSliderMultiplier: 1.4\r\nSliderTickRate: 1\r\n",
        "[TimingPoints]\r\n0,500,4,1,0,80,1,0\r\n",
        "[HitObjects]\r\n",
        "256,192,1000,1,0,0:0:0:0:\r\n",
        "256,192,2500,1,8,0:0:0:80:\r\n",
    );
    let target_text = concat!(
        "osu file format v14\r\n",
        "[General]\r\nAudioFilename: audio.mp3\r\nMode: 0\r\n",
        "[Metadata]\r\nTitle: Wave2\r\nArtist: dawsu!\r\nCreator: Tests\r\nVersion: Hard\r\n",
        "[Difficulty]\r\nSliderMultiplier: 1.4\r\nSliderTickRate: 1\r\n",
        "[TimingPoints]\r\n0,500,4,1,0,80,1,0\r\n",
        "[HitObjects]\r\n",
        // 1-beat unaccented slider (1000..1500): tail at 1500 MUST be mutable.
        "100,192,1000,2,0,L|240:192,1,140,0|0,0:0|0:0,0:0:0:0:\r\n",
        // 1-beat accented slider (2000..2500, clap on tail): MUST be preserved.
        "100,192,2000,2,0,L|240:192,1,140,0|8,0:0|0:0,0:0:0:0:\r\n",
        // 0.25-beat short slider (3000..3125): < 0.5 beats, MUST be preserved.
        "100,192,3000,2,0,L|135:192,1,35,0|0,0:0|0:0,0:0:0:0:\r\n",
    );
    let source = scratch.path("dawsu! - Wave2 (Tests) [Source].osu");
    let target = scratch.path("dawsu! - Wave2 (Tests) [Hard].osu");
    fs::write(&source, source_text.as_bytes()).unwrap();
    fs::write(&target, target_text.as_bytes()).unwrap();
    (source, target)
}

#[test]
fn ctrl_g_jumps_to_osu_timestamp_and_escape_cancels() {
    let scratch = Scratch::new("kittest-w2-ctrl-g");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);

    harness.state_mut().app.seek(0.0);
    harness.run_steps(2);
    assert!((harness.state().app.position_ms() - 0.0).abs() < 1.0);

    // Ctrl+G opens the jump-to-time field with focus.
    harness.key_press_modifiers(CTRL, egui::Key::G);
    harness.run_steps(3);
    assert!(harness.query_by_label("Jump to time").is_some(), "Ctrl+G must open the Jump to time text edit");

    // Typing an osu! modding timestamp immediately replaces text and Enter jumps & pans.
    replace_focused_text(&mut harness, "00:02:500 (1,2) -");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    assert!((harness.state().app.position_ms() - 2500.0).abs() < 1.0, "position was {}", harness.state().app.position_ms());
    assert!(harness.query_by_label("Jump to time").is_none(), "Enter must close the jump field");

    // Ctrl+G again, type another time, and press Escape -> playhead stays at 2500 ms.
    harness.key_press_modifiers(CTRL, egui::Key::G);
    harness.run_steps(3);
    assert!(harness.query_by_label("Jump to time").is_some());
    replace_focused_text(&mut harness, "00:01:000");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!((harness.state().app.position_ms() - 2500.0).abs() < 1.0, "Escape must not seek");
    assert!(harness.query_by_label("Jump to time").is_none());
}

#[test]
fn ctrl_shift_c_copies_osu_timestamp_in_editor_and_overview() {
    let scratch = Scratch::new("kittest-w2-ctrl-shift-c");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source.clone());
    harness.run_steps(2);

    // 1. Playhead timestamp when nothing is selected in Editor.
    harness.state_mut().app.seek(1500.0);
    harness.run_steps(2);
    harness.key_press_modifiers(CTRL.plus(egui::Modifiers::SHIFT), egui::Key::C);
    harness.run_steps(3);
    assert_eq!(harness.state().app.status(), "Copied 00:01:500 -");

    // 2. Selection timestamp when hits are selected in Editor.
    harness.state_mut().app.command("selectAll");
    harness.run_steps(2);
    harness.key_press_modifiers(CTRL.plus(egui::Modifiers::SHIFT), egui::Key::C);
    harness.run_steps(3);
    assert!(
        harness.state().app.status().starts_with("Copied ") && harness.state().app.status().contains('('),
        "selection copy should include combo numbers, got: {}",
        harness.state().app.status()
    );

    // 3. Works on Mapset Overview as well.
    let scratch_ov = Scratch::new("kittest-w2-ctrl-shift-c-ov");
    let (ov_source, _) = copy_synthetic_multi_diff(&scratch_ov);
    let mut ov_harness = build_harness(&scratch_ov);
    open_copied_map_to_overview(&mut ov_harness, ov_source);
    step_until(&mut ov_harness, Duration::from_secs(10), |n| !n.app.mapset_overview_in_flight());
    ov_harness.state_mut().app.seek(2000.0);
    ov_harness.run_steps(2);
    ov_harness.key_press_modifiers(CTRL.plus(egui::Modifiers::SHIFT), egui::Key::C);
    ov_harness.run_steps(3);
    assert_eq!(ov_harness.state().app.status(), "Copied 00:02:000 -");
}

#[test]
fn what_plays_here_card_renders_resolved_samples_without_duplicate_audition() {
    let scratch = Scratch::new("kittest-w2-what-plays");
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Playback (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    harness.state_mut().app.update_preferences(|p| p.show_inspector = true);
    harness.state_mut().app.command("selectAll");
    harness.run_steps(4);

    let summary = harness
        .state()
        .scene
        .as_ref()
        .and_then(|s| s.selection.as_ref())
        .and_then(|sel| sel.playback_summary.as_ref())
        .expect("selection must populate playback_summary")
        .clone();
    assert!(!summary.sounds.is_empty(), "selected moment must have resolved sounds");
    let first_line = crate::inspector_playback_summary::format_sound_line(&summary.sounds[0]);
    assert!(harness.query_by_label_contains("What plays here").is_some(), "What plays here card must render when hits are selected");
    assert!(harness.query_by_label(first_line.as_str()).is_some(), "What plays here card must render exact resolved line: {first_line}");
    let audition_count = harness.query_all_by_label("Audition").count();
    assert!(audition_count <= 1, "must not duplicate the Audition button (found {audition_count})");
}

#[test]
fn difficulty_tab_mute_empty_slider_ends_is_single_undo_idempotent_and_disabled_on_hs_mode() {
    let scratch = Scratch::new("kittest-w2-diff-mute");
    let (_, hard) = write_slider_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hard);
    harness.state_mut().app.update_preferences(|p| {
        p.show_browser = true;
        p.right_zone_tab = "difficulty".into();
    });
    // Wait for async live ranking checks above the button so layout does not shift mid-click.
    step_until(&mut harness, Duration::from_secs(10), |n| n.inspector.checks.live_rc_report().is_some() && !n.inspector.checks.checking());
    harness.run_steps(2);

    // Playable difficulty starts with 1 mutable unaccented slider tail.
    let btn = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Mute empty slider ends (1)");
    assert!(!btn.accesskit_node().is_disabled(), "Mute button must be enabled when count > 0");
    btn.click();
    harness.run_steps(3);

    assert!(harness.state().app.status().contains("Muted 1 empty slider end"), "status was: {}", harness.state().app.status());
    let after = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Mute empty slider ends (0)");
    assert!(after.accesskit_node().is_disabled(), "Mute button must disable at (0) for idempotency");

    // Single Ctrl+Z restores count to (1) and re-enables the button.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(3);
    let restored = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Mute empty slider ends (1)");
    assert!(!restored.accesskit_node().is_disabled(), "Undo must restore candidate count and re-enable button");

    // On a [Hitsounds] difficulty, the button is disabled with count (0).
    harness.state_mut().app.set_hs_mode(true);
    harness.run_steps(3);
    let hs_btn = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Mute empty slider ends (0)");
    assert!(hs_btn.accesskit_node().is_disabled(), "Mute button must be disabled on [Hitsounds] difficulties");
}

#[test]
fn export_window_shows_affected_tails_disclosure_and_bancho_budget_bar() {
    let scratch = Scratch::new("kittest-w2-export-ui");
    let (source, _) = write_slider_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);

    click_menu_item(&mut harness, "File", "Export…");
    step_until(&mut harness, Duration::from_secs(10), |n| n.app.export_status().preview.is_some());
    // Wait for background MapsetBytesProbe to deliver initial bytes.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        harness.step();
        if harness.query_by_label_contains("Bancho safe").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }

    assert!(harness.query_by_label("Affects 1 unaccented tail").is_some(), "Export options card must show live affected unaccented slider-tail count");
    assert!(harness.query_by_label_contains("Projected .osz (est. uncompressed):").is_some(), "Export review pane must show projected Bancho budget bar");
    assert!(harness.query_by_label("Bancho safe").is_some(), "small test mapset must classify as Bancho safe");

    // Toggling Mute empty slider ends shows the compact disclosure instead of inline clutter.
    assert!(harness.query_by_label("Divisors & min length…").is_none());
    harness.get_by_label(crate::hs_labels::EXPORT_MUTE_UNMATCHED).click();
    harness.run_steps(3);
    let disclosure = harness.get_by_label("Divisors & min length…");
    assert!(harness.query_by_label("Min length").is_none(), "fine-grained options should start collapsed");
    disclosure.click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Min length").is_some(), "clicking disclosure must reveal Min length control");
}

#[test]
fn export_osz_shows_bancho_budget_when_dirty_and_limit_in_clean_status() {
    let scratch = Scratch::new("kittest-w2-export-osz-budget");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let out_dir = scratch.path("out");
    fs::create_dir_all(&out_dir).expect("create output dir");
    let target = out_dir.join("budget.osz");

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(2);

    // Dirty the map and open Export .osz… -> dialog displays Bancho budget bar.
    let lane_count = harness.state().scene.as_ref().expect("scene").lanes.len();
    assert!((0..lane_count).any(|row| harness.state_mut().app.toggle_step_hit(row, 1000.0)));
    harness.run_steps(2);
    click_submenu_item(&mut harness, "File", "Export more", "Export .osz…");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        harness.step();
        if harness.query_by_label("Bancho safe").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(harness.query_by_label_contains("Mapset size (est. uncompressed):").is_some());
    assert!(harness.query_by_label("Bancho safe").is_some());
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel").click();
    harness.run_steps(2);

    // Undo back to clean -> 1-click export stays instant and reports Bancho limit in status.
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert!(!harness.state().app.is_dirty());
    crate::prompts::EXPORT_OSZ_PICK_FOR_TEST.with(|slot| *slot.borrow_mut() = Some(target.clone()));
    click_submenu_item(&mut harness, "File", "Export more", "Export .osz…");
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && target.is_file());
    assert!(!harness.state().export_osz.open, "clean export stays 1-click");
    assert!(
        harness.state().app.status().starts_with("Exported budget.osz (") && harness.state().app.status().contains("Bancho limit"),
        "clean export status should report Bancho limit, got: {}",
        harness.state().app.status()
    );
}

#[test]
fn ctrl_g_selects_all_for_immediate_paste_and_pans_overview_without_leaking_to_editor() {
    let scratch = Scratch::new("kittest-w2-ctrl-g-select-all-and-ov");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);

    // 1. Ctrl+G opens jump field with all text selected so raw Event::Paste replaces immediately (no Ctrl+A/Backspace).
    harness.state_mut().app.seek(0.0);
    harness.run_steps(2);
    harness.key_press_modifiers(CTRL, egui::Key::G);
    harness.run_steps(2);
    assert!(harness.query_by_label("Jump to time").is_some());
    harness.input_mut().events.push(egui::Event::Paste("00:02:500 (1,2) -".into()));
    harness.step();
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    assert!(
        (harness.state().app.position_ms() - 2500.0).abs() < 1.0,
        "immediate paste after Ctrl+G must replace prefilled text and seek to 2500 ms, got {}",
        harness.state().app.position_ms()
    );

    // 2. Select hits in Editor, switch to Overview, seek, and verify Ctrl+Shift+C uses Overview playhead (not stale Editor selection).
    harness.state_mut().app.command("selectAll");
    harness.run_steps(2);
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Overview;
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.mapset_overview_in_flight());
    harness.state_mut().overview.view.set_zoom(4.0);
    harness.state_mut().overview.view.scroll = 0.0;
    harness.run_steps(2);

    // Ctrl+G on zoomed Overview jumps & pans Overview AND consumes `jumped_ms`.
    harness.key_press_modifiers(CTRL, egui::Key::G);
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::Text("00:03:000".into()));
    harness.step();
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    assert!((harness.state().app.position_ms() - 3000.0).abs() < 1.0);
    assert!(
        harness.state().overview.view.scroll > 0.0,
        "Ctrl+G on zoomed Overview must pan viewport toward jumped time, scroll={}",
        harness.state().overview.view.scroll
    );

    // Ctrl+Shift+C on Overview copies the current playhead (`00:03:000 -`), never the hidden Editor selection.
    harness.key_press_modifiers(CTRL.plus(egui::Modifiers::SHIFT), egui::Key::C);
    harness.run_steps(3);
    assert_eq!(harness.state().app.status(), "Copied 00:03:000 -");

    // Seek to 1000 ms on Overview, then switch back to Editor: stale Overview jump (3000 ms) must NOT yank Editor back!
    harness.state_mut().app.seek(1000.0);
    harness.state_mut().overview.screen = crate::overview_screen::Screen::Editor;
    harness.run_steps(3);
    assert!(
        (harness.state().app.position_ms() - 1000.0).abs() < 1.0,
        "stale Overview Ctrl+G jump must not leak into Editor, got {}",
        harness.state().app.position_ms()
    );

    // Ctrl+Shift+C in Keysounds mode also copies the current playhead (not the hidden Editor selection).
    harness.state_mut().open_keysounds_mode();
    harness.state_mut().app.seek(1750.0);
    harness.run_steps(3);
    harness.key_press_modifiers(CTRL.plus(egui::Modifiers::SHIFT), egui::Key::C);
    harness.run_steps(3);
    assert_eq!(harness.state().app.status(), "Copied 00:01:750 -");
}
