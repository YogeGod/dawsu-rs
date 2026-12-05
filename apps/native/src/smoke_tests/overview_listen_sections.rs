//! P3-04 S5 on the Overview screen: the `S` buttons, the amber "Listening to" label and the song
//! sections strip under the ruler (click shows a section, double-click cycles it). Also the
//! `overview_never_edits` check for these controls (P3-02's test lives in `overview_screen.rs`).

use super::overview_screen::{click_at, four_diff_mapset, history_version, osu_bytes, settle_overview};
use super::*;
use crate::overview_screen::{HEADER_W, Screen, listen, ruler, sections_ui};
use dawsu_application::mapset_overview::PlaybackTarget;
use dawsu_editor::{FollowMode, FollowStyle};

/// The 4-difficulty mapset with `edit` applied to `[Hard]`, opened on the Overview (Hard is open).
fn open_with(scratch: &Scratch, edit: impl FnOnce(String) -> String) -> (Harness<'static, Native>, PathBuf) {
    let (_, hard) = four_diff_mapset(scratch);
    let text = fs::read_to_string(&hard).unwrap();
    fs::write(&hard, edit(text)).unwrap();
    let mut harness = build_harness(scratch);
    open_copied_map_to_overview(&mut harness, hard.clone());
    settle_overview(&mut harness);
    assert_eq!(harness.state().overview.screen, Screen::Overview);
    (harness, hard)
}

/// Bookmarks at 1000 and 3000 ms cut the song into three sections.
fn with_bookmarks(text: String) -> String {
    text.replace("[Metadata]", "[Editor]\nBookmarks: 1000,3000\n\n[Metadata]")
}

fn row_path(harness: &Harness<'_, Native>, version: &str) -> PathBuf {
    harness.state().app.mapset_overview().rows.iter().find(|r| r.version == version).unwrap().path.clone()
}

fn click_label(harness: &mut Harness<'_, Native>, label: &str) {
    let at = harness.get_by_label(label).rect().center();
    click_at(harness, at, 1);
}

/// Clicks `S` on `version` and waits until its cues play.
fn solo(harness: &mut Harness<'_, Native>, version: &str) -> PathBuf {
    let path = row_path(harness, version);
    click_label(harness, &listen::s_label(version));
    let want = PlaybackTarget::Soloed(path.clone());
    step_until(harness, Duration::from_secs(10), |n| n.app.playback_target() == want);
    harness.run_steps(2);
    path
}

/// The sections strip's lane: its rect from the header column on, and the time mapping.
fn strip(harness: &Harness<'_, Native>) -> (egui::Rect, crate::overview_screen::view::Mapping) {
    let rect = harness.get_by_label(sections_ui::LABEL).rect();
    let lane = egui::Rect::from_min_max(egui::pos2(rect.left() + HEADER_W, rect.top()), rect.max);
    let m = harness.state().overview.view.mapping(lane.left(), lane.width(), harness.state().app.duration_ms());
    (lane, m)
}

/// Zooms in 4x from the song start, so the [1000, 3000] section starts inside the view.
fn zoom_in(harness: &mut Harness<'_, Native>) {
    let v = &mut harness.state_mut().overview.view;
    v.set_zoom(4.0);
    v.scroll = 0.0;
    harness.run_steps(2);
}

/// A point on the strip at `ms`.
fn strip_at(harness: &Harness<'_, Native>, ms: f64) -> egui::Pos2 {
    let (lane, m) = strip(harness);
    let x = m.x_of(ms);
    assert!(lane.left() < x && x < lane.right(), "{ms} ms is in view");
    egui::pos2(x, lane.center().y)
}

/// The x of `ms` as a fraction of the lane width.
fn fraction_of(harness: &Harness<'_, Native>, ms: f64) -> f32 {
    let (lane, m) = strip(harness);
    (m.x_of(ms) - lane.left()) / lane.width()
}

fn cycle(harness: &Harness<'_, Native>) -> (f64, f64, bool) {
    let app = &harness.state().app;
    (app.locator_left(), app.locator_right(), app.cycle_enabled())
}

#[test]
fn solo_button_marks_row_and_shows_listening_label() {
    let scratch = Scratch::new("ovl-solo");
    let (mut harness, _) = open_with(&scratch, |t| t);
    assert!(harness.query_by_label("Listening to: Easy").is_none());
    assert_eq!(harness.state().app.overview_solo(), None, "the open difficulty plays at first");
    let easy = solo(&mut harness, "Easy");
    assert_eq!(harness.state().app.overview_solo(), Some(easy.as_path()), "S marks the row as soloed");
    assert_eq!(harness.state().app.playback_target(), PlaybackTarget::Soloed(easy));
    assert!(harness.query_by_label("Listening to: Easy").is_some(), "the amber label names the heard difficulty");
    assert_eq!(harness.state().overview.screen, Screen::Overview);
    // A second click on the lit S goes back to the open difficulty.
    click_label(&mut harness, &listen::s_label("Easy"));
    assert_eq!(harness.state().app.overview_solo(), None);
    assert!(harness.query_by_label("Listening to: Easy").is_none());
}

