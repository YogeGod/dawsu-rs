//! P3-04 S5 on the Overview screen: the `S` buttons, the amber "Listening to" label and the song
//! sections lane on the ruler (click shows a section, double-click cycles it). Also the
//! `overview_never_edits` check for these controls (P3-02's test lives in `overview_screen.rs`).

use super::overview_screen::{click_at, four_diff_mapset, history_version, names_w, osu_bytes, row_rect, settle_overview};
use super::*;
use crate::overview_screen::{Screen, listen, ruler, screen, sections_ui};
use dawsu_application::mapset_overview::PlaybackTarget;
use dawsu_application::presentation::RulerGesture;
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
    step_until(harness, Duration::from_secs(60), |n| n.app.playback_target() == want);
    harness.run_steps(2);
    path
}

/// The sections lane at the ruler's bottom: its rect from the header column on, and the time
/// mapping (R-OVX-SHARED-RULER: the separate strip is gone).
fn strip(harness: &Harness<'_, Native>) -> (egui::Rect, crate::overview_screen::view::Mapping) {
    let rect = harness.get_by_label(ruler::LABEL).rect();
    assert!((rect.height() - crate::timeline::RULER_H - sections_ui::LANE_H).abs() < 0.5, "the ruler holds the sections lane: {rect:?}");
    let lane = egui::Rect::from_min_max(egui::pos2(rect.left() + names_w(harness), rect.bottom() - sections_ui::LANE_H), rect.max);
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

/// The section from 1000 to 3000 ms fills the rows, with a little of the song on both sides.
fn assert_shows_the_section(harness: &Harness<'_, Native>) {
    let (start, end) = (fraction_of(harness, 1000.0), fraction_of(harness, 3000.0));
    assert!((0.0..0.2).contains(&start) && (0.8..=1.0).contains(&end), "the section fills the view: {start} to {end}");
}

#[test]
fn section_click_zooms_to_it_and_keeps_the_playhead() {
    let scratch = Scratch::new("ovl-section-click");
    // A long song, so the section is a small part of it.
    let (mut harness, _) = open_with(&scratch, |t| format!("{}256,192,9000,1,0,0:0:0:0:\n", with_bookmarks(t)));
    assert_eq!(harness.state().app.overview_sections().len(), 3);
    harness.state_mut().app.seek(500.0);
    harness.run_steps(2);
    let before = (harness.state().app.position_ms(), cycle(&harness));
    let at = strip_at(&harness, 1100.0);
    click_at(&mut harness, at, 1);
    assert!(harness.state().overview.view.zoom > 1.0, "a click on a section zooms in");
    assert_shows_the_section(&harness);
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
fn double_click_shows_the_section_and_cycles_it() {
    let scratch = Scratch::new("ovl-section-both");
    let (mut harness, _) = open_with(&scratch, |t| format!("{}256,192,9000,1,0,0:0:0:0:\n", with_bookmarks(t)));
    // From the whole song: the first click zooms, the second still lands on the sections.
    let at = strip_at(&harness, 1100.0);
    click_at(&mut harness, at, 2);
    assert_shows_the_section(&harness);
    assert_eq!(cycle(&harness), (1000.0, 3000.0, true));
}

#[test]
fn song_row_without_markers_keeps_p3_02_click() {
    let scratch = Scratch::new("ovl-no-sections");
    let (mut harness, _) = open_with(&scratch, |t| t);
    assert!(harness.state().app.overview_sections().is_empty());
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    assert!((ruler_rect.height() - crate::timeline::RULER_H).abs() < 0.5, "no sections lane: the editor's ruler alone");
    let first = harness.query_all_by_label_contains("Overview: ").map(|n| n.rect().top()).fold(f32::INFINITY, f32::min);
    let song = harness.get_by_label(screen::SONG).rect();
    assert!((song.top() - ruler_rect.bottom()).abs() < 1.0 && (first - song.bottom()).abs() < 1.0, "the song under the ruler, the rows under the song");
    let before = (harness.state().overview.view, cycle(&harness));
    let lane_left = ruler_rect.left() + names_w(&harness);
    click_at(&mut harness, egui::pos2(lane_left + (ruler_rect.right() - lane_left) * 0.5, ruler_rect.center().y), 1);
    let d = harness.state().app.duration_ms();
    // The editor's ruler click: a seek snapped to the editor's grid.
    let snapped = harness.state().app.snap_playhead_ms(d * 0.5, false);
    assert!((harness.state().app.position_ms() - snapped).abs() < d * 0.01, "the ruler click seeks");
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
        // The editor's follow (R-OVX-SHARED-RULER): the Follow preference keeps it on.
        native.app.update_preferences(|p| p.follow = true);
        native.follow.mode = FollowMode::Active(FollowStyle::PageScroll);
    }
    harness.step();
    assert!(harness.state().app.is_playing());
    let at = strip_at(&harness, 1100.0);
    click_at(&mut harness, at, 1);
    assert_eq!(harness.state().follow.mode, FollowMode::Suspended, "the editor's follow is suspended");
    let scroll = harness.state().overview.view.scroll;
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
    click_at(&mut harness, at, 1);
    // A worker can invalidate the view between the two clicks without changing the sections.
    harness.state_mut().app.set_song_loading_for_test(true);
    click_at(&mut harness, at, 1);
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
    step_until(harness, Duration::from_secs(60), |n| n.app.playback_target() == want);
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

// R-OVX-SHARED-RULER: the Overview draws the editor's own grid lines, playhead and cycle band, the
// cycle is the editor's (one shared region), the sections sit on the ruler, and nothing on the
// ruler ever changes a file.

/// Every shape of the last frame, with nested lists flattened.
fn shapes(harness: &Harness<'_, Native>) -> Vec<egui::Shape> {
    fn flatten(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(list) => list.iter().for_each(|s| flatten(s, out)),
            other => out.push(other.clone()),
        }
    }
    let mut out = Vec::new();
    for clipped in &harness.output().shapes {
        flatten(&clipped.shape, &mut out);
    }
    out
}

/// Vertical line segments in `colour` and `width`: `(x, top, bottom)`.
fn vlines(harness: &Harness<'_, Native>, colour: egui::Color32, width: f32) -> Vec<(f32, f32, f32)> {
    shapes(harness)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::LineSegment { points, stroke }
                if stroke.color == colour && (stroke.width - width).abs() < 0.01 && (points[0].x - points[1].x).abs() < 0.01 =>
            {
                Some((points[0].x, points[0].y.min(points[1].y), points[0].y.max(points[1].y)))
            }
            _ => None,
        })
        .collect()
}

