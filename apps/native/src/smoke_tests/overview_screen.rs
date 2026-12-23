//! P3-02b SCR-1a: the Overview screen (entry, exit, open sequencing, input isolation).
//! Also the P3-02 S2 rows (moved from `smoke_tests/mapset_overview.rs`, P3-02b SCR-1a2): one
//! row per difficulty (the Song row went in R-OVX-REGIONS), live lane marks, star order.

use super::*;
use crate::overview_screen::Screen;
use dawsu_application::mapset_overview::integrity::RowIntegrity;
use std::collections::HashMap;

fn screen(harness: &Harness<'_, Native>) -> Screen {
    harness.state().overview.screen
}

/// The 4-difficulty mapset opened as a user would: it lands on the Overview.
fn open_overview(scratch: &Scratch) -> (Harness<'static, Native>, PathBuf) {
    let (_, hard) = four_diff_mapset(scratch);
    let mut harness = build_harness(scratch);
    open_copied_map_to_overview(&mut harness, hard.clone());
    settle_overview(&mut harness);
    (harness, canonical(&hard))
}

/// The path as the open document holds it (canonical, with the `\\?\` prefix on Windows).
fn canonical(path: &std::path::Path) -> PathBuf {
    fs::canonicalize(path).expect("canonical path")
}

fn diff_path(hard: &std::path::Path, version: &str) -> PathBuf {
    canonical(&hard.with_file_name(format!("dawsu! - Journey (Tests) [{version}].osu")))
}

/// Every `.osu` file in the mapset folder with its bytes.
pub(super) fn osu_bytes(hard: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files: Vec<_> = fs::read_dir(hard.parent().unwrap())
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "osu"))
        .map(|p| (p.clone(), fs::read(&p).unwrap()))
        .collect();
    files.sort();
    files
}

pub(super) fn history_version(harness: &Harness<'_, Native>) -> u64 {
    harness.state().app.document().unwrap().composer.history.version()
}

/// The space `egui_kittest` leaves on each side of the window, which the app itself does not have.
pub(super) const HARNESS_MARGIN: f32 = 8.0;

/// The width of the names column beside the lanes.
pub(super) fn names_w(harness: &Harness<'_, Native>) -> f32 {
    crate::map_scene::layout::names_width(harness.ctx.content_rect().width() - 2.0 * HARNESS_MARGIN)
}

pub(super) fn row_rect(harness: &Harness<'_, Native>, version: &str) -> egui::Rect {
    harness.get_by_label(&format!("Overview: {version}")).rect()
}

pub(super) fn click_at(harness: &mut Harness<'_, Native>, pos: egui::Pos2, clicks: usize) {
    harness.input_mut().events.push(egui::Event::PointerMoved(pos));
    harness.step();
    for _ in 0..clicks {
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.step();
    }
    harness.run_steps(2);
}

/// A point in a row's lane at `fraction` of the song.
fn lane_point(harness: &Harness<'_, Native>, version: &str, fraction: f32) -> egui::Pos2 {
    let rect = row_rect(harness, version);
    let left = rect.left() + names_w(harness);
    egui::pos2(left + (rect.right() - left) * fraction, rect.center().y)
}

fn wait_open(harness: &mut Harness<'_, Native>, path: &std::path::Path) {
    step_until(harness, Duration::from_secs(10), |n| n.app.document().is_some_and(|d| d.path == path) && !n.app.is_busy());
    harness.run_steps(3);
}

/// Adds one hit so the anchor is dirty (or has history).
fn add_hit(harness: &mut Harness<'_, Native>) {
    let lanes = harness.state().scene.as_ref().unwrap().lanes.len();
    assert!((0..lanes).any(|row| harness.state_mut().app.toggle_step_hit(row, 1000.0)));
    harness.run_steps(2);
}

#[test]
fn opening_a_mapset_shows_the_overview_screen() {
    let scratch = Scratch::new("ovs-open");
    let (harness, _) = open_overview(&scratch);
    assert_eq!(screen(&harness), Screen::Overview);
    for label in ["Overview: Hitsounds", "Overview: Hard", "Overview: Normal", "Overview: Easy"] {
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
    assert!(harness.state().view.header_rects.is_empty(), "the editor's lanes are not drawn");
}

#[test]
fn reopening_same_mapset_from_start_shows_overview() {
    let scratch = Scratch::new("ovs-reopen-start");
    let (_, hard) = four_diff_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hard.clone());
    assert_eq!(screen(&harness), Screen::Editor);
    harness.state_mut().start.home = true;
    harness.run_steps(2);
    // The Start screen opens the same difficulty again.
    harness.state_mut().app.request_open(hard.clone());
    harness.step();
    harness.state_mut().start.home = false;
    let generation = harness.state().app.document_generation();
    step_until(&mut harness, Duration::from_secs(10), |n| n.app.document_generation() != generation && !n.app.is_busy());
    harness.run_steps(2);
    assert_eq!(screen(&harness), Screen::Overview);
}

#[test]
fn osu_link_open_shows_overview() {
    // An osu! link (like File › Open, a drop or an .osz) arms the open origin before it opens.
    let scratch = Scratch::new("ovs-link");
    let (_, hard) = four_diff_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hard.clone());
    let easy = diff_path(&hard, "Easy");
    harness.state_mut().overview.arm_origin();
    harness.state_mut().app.request_open(easy.clone());
    wait_open(&mut harness, &easy);
    assert_eq!(screen(&harness), Screen::Overview, "a same-folder open from a link still shows the Overview");
}