#[test]
fn solo_button_disabled_on_unsupported_mode_row() {
    let scratch = Scratch::new("ovl-solo-mode");
    let (_, hard) = four_diff_mapset(&scratch);
    let easy = hard.with_file_name("dawsu! - Journey (Tests) [Easy].osu");
    let text = fs::read_to_string(&easy).unwrap().replace("Mode: 0", "Mode: 1");
    fs::write(&easy, text).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, hard);
    settle_overview(&mut harness);
    let label = listen::s_label("Easy");
    assert!(harness.get_by_label(&label).accesskit_node().is_disabled(), "S is off on a taiko row");
    assert!(!harness.get_by_label(&listen::s_label("Normal")).accesskit_node().is_disabled());
    click_label(&mut harness, &label);
    assert_eq!(harness.state().app.overview_solo(), None, "a click does nothing");
    assert_eq!(harness.state().app.playback_target(), PlaybackTarget::Open);
    let row = harness.state().app.mapset_overview().rows.iter().find(|r| r.version == "Easy").unwrap().clone();
    assert!(listen::unplayable(&row).contains("osu!taiko"), "the tooltip says why: {}", listen::unplayable(&row));
}

#[test]
fn clicking_listening_label_clears_solo() {
    let scratch = Scratch::new("ovl-label");
    let (mut harness, _) = open_with(&scratch, |t| t);
    solo(&mut harness, "Normal");
    click_label(&mut harness, "Listening to: Normal");
    assert_eq!(harness.state().app.overview_solo(), None);
    assert_eq!(harness.state().app.playback_target(), PlaybackTarget::Open, "the open difficulty plays again");
    assert!(harness.query_by_label("Listening to: Normal").is_none(), "the label goes away");
}

#[test]
fn song_row_section_click_aligns_editor_and_keeps_playhead() {
    let scratch = Scratch::new("ovl-section-click");
    let (mut harness, _) = open_with(&scratch, with_bookmarks);
    assert_eq!(harness.state().app.overview_sections().len(), 3);
    harness.state_mut().app.seek(500.0);
    zoom_in(&mut harness);
    let before = (harness.state().app.position_ms(), cycle(&harness));
    let at = strip_at(&harness, 1100.0);
    click_at(&mut harness, at, 1);
    assert!((fraction_of(&harness, 1000.0) - 0.1).abs() < 0.01, "the section start is 10 % in: {}", fraction_of(&harness, 1000.0));
    assert_eq!(harness.state().overview.view.zoom, 4.0, "the zoom stays");
    assert_eq!((harness.state().app.position_ms(), cycle(&harness)), before, "playhead and cycle stay");
}

#[test]
fn song_row_section_double_click_sets_cycle_to_section() {
    let scratch = Scratch::new("ovl-section-cycle");
    let (mut harness, _) = open_with(&scratch, with_bookmarks);
    let playhead = harness.state().app.position_ms();
    let at = strip_at(&harness, 2000.0);
    click_at(&mut harness, at, 2);
    assert_eq!(cycle(&harness), (1000.0, 3000.0, true), "the cycle is exactly the section");
    assert_eq!(harness.state().app.position_ms(), playhead);
}

#[test]
fn double_click_first_click_scroll_is_harmless() {
    let scratch = Scratch::new("ovl-section-both");
    let (mut harness, _) = open_with(&scratch, with_bookmarks);
    zoom_in(&mut harness);
    let at = strip_at(&harness, 1100.0);
    click_at(&mut harness, at, 2);
    assert!((fraction_of(&harness, 1000.0) - 0.1).abs() < 0.01, "the view shows the section: {}", fraction_of(&harness, 1000.0));
    assert_eq!(cycle(&harness), (1000.0, 3000.0, true));
}

#[test]
fn song_row_without_markers_keeps_p3_02_click() {
    let scratch = Scratch::new("ovl-no-sections");
    let (mut harness, _) = open_with(&scratch, |t| t);
    assert!(harness.state().app.overview_sections().is_empty());
    assert!(harness.query_by_label(sections_ui::LABEL).is_none(), "no sections strip");
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let first = harness.query_all_by_label_contains("Overview: ").map(|n| n.rect().top()).fold(f32::INFINITY, f32::min);
    assert!((first - ruler_rect.bottom()).abs() < 1.0, "the rows start under the ruler as before");
    let before = (harness.state().overview.view, cycle(&harness));
    let lane_left = ruler_rect.left() + HEADER_W;
    click_at(&mut harness, egui::pos2(lane_left + (ruler_rect.right() - lane_left) * 0.5, ruler_rect.center().y), 1);
    let d = harness.state().app.duration_ms();
    assert!((harness.state().app.position_ms() - d * 0.5).abs() < d * 0.01, "the ruler click seeks");
    assert_eq!((harness.state().overview.view, cycle(&harness)), before);
}