/// Presses at `from`, moves to `to` in four steps and releases.
fn drag_on(harness: &mut Harness<'_, Native>, from: egui::Pos2, to: egui::Pos2) {
    harness.input_mut().events.push(egui::Event::PointerMoved(from));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    for f in [0.25, 0.5, 0.75, 1.0] {
        harness.input_mut().events.push(egui::Event::PointerMoved(from + (to - from) * f));
        harness.step();
    }
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
}

/// The cycle strip's filled range (the editor's `paint_cycle_band` while cycle is on) inside `area`.
fn cycle_fills(harness: &Harness<'_, Native>, area: egui::Rect) -> Vec<egui::Rect> {
    let fill = crate::cycle_ruler::loop_ink(&theme::palette());
    shapes(harness)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) if r.fill == fill && area.contains(r.rect.center()) && (r.rect.height() - 6.0).abs() < 0.5 => Some(r.rect),
            _ => None,
        })
        .collect()
}

#[test]
fn grid_lines_run_through_every_row() {
    let _palette = palette_lock();
    let scratch = Scratch::new("ovr-grid");
    let (harness, _) = open_with(&scratch, |t| t);
    let p = theme::palette();
    let lines: Vec<_> = [p.grid_bar, p.grid_beat, p.grid_sub].into_iter().flat_map(|c| vlines(&harness, c, 1.0)).collect();
    for version in ["Hitsounds", "Hard", "Normal", "Easy"] {
        let row = row_rect(&harness, version);
        let lane = egui::Rect::from_min_max(egui::pos2(row.left() + names_w(&harness), row.top()), row.max);
        let through: Vec<_> = lines
            .iter()
            .filter(|(x, top, bottom)| lane.x_range().contains(*x) && (top - lane.top()).abs() < 0.5 && (bottom - lane.bottom()).abs() < 0.5)
            .collect();
        assert!(through.len() >= 2, "{version}: the editor's grid lines run down the row: {through:?}");
        // The editor's pixel rule: every line sits on a pixel centre.
        assert!(through.iter().all(|(x, _, _)| (x.fract() - 0.5).abs() < 1e-3 || (x.fract() + 0.5).abs() < 1e-3), "{version}: {through:?}");
    }
}