#[test]
fn revert_keeps_editor() {
    let scratch = Scratch::new("ovs-revert");
    let (_, hard) = four_diff_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hard);
    add_hit(&mut harness);
    let generation = harness.state().app.document_generation();
    harness.state_mut().app.revert_document();
    step_until(&mut harness, Duration::from_secs(10), |n| n.app.document_generation() != generation && !n.app.is_busy());
    harness.run_steps(2);
    assert_eq!(screen(&harness), Screen::Editor);
}

#[test]
fn same_folder_diff_switch_keeps_the_editor() {
    let scratch = Scratch::new("ovs-same-folder");
    let (_, hard) = four_diff_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hard.clone());
    let normal = diff_path(&hard, "Normal");
    harness.state_mut().app.request_open(normal.clone());
    wait_open(&mut harness, &normal);
    assert_eq!(screen(&harness), Screen::Editor);
}

#[test]
fn start_screen_wins_over_overview() {
    let scratch = Scratch::new("ovs-start-wins");
    let (mut harness, _) = open_overview(&scratch);
    harness.state_mut().start.home = true;
    harness.run_steps(3);
    assert!(harness.query_by_label("Overview: Hitsounds").is_none(), "the Start screen shows instead");
    assert!(harness.query_by_label("Resume editing").is_some());
}

#[test]
fn pref_off_opens_in_editor() {
    let scratch = Scratch::new("ovs-pref-off");
    let (_, hard) = four_diff_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    harness.state_mut().app.update_preferences(|p| p.open_mapset_in_overview = false);
    open_copied_map_to_overview(&mut harness, hard);
    assert_eq!(screen(&harness), Screen::Editor);
    assert!(harness.query_by_label("Overview: Hitsounds").is_none());
}

#[test]
fn old_prefs_without_field_loads_as_on() {
    let old: dawsu_application::Preferences = serde_json::from_str(r#"{"show_browser":true}"#).unwrap();
    assert!(old.open_mapset_in_overview);
}

#[test]
fn double_click_row_opens_it_in_editor_and_centres_time() {
    let scratch = Scratch::new("ovs-double-click");
    let (mut harness, hard) = open_overview(&scratch);
    let duration = harness.state().app.duration_ms();
    let at = lane_point(&harness, "Easy", 0.5);
    click_at(&mut harness, at, 2);
    let easy = diff_path(&hard, "Easy");
    wait_open(&mut harness, &easy);
    assert_eq!(screen(&harness), Screen::Editor);
    let playhead = harness.state().app.visual_position_ms();
    assert!((playhead - duration / 2.0).abs() < duration * 0.02, "playhead {playhead} near {}", duration / 2.0);
    let view = &harness.state().view;
    assert!(view.start_ms < playhead, "the time is on screen: start {} vs {playhead}", view.start_ms);
    assert!(harness.query_by_label("Overview").is_some(), "the Overview button comes back");
}

#[test]
fn enter_opens_selected_row() {
    let scratch = Scratch::new("ovs-enter");
    let (mut harness, hard) = open_overview(&scratch);
    let at = lane_point(&harness, "Normal", 0.3);
    click_at(&mut harness, at, 1);
    let normal = diff_path(&hard, "Normal");
    assert_eq!(harness.state().overview.selected.as_ref(), Some(&normal));
    assert_eq!(screen(&harness), Screen::Overview, "one click only selects");
    harness.key_press(egui::Key::Enter);
    wait_open(&mut harness, &normal);
    assert_eq!(screen(&harness), Screen::Editor);
}

#[test]
fn rows_take_no_keyboard_focus() {
    // A focused row would draw no ring and block Up/Down/Enter/F2 (review M1).
    let scratch = Scratch::new("ovs-focus");
    let (mut harness, hard) = open_overview(&scratch);
    let at = lane_point(&harness, "Normal", 0.3);
    click_at(&mut harness, at, 1);
    let normal = diff_path(&hard, "Normal");
    assert_eq!(harness.state().overview.selected.as_ref(), Some(&normal));
    harness.key_press(egui::Key::ArrowDown);
    harness.run_steps(2);
    let moved = harness.state().overview.selected.clone();
    assert!(moved.is_some() && moved.as_ref() != Some(&normal), "Down moves the selection after a click: {moved:?}");
    for _ in 0..40 {
        harness.key_press(egui::Key::Tab);
        harness.run_steps(2);
        for label in ["Hitsounds", "Hard", "Normal", "Easy"] {
            assert!(!harness.get_by_label(&format!("Overview: {label}")).is_focused(), "{label} row took focus");
        }
    }
}

#[test]
fn double_click_anchor_row_opens_editor_without_reopen() {
    let scratch = Scratch::new("ovs-anchor");
    let (mut harness, _) = open_overview(&scratch);
    let generation = harness.state().app.document_generation();
    let at = lane_point(&harness, "Hard", 0.25);
    click_at(&mut harness, at, 2);
    assert_eq!(screen(&harness), Screen::Editor);
    assert_eq!(harness.state().app.document_generation(), generation, "no reopen");
}

#[test]
fn dirty_anchor_shows_save_prompt_and_cancel_stays_on_overview() {
    let scratch = Scratch::new("ovs-dirty");
    let (mut harness, hard) = open_overview(&scratch);
    add_hit(&mut harness);
    assert!(harness.state().app.is_dirty());
    let at = lane_point(&harness, "Easy", 0.5);
    click_at(&mut harness, at, 2);
    assert!(harness.state().app.has_pending_open(), "the save prompt asks first");
    harness.state_mut().app.clear_pending_open();
    harness.run_steps(5);
    assert_eq!(screen(&harness), Screen::Overview);
    assert_eq!(harness.state().app.document().unwrap().path, hard);
}

#[test]
fn cancelled_prompt_drops_pending_open() {
    let scratch = Scratch::new("ovs-cancel");
    let (mut harness, hard) = open_overview(&scratch);
    add_hit(&mut harness);
    let easy = diff_path(&hard, "Easy");
    harness.state_mut().overview_open(easy, 500.0);
    harness.run_steps(1);
    assert!(harness.state().overview.pending.is_some());
    harness.state_mut().app.clear_pending_open();
    harness.run_steps(5);
    assert!(harness.state().overview.pending.is_none(), "a cancelled prompt drops the pending open");
    // A later same-folder switch from the diff strip does not jump to the editor at the old time.
    assert_eq!(screen(&harness), Screen::Overview);
}

#[test]
fn open_failure_stays_on_overview() {
    let scratch = Scratch::new("ovs-fail");
    let (mut harness, hard) = open_overview(&scratch);
    let missing = hard.with_file_name("missing [Gone].osu");
    harness.state_mut().overview_open(missing, 0.0);
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy());
    harness.run_steps(5);
    assert_eq!(screen(&harness), Screen::Overview);
    assert!(harness.state().overview.pending.is_none());
    assert_eq!(harness.state().app.document().unwrap().path, hard);
}