#[test]
fn section_click_during_playback_suspends_follow() {
    let scratch = Scratch::new("ovl-section-follow");
    let (mut harness, _) = open_with(&scratch, with_bookmarks);
    zoom_in(&mut harness);
    {
        let native = harness.state_mut();
        native.app.set_simulated_playing_for_tests(Some(true));
        native.follow.mode = FollowMode::Active(FollowStyle::PageScroll);
    }
    harness.step();
    assert!(harness.state().app.is_playing());
    let at = strip_at(&harness, 1100.0);
    click_at(&mut harness, at, 1);
    assert_eq!(harness.state().follow.mode, FollowMode::Suspended, "the editor's follow is suspended");
    let scroll = harness.state().overview.view.scroll;
    assert!(harness.state().overview.view.user_at.is_some(), "the Overview's follow waits too");
    // The playhead runs out of view; the Overview stays on the section.
    harness.state_mut().app.advance_simulated_playback_for_tests(3000.0);
    harness.run_steps(3);
    assert_eq!(harness.state().overview.view.scroll, scroll);
}

#[test]
fn double_click_cycles_the_section_first_clicked_even_when_the_scroll_moves_it() {
    let scratch = Scratch::new("ovl-section-narrow");
    // A short section [1000, 1300]: the first click's scroll moves it away from the pointer.
    let (mut harness, _) = open_with(&scratch, |t| t.replace("[Metadata]", "[Editor]\nBookmarks: 1000,1300\n\n[Metadata]"));
    zoom_in(&mut harness);
    let at = strip_at(&harness, 1100.0);
    click_at(&mut harness, at, 2);
    assert_eq!(cycle(&harness), (1000.0, 1300.0, true), "the cycle is the section under the first click");
}

#[test]
fn overview_never_edits_with_solo_label_and_sections() {
    let scratch = Scratch::new("ovl-never-edits");
    let (mut harness, hard) = open_with(&scratch, with_bookmarks);
    let before = osu_bytes(&hard);
    let version = history_version(&harness);
    solo(&mut harness, "Easy");
    click_label(&mut harness, "Listening to: Easy");
    solo(&mut harness, "Hitsounds");
    click_label(&mut harness, &listen::s_label("Hitsounds"));
    let at = strip_at(&harness, 2000.0);
    click_at(&mut harness, at, 1);
    click_at(&mut harness, at, 2);
    // The keys and the combo too.
    harness.state_mut().overview.selected = Some(row_path(&harness, "Normal"));
    press(&mut harness, listen::SOLO_KEY);
    wait_for_solo(&mut harness, "Normal");
    press(&mut harness, listen::ALL_KEY);
    harness.state_mut().app.seek(2000.0);
    press(&mut harness, sections_ui::CYCLE_KEY);
    pick(&mut harness, "All: Hard", "Easy");
    wait_for_solo(&mut harness, "Easy");
    pick(&mut harness, "Easy", "All: Hard");
    assert_eq!(harness.state().overview.screen, Screen::Overview);
    assert_eq!(osu_bytes(&hard), before, "no .osu file changed");
    assert_eq!(history_version(&harness), version, "the undo history is unchanged");
}

fn press(harness: &mut Harness<'_, Native>, key: egui::Key) {
    harness.key_press(key);
    harness.run_steps(2);
}

/// Waits until `version`'s cues play.
fn wait_for_solo(harness: &mut Harness<'_, Native>, version: &str) {
    let want = PlaybackTarget::Soloed(row_path(harness, version));
    step_until(harness, Duration::from_secs(10), |n| n.app.playback_target() == want);
    harness.run_steps(2);
}

/// Opens the "Listening to" combo that shows `current` and picks `item`.
fn pick(harness: &mut Harness<'_, Native>, current: &str, item: &str) {
    harness.get_by(|n| n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some(current)).click();
    harness.run_steps(2);
    harness.get_by_label(item).click();
    harness.run_steps(2);
}

