//! P3-02b SCR-1a: the Overview screen (entry, exit, open sequencing, input isolation).

use super::mapset_overview::{four_diff_mapset, settle_overview};
use super::*;
use crate::overview_screen::Screen;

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
fn osu_bytes(hard: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files: Vec<_> = fs::read_dir(hard.parent().unwrap())
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "osu"))
        .map(|p| (p.clone(), fs::read(&p).unwrap()))
        .collect();
    files.sort();
    files
}

fn history_version(harness: &Harness<'_, Native>) -> u64 {
    harness.state().app.document().unwrap().composer.history.version()
}

fn row_rect(harness: &Harness<'_, Native>, version: &str) -> egui::Rect {
    harness.get_by_label(&format!("Overview: {version}")).rect()
}

fn click_at(harness: &mut Harness<'_, Native>, pos: egui::Pos2, clicks: usize) {
    harness.input_mut().events.push(egui::Event::PointerMoved(pos));
    harness.step();
    for _ in 0..clicks {
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        }
        harness.step();
    }
    harness.run_steps(2);
}

/// A point in a row's lane at `fraction` of the song.
fn lane_point(harness: &Harness<'_, Native>, version: &str, fraction: f32) -> egui::Pos2 {
    let rect = row_rect(harness, version);
    let left = rect.left() + 220.0;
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
    for label in ["Overview: Song", "Overview: Hitsounds", "Overview: Hard", "Overview: Normal", "Overview: Easy"] {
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
    assert!(harness.query_by_label("Overview: Song").is_none(), "the Start screen shows instead");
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
    assert!(harness.query_by_label("Overview: Song").is_none());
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
        for label in ["Song", "Hitsounds", "Hard", "Normal", "Easy"] {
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
    assert!(harness.query_by_label("Overview: Song").is_some());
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
    harness.state_mut().keys_mode = true;
    harness.run_steps(3);
    assert_eq!(screen(&harness), Screen::Editor, "entering Keysounds goes to the editor");
    assert!(harness.query_by_label("Overview: Song").is_none());
    assert!(harness.query_by_label("Overview").is_none(), "no Overview button in Keysounds mode");
    harness.key_press(egui::Key::F2);
    harness.run_steps(2);
    assert_eq!(screen(&harness), Screen::Editor);
}

#[test]
fn overview_never_edits() {
    let scratch = Scratch::new("ovs-never-edits");
    let (mut harness, hard) = open_overview(&scratch);
    let before = osu_bytes(&hard);
    let version = history_version(&harness);
    for label in ["Song", "Hitsounds", "Hard", "Normal", "Easy"] {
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
    let mut keys = vec![(egui::Modifiers::NONE, egui::Key::ArrowUp), (egui::Modifiers::NONE, egui::Key::ArrowDown), (egui::Modifiers::NONE, egui::Key::Delete), (CTRL, egui::Key::V), (CTRL, egui::Key::Z)];
    keys.extend([egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4].map(|k| (egui::Modifiers::NONE, k)));
    keys.extend([egui::Key::A, egui::Key::S, egui::Key::D, egui::Key::F, egui::Key::G, egui::Key::H, egui::Key::J, egui::Key::K, egui::Key::L].map(|k| (egui::Modifiers::NONE, k)));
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