#[test]
fn busy_open_shows_toast_and_stays() {
    let scratch = Scratch::new("ovs-busy");
    let (mut harness, hard) = open_overview(&scratch);
    // Another open is running: the row's open is refused with a toast.
    harness.state_mut().app.request_open(hard.clone());
    assert!(harness.state().app.is_busy());
    harness.state_mut().overview_open(diff_path(&hard, "Easy"), 0.0);
    assert!(harness.state().overview.pending.is_none());
    harness.run_steps(2);
    assert!(harness.query_by_label_contains("Busy").is_some(), "a busy toast shows");
    wait_open(&mut harness, &hard);
    assert_eq!(harness.state().app.document().unwrap().path, hard);
}

#[test]
fn overview_button_returns_from_editor() {
    let scratch = Scratch::new("ovs-button");
    let (_, hard) = four_diff_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, hard);
    settle_overview(&mut harness);
    harness.get_by_label("Overview").click();
    harness.run_steps(2);
    assert_eq!(screen(&harness), Screen::Overview);
    assert!(harness.query_by_label("Overview: Hitsounds").is_some());
    // F2 goes back and forth; View › Overview returns too.
    harness.key_press(egui::Key::F2);
    harness.run_steps(2);
    assert_eq!(screen(&harness), Screen::Editor);
    click_menu_item(&mut harness, "View", "Overview");
    harness.run_steps(2);
    assert_eq!(screen(&harness), Screen::Overview);
}

#[test]
fn overview_hidden_in_keysounds_mode() {
    let scratch = Scratch::new("ovs-keysounds");
    let (mut harness, _) = open_overview(&scratch);
    assert!(harness.query_by_label("Overview: Hitsounds").is_some());
    harness.state_mut().keys_mode = true;
    harness.run_steps(3);
    assert_eq!(screen(&harness), Screen::Editor, "entering Keysounds goes to the editor");
    assert!(harness.query_by_label("Overview: Hitsounds").is_none());
    assert!(harness.query_by_label("Overview").is_none(), "no Overview button in Keysounds mode");
    harness.key_press(egui::Key::F2);
    harness.run_steps(2);
    assert_eq!(screen(&harness), Screen::Editor);
    // Moved from `smoke_tests/mapset_overview.rs` (P3-02b SCR-1a2): no summary job runs in
    // Keysounds mode, and once Keysounds is left the shortcut brings the Overview back.
    assert!(harness.query_by_label("Overview: Hitsounds").is_none(), "hidden in Keysounds mode");
    assert!(!harness.state().app.mapset_overview_in_flight());
    harness.state_mut().keys_mode = false;
    harness.run_steps(3);
    harness.key_press(crate::overview_screen::SHORTCUT);
    harness.run_steps(2);
    assert!(harness.query_by_label("Overview: Hitsounds").is_some());
}

#[test]
fn overview_never_edits() {
    let scratch = Scratch::new("ovs-never-edits");
    let (mut harness, hard) = open_overview(&scratch);
    let before = osu_bytes(&hard);
    let version = history_version(&harness);
    for label in ["Hitsounds", "Hard", "Normal", "Easy"] {
        let at = lane_point(&harness, label, 0.4);
        click_at(&mut harness, at, 1);
        let header = row_rect(&harness, label).left_center() + egui::vec2(100.0, 0.0);
        click_at(&mut harness, header, 1);
    }
    let bookmarks = harness.state().app.document().unwrap().bookmarks().len();
    click_menu_item(&mut harness, "Map", "Add bookmark");
    harness.run_steps(2);
    assert_eq!(harness.state().app.document().unwrap().bookmarks().len(), bookmarks, "Map > Add bookmark is off on the Overview");
    assert_eq!(screen(&harness), Screen::Overview);
    assert_eq!(osu_bytes(&hard), before, "no .osu file changed");
    assert_eq!(history_version(&harness), version, "the undo history is unchanged");
}