#[test]
fn solo_button_is_off_on_the_open_row() {
    let scratch = Scratch::new("ovl-solo-open");
    let (mut harness, _) = open_with(&scratch, |t| t);
    let hard = listen::s_label("Hard");
    assert!(harness.get_by_label(&hard).accesskit_node().is_disabled(), "S is off on the open row");
    click_label(&mut harness, &hard);
    assert_eq!(harness.state().app.overview_solo(), None, "the open row is never soloed");
    assert_eq!(harness.state().app.playback_target(), PlaybackTarget::Open);
    solo(&mut harness, "Easy");
    assert!(harness.get_by_label(&hard).accesskit_node().is_disabled(), "still off while another row is soloed");
    click_label(&mut harness, &hard);
    assert_eq!(harness.state().app.overview_solo(), Some(row_path(&harness, "Easy").as_path()));
}

#[test]
fn keys_solo_the_selected_row_and_go_back() {
    let scratch = Scratch::new("ovl-keys-solo");
    let (mut harness, _) = open_with(&scratch, |t| t);
    // S with no row selected does nothing.
    press(&mut harness, listen::SOLO_KEY);
    assert_eq!(harness.state().app.overview_solo(), None);
    let easy = row_path(&harness, "Easy");
    harness.state_mut().overview.selected = Some(easy.clone());
    press(&mut harness, listen::SOLO_KEY);
    wait_for_solo(&mut harness, "Easy");
    assert!(harness.query_by_label("Listening to: Easy").is_some());
    // S again on the soloed row goes back.
    press(&mut harness, listen::SOLO_KEY);
    assert_eq!(harness.state().app.overview_solo(), None);
    press(&mut harness, listen::SOLO_KEY);
    wait_for_solo(&mut harness, "Easy");
    press(&mut harness, listen::ALL_KEY);
    assert_eq!(harness.state().app.overview_solo(), None, "A goes back to the open difficulty");
    assert_eq!(harness.state().app.playback_target(), PlaybackTarget::Open);
    // S on the open row never solos it.
    harness.state_mut().overview.selected = Some(row_path(&harness, "Hard"));
    press(&mut harness, listen::SOLO_KEY);
    assert_eq!(harness.state().app.overview_solo(), None);
    // A modified S is not the solo key.
    harness.state_mut().overview.selected = Some(easy);
    harness.key_press_modifiers(egui::Modifiers::CTRL, listen::SOLO_KEY);
    harness.run_steps(2);
    assert_eq!(harness.state().app.overview_solo(), None, "Ctrl+S does not solo");
}

#[test]
fn l_key_cycles_the_section_under_the_playhead() {
    let scratch = Scratch::new("ovl-keys-cycle");
    let (mut harness, _) = open_with(&scratch, with_bookmarks);
    harness.state_mut().app.seek(2000.0);
    harness.run_steps(2);
    let playhead = harness.state().app.position_ms();
    press(&mut harness, sections_ui::CYCLE_KEY);
    assert_eq!(cycle(&harness), (1000.0, 3000.0, true), "the cycle is the section under the playhead");
    assert_eq!(harness.state().app.position_ms(), playhead, "the playhead stays");
}

#[test]
fn l_key_without_sections_changes_nothing() {
    let scratch = Scratch::new("ovl-keys-cycle-none");
    let (mut harness, _) = open_with(&scratch, |t| t);
    let before = cycle(&harness);
    press(&mut harness, sections_ui::CYCLE_KEY);
    assert_eq!(cycle(&harness), before);
}

#[test]
fn listening_combo_picks_a_row_all_or_the_open_row() {
    let scratch = Scratch::new("ovl-combo");
    let (mut harness, _) = open_with(&scratch, |t| t);
    pick(&mut harness, "All: Hard", "Easy");
    wait_for_solo(&mut harness, "Easy");
    assert!(harness.query_by_label("Listening to: Easy").is_some(), "the amber label shows with the combo");
    // The combo keeps no focus: Up/Down still select rows.
    let selected = harness.state().overview.selected.clone();
    press(&mut harness, egui::Key::ArrowDown);
    assert_ne!(harness.state().overview.selected, selected, "Down still moves the selection");
    pick(&mut harness, "Easy", "All: Hard");
    assert_eq!(harness.state().app.overview_solo(), None, "All goes back to the open difficulty");
    pick(&mut harness, "All: Hard", "Normal");
    wait_for_solo(&mut harness, "Normal");
    pick(&mut harness, "Normal", "Hard");
    assert_eq!(harness.state().app.overview_solo(), None, "the open row goes back to the open difficulty");
    assert_eq!(harness.state().app.playback_target(), PlaybackTarget::Open);
    // The amber label still clears a solo.
    pick(&mut harness, "All: Hard", "Easy");
    wait_for_solo(&mut harness, "Easy");
    click_label(&mut harness, "Listening to: Easy");
    assert_eq!(harness.state().app.overview_solo(), None);
}