#[test]
fn playhead_is_the_editors_from_the_ruler_through_the_rows() {
    let _palette = palette_lock();
    let scratch = Scratch::new("ovr-playhead");
    let (mut harness, _) = open_with(&scratch, |t| t);
    harness.state_mut().app.seek(2000.0);
    harness.run_steps(2);
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let easy = row_rect(&harness, "Easy");
    let m =
        harness.state().overview.view.mapping(ruler_rect.left() + names_w(&harness), ruler_rect.width() - names_w(&harness), harness.state().app.duration_ms());
    let ink = crate::timeline_ux::playhead_ink(&theme::palette());
    let heads = vlines(&harness, ink, 1.5);
    assert_eq!(heads.len(), 1, "one editor playhead (1.5 px), no per-row 1 px lines: {heads:?}");
    let (x, top, bottom) = heads[0];
    assert!((x - m.x_of(2000.0)).abs() < 0.5, "at the playhead's time: {x}");
    assert!((top - ruler_rect.top() - 7.).abs() < 0.5 && bottom >= easy.bottom() - 0.5, "from the marker under the cycle band through the rows: {heads:?}");
    let rows = egui::Rect::from_min_max(egui::pos2(ruler_rect.left() + names_w(&harness), ruler_rect.bottom()), easy.max);
    assert!(vlines(&harness, ink, 1.0).iter().all(|(x, top, _)| !rows.contains(egui::pos2(*x, *top + 1.0))), "the old 1 px row playhead is gone");
}

#[test]
fn a_cycle_drawn_on_the_overview_shows_in_the_editor_and_the_reverse() {
    let _palette = palette_lock();
    let scratch = Scratch::new("ovr-cycle");
    let (mut harness, hard) = open_with(&scratch, |t| t);
    let bytes = osu_bytes(&hard);
    let version = history_version(&harness);
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    let lane_left = ruler_rect.left() + names_w(&harness);
    let lane_w = ruler_rect.width() - names_w(&harness);
    let strip_y = ruler_rect.top() + crate::cycle_ruler::CYCLE_BAND_H / 2.0;
    let at = |f: f32| egui::pos2(lane_left + lane_w * f, strip_y);
    let d = harness.state().app.duration_ms();
    // Drag on the editor's cycle strip: a loop range, snapped as in the editor.
    drag_on(&mut harness, at(0.25), at(0.5));
    let (left, right, on) = cycle(&harness);
    assert!(on && left < right, "a loop: {:?}", cycle(&harness));
    // Snapped to the editor's grid (500 ms beats here).
    assert!((left - d * 0.25).abs() <= 500.0 && (right - d * 0.5).abs() <= 500.0, "{left}..{right} of {d}");
    assert_eq!(cycle_fills(&harness, ruler_rect).len(), 1, "the Overview draws the editor's cycle band");
    // The editor shows the same cycle.
    harness.state_mut().overview.screen = Screen::Editor;
    harness.run_steps(3);
    assert_eq!(cycle(&harness), (left, right, true));
    assert!(!cycle_fills(&harness, harness.ctx.content_rect()).is_empty(), "the editor draws the cycle drawn on the Overview");
    // The reverse: a cycle set as the editor's ruler sets it shows on the Overview.
    RulerGesture::Draw.apply(&mut harness.state_mut().app, d * 0.1, d * 0.3, true);
    harness.state_mut().overview.screen = Screen::Overview;
    harness.run_steps(3);
    let fills = cycle_fills(&harness, ruler_rect);
    let m = harness.state().overview.view.mapping(lane_left, lane_w, d);
    assert_eq!(fills.len(), 1, "{fills:?}");
    assert!((fills[0].left() - m.x_of(d * 0.1)).abs() < 2.0 && (fills[0].right() - m.x_of(d * 0.3)).abs() < 2.0, "{:?} at the editor's cycle", fills[0]);
    // A click inside the range switches it off, as in the editor; again switches it on.
    let inside = egui::pos2(m.x_of(d * 0.2), strip_y);
    click_at(&mut harness, inside, 1);
    assert!(!cycle(&harness).2, "a click inside the range switches cycle off");
    click_at(&mut harness, inside, 1);
    assert!(cycle(&harness).2, "and on again");
    assert_eq!(history_version(&harness), version, "no edit");
    assert_eq!(osu_bytes(&hard), bytes, "no file changes");
}