#[test]
fn overview_keys_never_edit() {
    let scratch = Scratch::new("ovs-keys");
    let (mut harness, hard) = open_overview(&scratch);
    // In the editor first: an edit to undo and a copy to paste, so Ctrl+Z / Ctrl+V would act there.
    harness.key_press(egui::Key::F2);
    harness.run_steps(2);
    assert_eq!(screen(&harness), Screen::Editor);
    add_hit(&mut harness);
    harness.state_mut().app.command("selectAll");
    harness.run_steps(2);
    harness.state_mut().app.command("copy");
    harness.run_steps(2);
    harness.key_press(egui::Key::F2);
    harness.run_steps(2);
    assert_eq!(screen(&harness), Screen::Overview);
    let selected = selection_count(harness.state());
    assert!(selected > 0, "a live selection");
    let before = osu_bytes(&hard);
    let version = history_version(&harness);
    let mut keys = vec![
        (egui::Modifiers::NONE, egui::Key::ArrowUp),
        (egui::Modifiers::NONE, egui::Key::ArrowDown),
        (egui::Modifiers::NONE, egui::Key::Delete),
        (CTRL, egui::Key::V),
        (CTRL, egui::Key::Z),
    ];
    keys.extend([egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4].map(|k| (egui::Modifiers::NONE, k)));
    keys.extend(
        [egui::Key::A, egui::Key::S, egui::Key::D, egui::Key::F, egui::Key::G, egui::Key::H, egui::Key::J, egui::Key::K, egui::Key::L]
            .map(|k| (egui::Modifiers::NONE, k)),
    );
    for (m, key) in keys {
        harness.key_press_modifiers(m, key);
        harness.run_steps(2);
    }
    assert_eq!(screen(&harness), Screen::Overview);
    assert_eq!(osu_bytes(&hard), before);
    assert_eq!(history_version(&harness), version);
    assert_eq!(selection_count(harness.state()), selected, "the selected hits are unchanged");
    // The same keys do act in the editor, so the checks above are not empty.
    harness.key_press(egui::Key::F2);
    harness.run_steps(2);
    assert_eq!(screen(&harness), Screen::Editor);
    harness.key_press_modifiers(CTRL, egui::Key::V);
    harness.run_steps(2);
    let pasted = history_version(&harness);
    assert_ne!(pasted, version, "Ctrl+V pastes in the editor");
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert_ne!(history_version(&harness), pasted, "Ctrl+Z undoes in the editor");
}

/// R-P3-02b-SCR-1a review: another row asked while the first open runs gets the Busy toast, and
/// the first open still lands in the editor.
#[test]
fn another_row_during_an_open_keeps_the_first_open() {
    let scratch = Scratch::new("ovs-open-other-row");
    let (mut harness, hard) = open_overview(&scratch);
    let easy = diff_path(&hard, "Easy");
    harness.state_mut().overview_open(easy.clone(), 500.0);
    assert!(harness.state().app.is_busy() || harness.state().app.has_pending_open(), "the first open runs");
    harness.state_mut().overview_open(diff_path(&hard, "Normal"), 0.0);
    assert!(harness.state().overview.pending.as_ref().is_some_and(|p| p.path == easy), "the first open stays pending");
    harness.run_steps(2);
    assert!(harness.query_by_label_contains("Busy").is_some(), "the second row gets the busy toast");
    wait_open(&mut harness, &easy);
    assert_eq!(screen(&harness), Screen::Editor, "the first open still goes on to the editor");
}

#[test]
fn second_open_of_the_same_row_keeps_the_first() {
    // Enter twice (or double-click then Enter) while the open runs: one open, it lands in the editor (review M1).
    let scratch = Scratch::new("ovs-open-twice");
    let (mut harness, hard) = open_overview(&scratch);
    let easy = diff_path(&hard, "Easy");
    harness.state_mut().overview_open(easy.clone(), 500.0);
    assert!(harness.state().app.is_busy() || harness.state().app.has_pending_open(), "the first open runs");
    harness.state_mut().overview_open(easy.clone(), 500.0);
    assert!(harness.state().overview.pending.is_some(), "the second request keeps the pending open");
    harness.run_steps(2);
    assert!(harness.query_by_label_contains("Busy").is_none(), "no busy toast for our own open");
    wait_open(&mut harness, &easy);
    assert_eq!(screen(&harness), Screen::Editor);
}

#[derive(Debug)]
struct DropFile(PathBuf);

impl egui::DroppedFile for DropFile {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn overview_audio_drop_is_ignored() {
    let scratch = Scratch::new("ovs-drop");
    let (mut harness, hard) = open_overview(&scratch);
    let wav = hard.with_file_name("drop.wav");
    fs::write(&wav, b"RIFF").unwrap();
    let version = history_version(&harness);
    let at = lane_point(&harness, "Hard", 0.5);
    harness.input_mut().events.push(egui::Event::PointerMoved(at));
    harness.input_mut().dropped_files.push(Arc::new(DropFile(wav)));
    harness.run_steps(3);
    assert_eq!(history_version(&harness), version);
    assert_eq!(screen(&harness), Screen::Overview);
}

#[test]
fn overview_edit_menu_disabled() {
    let rules = crate::menus::Rules { overview: true, selection: 3, history_position: 1, history_len: 2, ..Default::default() };
    for id in ["undo", "redo", "cut", "copy", "delete", "paste", "duplicate", "addBookmark", "addLane", "tapRecord"] {
        assert!(!crate::menus::enabled(id, true, &rules), "{id} is off on the Overview");
    }
    assert!(crate::menus::enabled("save", true, &rules));
    let editor = crate::menus::Rules { overview: false, ..rules };
    assert!(crate::menus::enabled("undo", true, &editor));
}

#[test]
fn editor_screen_runs_no_overview_job() {
    // Opened straight in the editor: the summary job never runs (plan § 8.2 M3).
    let scratch = Scratch::new("ovs-no-job");
    let (_, hard) = four_diff_mapset(&scratch);
    let mut harness = build_harness(&scratch);
    harness.state_mut().app.update_preferences(|p| p.open_mapset_in_overview = false);
    open_copied_map_to_overview(&mut harness, hard);
    assert_eq!(screen(&harness), Screen::Editor);
    for _ in 0..30 {
        harness.step();
        assert!(!harness.state().app.mapset_overview_in_flight(), "no Overview job while the editor shows");
    }
    // The open difficulty's row comes from memory; no sibling `.osu` file was read.
    let open = harness.state().app.document().map(|d| d.path.clone());
    let rows = &harness.state().app.mapset_overview().rows;
    assert!(rows.iter().all(|r| Some(&r.path) == open.as_ref()), "only the open row: {:?}", rows.iter().map(|r| &r.version).collect::<Vec<_>>());
}

// P3-02 S2 rows on the Overview screen (moved from `smoke_tests/mapset_overview.rs`, P3-02b SCR-1a2).

/// The synthetic `[Hitsounds]` + `[Hard]` mapset plus `[Easy]` and `[Normal]`; returns the folder
/// and the `[Hard]` path.
pub(super) fn four_diff_mapset(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let (_, hard) = copy_synthetic_multi_diff(scratch);
    let text = fs::read_to_string(&hard).expect("read Hard");
    for (version, hits) in [("Easy", 2), ("Normal", 3)] {
        let mut map = text.replace("Version:Hard", &format!("Version:{version}"));
        // Fewer hit objects: keep the first `hits` lines of [HitObjects].
        let objects = map.find("[HitObjects]\n").unwrap() + "[HitObjects]\n".len();
        let kept: String = map[objects..].lines().take(hits).map(|l| format!("{l}\n")).collect();
        map.truncate(objects);
        map.push_str(&kept);
        fs::write(hard.with_file_name(format!("dawsu! - Journey (Tests) [{version}].osu")), map).expect("write diff");
    }
    (hard.parent().unwrap().to_path_buf(), hard)
}

/// Steps until the overview lists all 4 difficulties and no summary job runs.
pub(super) fn settle_overview(harness: &mut Harness<'_, Native>) {
    step_until(harness, Duration::from_secs(10), |n| n.app.mapset_overview().rows.len() == 4 && !n.app.mapset_overview_in_flight());
    harness.run_steps(3);
}

fn open_four_diffs(scratch: &Scratch) -> Harness<'static, Native> {
    let (_, hard) = four_diff_mapset(scratch);
    let mut harness = build_harness(scratch);
    open_copied_map_to_overview(&mut harness, hard);
    settle_overview(&mut harness);
    harness
}

/// The rows whose marks were built, in that order.
fn built(harness: &Harness<'_, Native>) -> Vec<PathBuf> {
    crate::overview_screen::rows::state(&harness.ctx).lock().unwrap().built.clone()
}

/// The overview rows top to bottom, by their screen-reader labels.
pub(super) fn row_labels(harness: &Harness<'_, Native>) -> Vec<String> {
    let mut rows: Vec<(f32, String)> = harness
        .query_all_by_label_contains("Overview: ")
        .map(|n| {
            (n.rect().top(), {
                // A Label node carries its text as the value.
                let node = n.accesskit_node();
                node.label().filter(|l| !l.is_empty()).or_else(|| node.value()).unwrap_or_default().trim_start_matches("Overview: ").to_string()
            })
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, l)| l).collect()
}

pub(super) fn set_stars(harness: &mut Harness<'_, Native>, stars: &[(&str, f64)]) {
    let ov = harness.state().app.mapset_overview().clone();
    let by_path: HashMap<PathBuf, f64> = stars.iter().map(|(v, s)| (ov.rows.iter().find(|r| r.version == *v).unwrap().path.clone(), *s)).collect();
    harness.state_mut().app.set_mapset_overview_stars(by_path);
    harness.run_steps(2);
}

/// Steps through the application's 300 ms open-row debounce until `done`.
fn wait_debounce(harness: &mut Harness<'_, Native>, mut done: impl FnMut(&Native) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "the open row never rebuilt");
        std::thread::sleep(Duration::from_millis(20));
        harness.step();
    }
    harness.run_steps(3);
}

fn open_row_revision(native: &Native) -> u64 {
    let open = native.app.document().map(|d| d.path.clone());
    native.app.mapset_overview().rows.iter().find(|r| Some(&r.path) == open.as_ref()).map_or(0, |r| r.revision)
}

/// Adds a hit at `ms` on the first lane that takes one.
fn add_hit_at(harness: &mut Harness<'_, Native>, ms: f64) {
    let lanes = harness.state().scene.as_ref().unwrap().lanes.len();
    assert!((0..lanes).any(|row| harness.state_mut().app.toggle_step_hit(row, ms)), "no lane took a hit at {ms} ms");
}

#[test]
fn lists_every_diff_in_order() {
    let scratch = Scratch::new("overview-order");
    let mut harness = open_four_diffs(&scratch);
    // Unrated: [Hitsounds] pinned first, then by hit count.
    assert_eq!(row_labels(&harness), ["Hitsounds", "Hard", "Normal", "Easy"]);
    set_stars(&mut harness, &[("Easy", 4.8), ("Normal", 2.3), ("Hard", 3.4)]);
    assert_eq!(row_labels(&harness), ["Hitsounds", "Easy", "Hard", "Normal"], "rated rows go by star rating, highest first");
    // The song's waveform stands over the rows, and the main difficulty heads them.
    let song = harness.get_by_label(crate::overview_screen::screen::SONG).rect();
    let main = row_rect(&harness, "Hitsounds");
    assert!(main.height() >= 34.0 && (main.top() - song.bottom()).abs() < 1.0, "{main:?} under the song {song:?}");
}