#[test]
fn no_sections_strip_and_ruler_use_never_edits() {
    let scratch = Scratch::new("ovr-read-only");
    let (mut harness, hard) = open_with(&scratch, |t| t.replace("[Metadata]", "[Editor]\nBookmarks: 1000,3000\n\n[Metadata]"));
    assert!(harness.query_by_label("Overview sections").is_none(), "no separate sections strip");
    let bytes = osu_bytes(&hard);
    let version = history_version(&harness);
    let ruler_rect = harness.get_by_label(ruler::LABEL).rect();
    assert!((ruler_rect.height() - crate::timeline::RULER_H - sections_ui::LANE_H).abs() < 0.5, "the sections lane is part of the ruler");
    let first = harness.query_all_by_label_contains("Overview: ").map(|n| n.rect().top()).fold(f32::INFINITY, f32::min);
    let song = harness.get_by_label(screen::SONG).rect();
    assert!((song.top() - ruler_rect.bottom()).abs() < 1.0 && (first - song.bottom()).abs() < 1.0, "the song under the ruler, the rows under the song");
    let lane_left = ruler_rect.left() + names_w(&harness);
    let lane_w = ruler_rect.width() - names_w(&harness);
    let x = |f: f32| lane_left + lane_w * f;
    let (strip, band, sections) = (ruler_rect.top() + 6.0, ruler_rect.top() + 20.0, ruler_rect.bottom() - 8.0);
    // Cycle: draw, move a flag, toggle.
    drag_on(&mut harness, egui::pos2(x(0.2), strip), egui::pos2(x(0.6), strip));
    let m = harness.state().overview.view.mapping(lane_left, lane_w, harness.state().app.duration_ms());
    let flag = m.x_of(harness.state().app.locator_right());
    drag_on(&mut harness, egui::pos2(flag, strip), egui::pos2(x(0.8), strip));
    click_at(&mut harness, egui::pos2(x(0.4), strip), 1);
    // Seek, scrub and the zoom drag on the editor band.
    click_at(&mut harness, egui::pos2(x(0.3), band), 1);
    drag_on(&mut harness, egui::pos2(x(0.3), band), egui::pos2(x(0.7), band));
    drag_on(&mut harness, egui::pos2(x(0.5), band), egui::pos2(x(0.5), band + 60.0));
    assert!(harness.state().overview.view.zoom > 1.0, "a down drag on the ruler zooms in, as in the editor");
    // Sections: click and double-click.
    click_at(&mut harness, egui::pos2(x(0.5), sections), 1);
    click_at(&mut harness, egui::pos2(x(0.5), sections), 2);
    assert_eq!(history_version(&harness), version, "no edit");
    assert_eq!(osu_bytes(&hard), bytes, "no file changes");
    assert_eq!(harness.state().overview.screen, Screen::Overview);
}