#[test]
fn row_marks_rebuild_only_when_the_row_changes() {
    let scratch = Scratch::new("overview-uploads");
    let mut harness = open_four_diffs(&scratch);
    // A row is built when it is read, and once more when its comparison with the main one is in.
    let settled = |n: &Native| {
        let ov = n.app.mapset_overview();
        ov.rows.iter().all(|r| !matches!(n.app.mapset_row_integrity(&r.path), RowIntegrity::Pending))
    };
    step_until(&mut harness, Duration::from_secs(20), settled);
    harness.run_steps(3);
    let open = harness.state().app.document().map(|d| d.path.clone()).unwrap();
    let at_open = built(&harness);
    for row in &harness.state().app.mapset_overview().rows {
        let times = at_open.iter().filter(|path| **path == row.path).count();
        assert!((1..=2).contains(&times), "{}: built {times} times", row.version);
    }
    harness.run_steps(10);
    assert_eq!(built(&harness), at_open, "no rebuild per frame");

    // An edit inside the song: only the open row rebuilds, after the debounce.
    let revision = open_row_revision(harness.state());
    add_hit_at(&mut harness, 0.0);
    harness.run_steps(2);
    // Unsaved work is not compared, so the row loses its comparison at once.
    let inside = built(&harness);
    assert!(inside.len() <= at_open.len() + 1 && inside[at_open.len()..].iter().all(|path| *path == open), "nothing else inside the debounce");
    wait_debounce(&mut harness, |n| open_row_revision(n) != revision);
    step_until(&mut harness, Duration::from_secs(20), settled);
    harness.run_steps(3);
    let after_edit = built(&harness);
    let new = &after_edit[at_open.len()..];
    assert!((1..=2).contains(&new.len()) && new.iter().all(|path| *path == open), "only the edited row: {new:?}");

    // An edit past the song end moves the duration: the marks are drawn against the new
    // duration live, so only the edited row rebuilds.
    let duration = harness.state().app.duration_ms();
    let revision = open_row_revision(harness.state());
    add_hit_at(&mut harness, duration + 1000.0);
    assert!(harness.state().app.duration_ms() > duration);
    wait_debounce(&mut harness, |n| open_row_revision(n) != revision);
    step_until(&mut harness, Duration::from_secs(20), settled);
    harness.run_steps(3);
    let after_longer = built(&harness);
    let new = &after_longer[after_edit.len()..];
    assert_eq!(new, [open], "a new duration alone rebuilds nothing");
    harness.run_steps(10);
    assert_eq!(built(&harness), after_longer);
}

/// Every row's marks are one mesh (no texture), whatever the hit count.
#[test]
fn draw_is_one_mesh_per_row() {
    let scratch = Scratch::new("overview-quads");
    let mut harness = open_four_diffs(&scratch);
    harness.run_steps(1);
    for version in ["Hitsounds", "Hard", "Normal", "Easy"] {
        let row = row_rect(&harness, version);
        // The names beside the lanes have the Listen icon, a mesh of its own.
        let row = egui::Rect::from_min_max(egui::pos2(row.left() + names_w(&harness), row.top()), row.max);
        let meshes: Vec<&egui::Mesh> = harness
            .output()
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Mesh(mesh) if row.contains(mesh.calc_bounds().center()) => Some(&**mesh),
                _ => None,
            })
            .collect();
        assert_eq!(meshes.len(), 1, "one mesh in the {version} row");
        assert_eq!(meshes[0].texture_id, egui::TextureId::default(), "untextured: no stretched picture");
        assert!(meshes[0].vertices.len() >= 8, "guides and marks in the one mesh");
    }
}

#[test]
fn is_shown_by_default_and_the_view_menu_returns_to_it() {
    let scratch = Scratch::new("overview-view-menu");
    let mut harness = open_four_diffs(&scratch);
    assert!(harness.query_by_label("Overview: Hitsounds").is_some(), "shown by default");
    let in_menus = crate::menus_data::MENUS
        .iter()
        .find(|(title, _)| *title == "View")
        .unwrap()
        .1
        .iter()
        .any(|row| matches!(row, crate::menus_data::Row::Item { id: "mapsetOverview", label: "Overview", command: None }));
    assert!(in_menus, "the View row comes from the MENUS table");
    harness.key_press(crate::overview_screen::SHORTCUT);
    harness.run_steps(2);
    assert!(harness.query_by_label("Overview: Hitsounds").is_none(), "the editor shows instead");
    assert!(harness.query_by_label("Overview: Hard").is_none());
    click_menu_item(&mut harness, "View", "Overview");
    harness.run_steps(2);
    assert!(harness.query_by_label("Overview: Hitsounds").is_some(), "View › Overview shows it again");
}

#[test]
fn choice_survives_a_restart() {
    // The old panel's on/off choice is now the "open in Overview" preference; the panel height has
    // no counterpart on a full screen (owner, 2026-12-04).
    let scratch = Scratch::new("overview-restart");
    let (_, hard) = four_diff_mapset(&scratch);
    let data = scratch.path("persistent");
    fs::create_dir_all(&data).unwrap();
    let open = |data: &std::path::Path| {
        let app = Application::headless_persistent(data.to_path_buf());
        let state = Native::new(app, Arc::new(updater::StagedUpdate::default()), 1.0);
        let mut harness = Harness::builder()
            .with_size(DEFAULT_SIZE)
            .with_step_dt(1.0 / 60.0)
            .allow_missing_glyphs()
            .with_context_setup(|ctx| {
                theme::apply(ctx);
                ctx.options_mut(|o| o.quit_shortcuts.clear());
            })
            .build_ui_state(|ui, native: &mut Native| native.draw_ui(ui), state);
        open_copied_map_to_overview(&mut harness, hard.clone());
        harness
    };
    let mut harness = open(&data);
    assert_eq!(harness.state().overview.screen, crate::overview_screen::Screen::Overview);
    harness.state_mut().app.update_preferences(|p| p.open_mapset_in_overview = false);
    harness.state_mut().app.save_preferences();
    drop(harness);

    // A restart: the mapset opens straight in the editor.
    let harness = open(&data);
    assert_eq!(harness.state().overview.screen, crate::overview_screen::Screen::Editor);
    assert!(harness.query_by_label("Overview: Hitsounds").is_none());
}

/// `(folder, .osu file name, stars)` in a minimal osu!.db (format 20211103, osu! mode stars only),
/// as in dawsu-application's mapset overview tests.
fn osu_db(maps: &[(&str, &str, f64)]) -> Vec<u8> {
    fn string(out: &mut Vec<u8>, s: &str) {
        out.push(0x0b);
        out.push(u8::try_from(s.len()).expect("short test string"));
        out.extend_from_slice(s.as_bytes());
    }
    let mut out = Vec::new();
    out.extend_from_slice(&20211103i32.to_le_bytes());
    out.extend_from_slice(&1i32.to_le_bytes()); // folder count
    out.push(1); // account unlocked
    out.extend_from_slice(&0i64.to_le_bytes()); // unlock date
    string(&mut out, "player");
    out.extend_from_slice(&i32::try_from(maps.len()).unwrap().to_le_bytes());
    for (i, (folder, file, stars)) in maps.iter().enumerate() {
        for s in ["Artist", "Artist", "Song", "Song", "m", "diff", "audio.mp3", "md5", file] {
            string(&mut out, s);
        }
        out.push(0); // ranked status
        out.extend_from_slice(&[0u8; 6]); // circle, slider, spinner counts
        out.extend_from_slice(&0i64.to_le_bytes()); // last modified
        out.extend_from_slice(&[0u8; 16]); // AR, CS, HP, OD (f32)
        out.extend_from_slice(&1.4f64.to_le_bytes()); // slider velocity
        out.extend_from_slice(&1i32.to_le_bytes()); // osu! mode: one (mods, stars) pair
        out.push(0x08);
        out.extend_from_slice(&0i32.to_le_bytes());
        out.push(0x0d);
        out.extend_from_slice(&stars.to_le_bytes());
        out.extend_from_slice(&[0u8; 12]); // taiko, catch, mania: no stars
        out.extend_from_slice(&[0u8; 12]); // drain, total, preview
        out.extend_from_slice(&1i32.to_le_bytes()); // one timing point, zeroed
        out.extend_from_slice(&[0u8; 17]);
        out.extend_from_slice(&(100 + i32::try_from(i).unwrap()).to_le_bytes()); // beatmap id
        out.extend_from_slice(&1i32.to_le_bytes()); // set id
        out.extend_from_slice(&0i32.to_le_bytes()); // thread id
        out.extend_from_slice(&[9u8; 4]); // grades
        out.extend_from_slice(&[0u8; 6]); // local offset, stack leniency
        out.push(0); // mode
        string(&mut out, "source");
        string(&mut out, "tags");
        out.extend_from_slice(&0i16.to_le_bytes()); // online offset
        out.push(0x00); // title font
        out.push(1); // unplayed
        out.extend_from_slice(&0i64.to_le_bytes()); // last played
        out.push(0); // osz2
        string(&mut out, folder);
        out.extend_from_slice(&[0u8; 18]);
    }
    out
}

#[test]
fn orders_rows_by_osu_db_stars_after_the_start_screen() {
    // Plan minor fix 11: a scratch Songs/ folder holding the mapset, with a copied osu!.db beside it.
    let scratch = Scratch::new("overview-real-stars");
    let (mapset, _) = four_diff_mapset(&scratch);
    let songs = scratch.path("Songs");
    fs::create_dir_all(&songs).unwrap();
    let set = songs.join("Set");
    fs::rename(&mapset, &set).unwrap();
    let file = |v: &str| format!("dawsu! - Journey (Tests) [{v}].osu");
    let (easy, hard, normal) = (file("Easy"), file("Hard"), file("Normal"));
    fs::write(scratch.path("osu!.db"), osu_db(&[("Set", &easy, 4.8), ("Set", &normal, 2.3), ("Set", &hard, 3.4)])).unwrap();

    let mut harness = build_harness(&scratch);
    harness.state_mut().app.update_preferences(|p| p.songs_folder = songs.clone());
    // The Start screen's Songs list fills the one Songs index cache.
    step_until(&mut harness, Duration::from_secs(10), |n| n.start.songs_cache().is_some());
    open_copied_map_to_overview(&mut harness, set.join(&hard));
    // The summary job ends after its star lookup.
    settle_overview(&mut harness);
    assert_eq!(row_labels(&harness), ["Hitsounds", "Easy", "Hard", "Normal"], "rows go by the osu!.db star rating, highest first");
    let stars = |v: &str| {
        let ov = harness.state().app.mapset_overview();
        ov.stars.get(&ov.rows.iter().find(|r| r.version == v).unwrap().path).copied().flatten()
    };
    assert_eq!((stars("Easy"), stars("Hard"), stars("Normal"), stars("Hitsounds")), (Some(4.8), Some(3.4), Some(2.3), None));
}

#[test]
fn leaves_room_at_1024x640() {
    // PL-FINDING-18, replaced (plan § 8.3 m2): the Overview has the whole body to itself, and the
    // editor no longer shares its height with a panel.
    let scratch = Scratch::new("overview-cramped");
    let (_, hard) = four_diff_mapset(&scratch);
    let mut harness = build_harness_with_size(&scratch, egui::vec2(1024.0, 640.0));
    open_copied_map_to_overview(&mut harness, hard);
    settle_overview(&mut harness);
    for label in ["Overview: Hitsounds", "Overview: Hard", "Overview: Normal", "Overview: Easy"] {
        let rect = harness.get_by_label(label).rect();
        assert!(rect.bottom() <= 640.0, "{label} is inside the window: {rect:?}");
    }
    harness.key_press(crate::overview_screen::SHORTCUT);
    harness.run_steps(3);
    assert!(!harness.state().view.header_rects.is_empty(), "the timeline paints lane rows at 1024x640");
}

fn wheel(h: &mut Harness<'_, Native>, at: egui::Pos2, turn: f32, modifiers: egui::Modifiers) {
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0., turn),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers,
    });
    h.run_steps(4);
}

#[test]
fn ctrl_shift_wheel_resizes_every_row_without_retiming() {
    let scratch = Scratch::new("overview-row-zoom");
    let (mut h, _) = open_overview(&scratch);
    let (normal, main) = (row_rect(&h, "Normal"), row_rect(&h, "Hitsounds"));
    let view = h.state().overview.view;
    let history = history_version(&h);
    let both = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
    let at = lane_point(&h, "Normal", 0.5);
    wheel(&mut h, at, 1., both);
    assert!(row_rect(&h, "Normal").height() > normal.height(), "Ctrl+Shift+wheel makes the rows taller");
    assert!(row_rect(&h, "Hitsounds").height() > main.height(), "the main row too");
    wheel(&mut h, at, -1., both);
    assert_eq!(row_rect(&h, "Normal").height(), normal.height(), "and shorter again");
    assert_eq!(h.state().overview.view, view, "the song does not zoom or scroll");
    assert_eq!(history_version(&h), history);
}

/// Ctrl+wheel zooms the song and keeps the time under the pointer there, to the pixel.
#[test]
fn ctrl_wheel_zooms_at_the_pointer() {
    let scratch = Scratch::new("overview-wheel-zoom");
    let (mut h, _) = open_overview(&scratch);
    let rows = ["Hitsounds", "Hard", "Normal", "Easy"].map(|v| row_rect(&h, v));
    let duration = h.state().app.duration_ms();
    let time_at = |h: &Harness<'_, Native>, x: f32| {
        let row = row_rect(h, "Normal");
        let left = row.left() + names_w(h);
        let m = h.state().overview.view.mapping(left, row.right() - left, duration);
        (m.ms_at(x), m.ms_per_px())
    };
    for fraction in [0.2, 0.5, 0.8] {
        let at = lane_point(&h, "Normal", fraction);
        let (before, _) = time_at(&h, at.x);
        for turn in [1., 1., -1.] {
            let zoom = h.state().overview.view.zoom;
            wheel(&mut h, at, turn, egui::Modifiers::CTRL);
            assert_ne!(h.state().overview.view.zoom, zoom, "a turn of {turn} zooms");
            let (now, ms_per_px) = time_at(&h, at.x);
            assert!((now - before).abs() < ms_per_px, "the time under the pointer moved {} px at {fraction}", (now - before).abs() / ms_per_px);
        }
    }
    assert_eq!(["Hitsounds", "Hard", "Normal", "Easy"].map(|v| row_rect(&h, v)), rows, "the whole-song strip moves no row");
    for _ in 0..12 {
        let at = lane_point(&h, "Normal", 0.5);
        wheel(&mut h, at, -1., egui::Modifiers::CTRL);
    }
    assert_eq!(h.state().overview.view.zoom, crate::overview_screen::view::MIN_ZOOM, "out to the whole song");
}

#[test]
fn overview_edit_routes_open_the_selected_difficulty() {
    for size in [egui::vec2(960.0, 932.0), egui::vec2(1280.0, 720.0), egui::vec2(1920.0, 1080.0)] {
        for route in ["button", "Enter", "double-click"] {
            let scratch = Scratch::new("overview-edit");
            let (_, hard) = four_diff_mapset(&scratch);
            let easy = diff_path(&hard, "Easy");
            let mut harness = build_harness_with_size(&scratch, size);
            open_copied_map_to_overview(&mut harness, hard);
            settle_overview(&mut harness);
            assert_eq!(screen(&harness), Screen::Overview);
            assert_label_in_viewport(&harness, "Open in editor", route);
            let point = lane_point(&harness, "Easy", 0.4);
            if route == "double-click" {
                click_at(&mut harness, point, 2);
            } else {
                click_at(&mut harness, point, 1);
                assert_eq!(screen(&harness), Screen::Overview);
                if route == "button" {
                    harness.get_by_label("Open in editor").click();
                } else {
                    harness.key_press(egui::Key::Enter);
                }
            }
            wait_open(&mut harness, &easy);
            assert_eq!(screen(&harness), Screen::Editor);
        }
    }
}
