//! P3-05 S6: the `Vol` lane under Overview rows (draw, move, delete and switch curve points by
//! hand; one undo step per gesture; 6-100 %; no `.osu` change; no seek or open), and P3-05 S7: the
//! Group header and the "Write volume curves…" button.

use super::overview_screen::{click_at, four_diff_mapset, history_version, names_w, osu_bytes, row_rect};
use super::*;
use crate::overview_screen::Screen;
use crate::overview_screen::volume_header;
use crate::overview_screen::volume_lane::{self, Act, LaneState};
use dawsu_application::mapset_overview::DiffSummary;
use dawsu_application::mapset_overview::volume_curves::{CurveLoad, VolumeCurvesState};
use dawsu_application::mapset_overview::volume_write::ONE_WAY;
use dawsu_hitsounding::volume_envelope::{CurveKind, VolumePoint};
use dawsu_hitsounding::volume_group::GroupMode;

/// The 4-difficulty mapset on the Overview with all rows read; returns the `[Hard]` path as
/// the documents and rows hold it.
fn open(scratch: &Scratch, rows: usize) -> (Harness<'static, Native>, PathBuf) {
    open_at(scratch, rows, DEFAULT_SIZE)
}

/// `open` at an explicit window size.
fn open_at(scratch: &Scratch, rows: usize, size: egui::Vec2) -> (Harness<'static, Native>, PathBuf) {
    let (_, hard) = four_diff_mapset(scratch);
    if rows == 5 {
        let text = fs::read_to_string(&hard).unwrap().replace("Mode: 0", "Mode: 1").replace("Version:Hard", "Version:Taiko");
        fs::write(hard.with_file_name("dawsu! - Journey (Tests) [Taiko].osu"), text).unwrap();
    }
    let mut harness = build_harness_with_size(scratch, size);
    open_copied_map_to_overview(&mut harness, hard.clone());
    step_until(&mut harness, Duration::from_secs(10), |n| n.app.mapset_overview().rows.len() == rows && !n.app.mapset_overview_in_flight());
    harness.run_steps(3);
    (harness, fs::canonicalize(&hard).unwrap())
}

/// Selects `version`, so its row unfolds.
fn select(harness: &mut Harness<'_, Native>, version: &str) {
    let row = row_rect(harness, version);
    click_at(harness, egui::pos2(row.right() - 40.0, row.center().y), 1);
}

/// Selects `version`, shows its volume lane and waits until its curves are loaded (or read-only).
fn unfold(harness: &mut Harness<'_, Native>, version: &str) {
    select(harness, version);
    if harness.query_by_label(&format!("Vol lane: {version}")).is_none() {
        let at = harness.get_by_label(&format!("Vol: {version}")).rect().center();
        click_at(harness, at, 1);
    }
    assert!(harness.query_by_label(&format!("Vol lane: {version}")).is_some(), "the {version} lane unfolds");
    step_until(harness, Duration::from_secs(10), |n| n.app.volume_curves().load_state() != CurveLoad::Loading);
    harness.run_steps(2);
}

fn lane_rect(harness: &Harness<'_, Native>, version: &str) -> egui::Rect {
    harness.get_by_label(&format!("Vol lane: {version}")).rect()
}

/// A point in `version`'s lane at `fraction` of the visible song and `volume` %.
fn lane_at(harness: &Harness<'_, Native>, version: &str, fraction: f32, volume: f32) -> egui::Pos2 {
    let rect = lane_rect(harness, version);
    let left = rect.left() + names_w(harness);
    let (top, bottom) = (rect.top() + 8.0, rect.bottom() - 8.0);
    egui::pos2(left + (rect.right() - left) * fraction, bottom - volume / 100.0 * (bottom - top))
}

fn curve(harness: &Harness<'_, Native>, path: &std::path::Path) -> Vec<VolumePoint> {
    harness.state().app.volume_curves().curve(path).map(|e| e.points.clone()).unwrap_or_default()
}

fn press(harness: &mut Harness<'_, Native>, pos: egui::Pos2, button: egui::PointerButton, pressed: bool) {
    harness.input_mut().events.push(egui::Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE });
    harness.step();
}

fn right_click(harness: &mut Harness<'_, Native>, pos: egui::Pos2) {
    harness.input_mut().events.push(egui::Event::PointerMoved(pos));
    harness.step();
    press(harness, pos, egui::PointerButton::Secondary, true);
    press(harness, pos, egui::PointerButton::Secondary, false);
    harness.run_steps(2);
}

/// Presses at `from`, moves to `to` in steps (Escape after the second step when `escape`), releases.
fn drag(harness: &mut Harness<'_, Native>, from: egui::Pos2, to: egui::Pos2, escape: bool) {
    harness.input_mut().events.push(egui::Event::PointerMoved(from));
    harness.step();
    press(harness, from, egui::PointerButton::Primary, true);
    for i in 1..=6 {
        let at = from + (to - from) * (i as f32 / 6.0);
        harness.input_mut().events.push(egui::Event::PointerMoved(at));
        harness.step();
        if escape && i == 2 {
            harness.input_mut().events.push(egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
    }
    press(harness, to, egui::PointerButton::Primary, false);
    harness.run_steps(2);
}

fn can_undo(harness: &Harness<'_, Native>) -> bool {
    harness.state().app.volume_curves().can_undo()
}

/// One point added by a click at 30 % of the song and 50 %.
fn add_point(harness: &mut Harness<'_, Native>, hard: &std::path::Path) -> VolumePoint {
    let at = lane_at(harness, "Hard", 0.3, 50.0);
    click_at(harness, at, 1);
    let points = curve(harness, hard);
    assert_eq!(points.len(), 1, "a click on the empty lane adds one point: {points:?}");
    assert!((48..=52).contains(&points[0].volume), "the volume comes from the click height: {points:?}");
    points[0]
}

fn point_pos(harness: &Harness<'_, Native>, version: &str, p: VolumePoint) -> egui::Pos2 {
    let rect = lane_rect(harness, version);
    let left = rect.left() + names_w(harness);
    let m = harness.state().overview.view.mapping(left, rect.right() - left, harness.state().app.duration_ms());
    let (top, bottom) = (rect.top() + 8.0, rect.bottom() - 8.0);
    egui::pos2(m.x_of(p.time_ms as f64), bottom - p.volume as f32 / 100.0 * (bottom - top))
}

/// The unfolded row's Volume button shows the lane under it; the lane follows the selection, and a
/// second click folds it.
#[test]
fn volume_button_shows_the_lane_under_the_selected_row() {
    let scratch = Scratch::new("vol-lane-toggle");
    let (mut harness, _) = open(&scratch, 4);
    let all = ["Hitsounds", "Hard", "Normal", "Easy"];
    assert!(all.iter().all(|v| harness.query_by_label(&format!("Vol lane: {v}")).is_none()), "every lane starts folded");
    assert!(harness.query_by_label("Vol: Hard").is_some() && harness.query_by_label("Vol: Easy").is_none(), "only the unfolded row has the button");
    let hard_row = row_rect(&harness, "Hard");
    unfold(&mut harness, "Hard");
    let lanes =
        |harness: &Harness<'_, Native>| -> Vec<&str> { all.into_iter().filter(|v| harness.query_by_label(&format!("Vol lane: {v}")).is_some()).collect() };
    assert_eq!(lanes(&harness), ["Hard"], "only Hard's lane shows");
    let row = row_rect(&harness, "Hard");
    assert!(row.height() >= hard_row.height() - 0.5, "the hits keep their height: {hard_row:?} then {row:?}");
    let lane = lane_rect(&harness, "Hard");
    assert!((lane.height() - crate::map_scene::layout::VOLUME_H).abs() < 0.5 && (lane.top() - row.bottom()).abs() < 0.5, "right under the row: {lane:?}");
    select(&mut harness, "Easy");
    assert_eq!(lanes(&harness), ["Easy"], "the lane goes with the selection");
    let at = harness.get_by_label("Vol: Easy").rect().center();
    click_at(&mut harness, at, 1);
    assert!(lanes(&harness).is_empty(), "a second click folds it again");
}

#[test]
fn click_adds_point_drag_moves_it_one_undo_step() {
    let scratch = Scratch::new("vol-lane-add-move");
    let (mut harness, hard) = open(&scratch, 4);
    let before = osu_bytes(&hard);
    let version = history_version(&harness);
    unfold(&mut harness, "Hard");
    let added = add_point(&mut harness, &hard);
    let from = point_pos(&harness, "Hard", added);
    let to = lane_at(&harness, "Hard", 0.7, 80.0);
    drag(&mut harness, from, to, false);
    let moved = curve(&harness, &hard);
    assert_eq!(moved.len(), 1, "the drag moves the point, it adds none: {moved:?}");
    assert!(moved[0].time_ms > added.time_ms && (78..=82).contains(&moved[0].volume), "moved later and louder: {moved:?}");
    let undo = harness.get_by_label("Undo volume change").rect().center();
    click_at(&mut harness, undo, 1);
    assert_eq!(curve(&harness, &hard), vec![added], "one Undo takes back the whole drag");
    click_at(&mut harness, undo, 1);
    assert!(curve(&harness, &hard).is_empty() && !can_undo(&harness), "the next Undo takes back the click");
    let redo = harness.get_by_label("Redo volume change").rect().center();
    click_at(&mut harness, redo, 1);
    assert_eq!(curve(&harness, &hard), vec![added]);
    // Ctrl+Z on the Overview reaches only the curves (plan P3-02b § 8.1 C1, P3-05 S6).
    harness.key_press_modifiers(CTRL, egui::Key::Z);
    harness.run_steps(2);
    assert!(curve(&harness, &hard).is_empty(), "Ctrl+Z undoes the curve on the Overview");
    assert_eq!(osu_bytes(&hard), before, "no .osu file changed");
    assert_eq!(history_version(&harness), version, "the document's undo history is unchanged");
}

#[test]
fn one_undo_for_all_lanes_reverts_the_last_edit_and_names_its_row() {
    let scratch = Scratch::new("vol-lane-one-undo");
    let (mut harness, hard) = open(&scratch, 4);
    let normal = hard.with_file_name("dawsu! - Journey (Tests) [Normal].osu");
    assert!(harness.query_by_label("Undo volume change").is_none(), "no curve Undo while every lane is folded");
    unfold(&mut harness, "Hard");
    let at = lane_at(&harness, "Hard", 0.3, 50.0);
    click_at(&mut harness, at, 1);
    unfold(&mut harness, "Normal");
    let at = lane_at(&harness, "Normal", 0.5, 70.0);
    click_at(&mut harness, at, 1);
    assert_eq!((curve(&harness, &hard).len(), curve(&harness, &normal).len()), (1, 1));
    // One pair for the whole Overview (get_by_label panics on two), naming the row it changes.
    assert_eq!(volume_lane::next_name(&harness.state().overview.vol, true), Some("Normal"), "Undo names Normal");
    let undo = harness.get_by_label("Undo volume change").rect().center();
    click_at(&mut harness, undo, 1);
    assert!(curve(&harness, &normal).is_empty(), "Undo reverts the last edit (Normal)");
    assert_eq!(curve(&harness, &hard).len(), 1, "and leaves Hard");
    assert_eq!(volume_lane::next_name(&harness.state().overview.vol, true), Some("Hard"), "the next Undo names Hard");
    assert_eq!(volume_lane::next_name(&harness.state().overview.vol, false), Some("Normal"), "Redo names Normal");
    let redo = harness.get_by_label("Redo volume change").rect().center();
    click_at(&mut harness, redo, 1);
    assert_eq!(curve(&harness, &normal).len(), 1, "Redo brings Normal's point back");
}

#[test]
fn shift_drag_keeps_the_time() {
    let scratch = Scratch::new("vol-lane-shift");
    let (mut harness, hard) = open(&scratch, 4);
    unfold(&mut harness, "Hard");
    let added = add_point(&mut harness, &hard);
    let from = point_pos(&harness, "Hard", added);
    let to = lane_at(&harness, "Hard", 0.7, 90.0);
    harness.input_mut().events.push(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    drag(&mut harness, from, to, false);
    harness.input_mut().events.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    harness.run_steps(1);
    let moved = curve(&harness, &hard);
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].time_ms, added.time_ms, "Shift keeps the time: {moved:?}");
    assert!((88..=92).contains(&moved[0].volume), "only the volume changes: {moved:?}");
}

#[test]
fn right_click_removes_point() {
    let scratch = Scratch::new("vol-lane-remove");
    let (mut harness, hard) = open(&scratch, 4);
    unfold(&mut harness, "Hard");
    let added = add_point(&mut harness, &hard);
    let empty = lane_at(&harness, "Hard", 0.8, 50.0);
    right_click(&mut harness, empty);
    assert_eq!(curve(&harness, &hard), vec![added], "a right-click away from a point removes nothing");
    let at = point_pos(&harness, "Hard", added);
    right_click(&mut harness, at);
    assert!(curve(&harness, &hard).is_empty(), "a right-click on the point removes it");
    assert_eq!(harness.state().overview.screen, Screen::Overview);
}

#[test]
fn a_right_drag_leaves_the_point() {
    let scratch = Scratch::new("vol-lane-right-drag");
    let (mut harness, hard) = open(&scratch, 4);
    unfold(&mut harness, "Hard");
    let added = add_point(&mut harness, &hard);
    let from = point_pos(&harness, "Hard", added);
    let to = lane_at(&harness, "Hard", 0.7, 80.0);
    harness.input_mut().events.push(egui::Event::PointerMoved(from));
    harness.step();
    press(&mut harness, from, egui::PointerButton::Secondary, true);
    for at in [from + (to - from) * 0.5, to] {
        harness.input_mut().events.push(egui::Event::PointerMoved(at));
        harness.step();
    }
    press(&mut harness, to, egui::PointerButton::Secondary, false);
    harness.run_steps(2);
    assert_eq!(curve(&harness, &hard), vec![added], "a right-drag moves nothing");
}

#[test]
fn double_click_toggles_ramp_step() {
    let scratch = Scratch::new("vol-lane-toggle-kind");
    let (mut harness, hard) = open(&scratch, 4);
    unfold(&mut harness, "Hard");
    let added = add_point(&mut harness, &hard);
    assert_eq!(added.curve, CurveKind::Step, "a new point holds its volume");
    let at = point_pos(&harness, "Hard", added);
    // Straight after the click that added it, as a mapper does.
    click_at(&mut harness, at, 2);
    let points = curve(&harness, &hard);
    assert_eq!(points.len(), 1, "a double-click on a point adds none: {points:?}");
    assert_eq!(points[0].curve, CurveKind::Linear, "a double-click switches it to Ramp");
    click_at(&mut harness, at, 2);
    assert_eq!(curve(&harness, &hard)[0].curve, CurveKind::Step, "and back to Step");
    assert_eq!(harness.state().overview.screen, Screen::Overview, "the double-click opened nothing");
    // Two quick clicks on two empty spots add two points (no switch).
    let (a, b) = (lane_at(&harness, "Hard", 0.6, 40.0), lane_at(&harness, "Hard", 0.85, 70.0));
    click_at(&mut harness, a, 1);
    click_at(&mut harness, b, 1);
    // The second click is egui's double-click; on an empty spot it still adds.
    assert!(curve(&harness, &hard).iter().any(|p| (68..=72).contains(&p.volume)), "the second fast click adds a point: {:?}", curve(&harness, &hard));
}

#[test]
fn pinned_hitsound_row_lane_adds_and_moves() {
    let scratch = Scratch::new("vol-lane-pinned");
    let (mut harness, hard) = open(&scratch, 4);
    let hs = hard.with_file_name("dawsu! - Journey (Tests) [Hitsounds].osu");
    unfold(&mut harness, "Hitsounds");
    let at = lane_at(&harness, "Hitsounds", 0.3, 50.0);
    click_at(&mut harness, at, 1);
    let added = curve(&harness, &hs);
    assert_eq!(added.len(), 1, "the pinned row's lane adds a point");
    let from = point_pos(&harness, "Hitsounds", added[0]);
    let to = lane_at(&harness, "Hitsounds", 0.6, 80.0);
    drag(&mut harness, from, to, false);
    let moved = curve(&harness, &hs);
    assert!(moved.len() == 1 && moved[0].time_ms > added[0].time_ms, "and moves it: {moved:?}");
}

#[test]
fn escape_cancels_drag() {
    let scratch = Scratch::new("vol-lane-escape");
    let (mut harness, hard) = open(&scratch, 4);
    unfold(&mut harness, "Hard");
    let added = add_point(&mut harness, &hard);
    let from = point_pos(&harness, "Hard", added);
    let to = lane_at(&harness, "Hard", 0.7, 90.0);
    drag(&mut harness, from, to, true);
    assert_eq!(curve(&harness, &hard), vec![added], "Escape during the drag leaves the point");
    harness.state_mut().app.volume_curve_undo();
    assert!(!can_undo(&harness), "the cancelled drag made no undo step");
    assert!(harness.state().overview.vol.drag.is_none());
}

#[test]
fn lane_hidden_for_taiko_row() {
    let scratch = Scratch::new("vol-lane-taiko");
    let (mut harness, _) = open(&scratch, 5);
    assert!(harness.query_by_label("Overview: Taiko").is_some(), "the taiko row is listed");
    assert!(harness.query_by_label("Vol: Hard").is_some(), "an osu!standard row has a Volume button");
    unfold(&mut harness, "Hard");
    select(&mut harness, "Taiko");
    assert!(harness.query_by_label("Vol: Taiko").is_none() && harness.query_by_label("Vol lane: Taiko").is_none(), "a taiko row has no button and no lane");
    let taiko = harness.state().app.mapset_overview().rows.iter().find(|r| r.version == "Taiko").unwrap().clone();
    assert!(!volume_lane::supported(&taiko));
    let n = harness.state().app.volume_curves().curves().len();
    assert!(
        !harness
            .state_mut()
            .app
            .volume_curve_edit(&taiko.path, dawsu_hitsounding::volume_group::CurveEdit::Add { time_ms: 1000, volume: 50, curve: CurveKind::Linear })
    );
    assert_eq!(harness.state().app.volume_curves().curves().len(), n);
}

/// A lane on its own, with curves in the given state; records what it asks.
fn lane_alone(diff: DiffSummary, curves: VolumeCurvesState) -> Harness<'static, (LaneState, Vec<Act>)> {
    let mut lanes = LaneState::default();
    lanes.on = true;
    Harness::builder().with_size(egui::vec2(1000.0, 200.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui_state(
        move |ui, (lanes, acts): &mut (LaneState, Vec<Act>)| {
            let rect = egui::Rect::from_min_size(ui.max_rect().min, egui::vec2(900.0, 84.0));
            let mapping = crate::overview_screen::view::View::default().mapping(rect.left() + ALONE_NAMES_W, rect.width() - ALONE_NAMES_W, 10_000.0);
            let place = volume_lane::Place { rect, names_w: ALONE_NAMES_W, mapping, hits: &[], main: None };
            acts.extend(volume_lane::show(ui, &curves, lanes, &diff, &place, &|ms, _| ms));
        },
        (lanes, Vec::new()),
    )
}

const ALONE_NAMES_W: f32 = 340.0;

fn painted_text(harness: &Harness<'_, (LaneState, Vec<Act>)>) -> Vec<String> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn lane_shows_loading_until_curves_load() {
    let scratch = Scratch::new("vol-lane-loading");
    let (mut harness, hard) = open(&scratch, 4);
    let diff = harness.state().app.mapset_overview().rows.iter().find(|r| r.path == hard).unwrap().clone();
    // Curves not loaded yet: the lane says so and takes no gesture.
    let mut alone = lane_alone(diff, VolumeCurvesState::default());
    alone.run_steps(2);
    assert!(painted_text(&alone).iter().any(|t| t == "Loading volume curves…"), "{:?}", painted_text(&alone));
    let rect = alone.get_by_label("Vol lane: Hard").rect();
    let at = egui::pos2(rect.left() + ALONE_NAMES_W + 200.0, rect.center().y);
    alone.input_mut().events.push(egui::Event::PointerMoved(at));
    alone.step();
    for pressed in [true, false] {
        alone.input_mut().events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        alone.step();
    }
    assert!(alone.state().1.is_empty(), "no edit while loading");
    // In the app the note goes once the curves load.
    unfold(&mut harness, "Hard");
    assert_eq!(harness.state().app.volume_curves().load_state(), CurveLoad::Ready);
    harness.run_steps(1);
    let texts: Vec<String> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect();
    assert!(!texts.iter().any(|t| t == "Loading volume curves…"), "the note is gone once loaded");
}

#[test]
fn lane_clamps_input_to_6() {
    let scratch = Scratch::new("vol-lane-clamp");
    let (mut harness, hard) = open(&scratch, 4);
    unfold(&mut harness, "Hard");
    let rect = lane_rect(&harness, "Hard");
    let bottom = egui::pos2(lane_at(&harness, "Hard", 0.3, 0.0).x, rect.bottom() - 1.0);
    click_at(&mut harness, bottom, 1);
    let points = curve(&harness, &hard);
    assert_eq!(points.iter().map(|p| p.volume).collect::<Vec<_>>(), vec![6], "the lane's bottom adds 6 %, never 5");
    let from = point_pos(&harness, "Hard", points[0]);
    let to = egui::pos2(lane_at(&harness, "Hard", 0.3, 0.0).x, rect.top() - 30.0);
    drag(&mut harness, from, to, false);
    assert_eq!(curve(&harness, &hard)[0].volume, 100, "dragged above the lane: 100 %");
    let from = point_pos(&harness, "Hard", curve(&harness, &hard)[0]);
    let to = egui::pos2(from.x, rect.bottom() + 60.0);
    drag(&mut harness, from, to, false);
    assert_eq!(curve(&harness, &hard)[0].volume, 6, "dragged below the lane: 6 %");
}

#[test]
fn lane_click_does_not_seek_or_open() {
    let scratch = Scratch::new("vol-lane-no-seek");
    let (mut harness, hard) = open(&scratch, 4);
    let before = osu_bytes(&hard);
    let version = history_version(&harness);
    unfold(&mut harness, "Hard");
    let position = harness.state().app.visual_position_ms();
    let selected = harness.state().overview.selected.clone();
    let doc = harness.state().app.document().map(|d| d.path.clone());
    for fraction in [0.2, 0.6] {
        let at = lane_at(&harness, "Hard", fraction, 70.0);
        click_at(&mut harness, at, 1);
        let at = lane_at(&harness, "Hard", fraction + 0.1, 30.0);
        click_at(&mut harness, at, 2);
    }
    harness.run_steps(5);
    assert!(!curve(&harness, &hard).is_empty(), "the clicks reached the lane");
    assert_eq!(harness.state().app.visual_position_ms(), position, "no seek");
    assert_eq!(harness.state().overview.screen, Screen::Overview, "no open");
    assert!(harness.state().overview.pending.is_none() && !harness.state().app.has_pending_open(), "no open under way");
    assert_eq!(harness.state().app.document().map(|d| d.path.clone()), doc);
    assert_eq!(harness.state().overview.selected, selected, "the row selection is unchanged");
    assert_eq!(osu_bytes(&hard), before, "no .osu file changed");
    assert_eq!(history_version(&harness), version);
}

/// `volume-curves-*.json` under the harness's data folder.
fn curves_file(scratch: &Scratch) -> Option<PathBuf> {
    fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                walk(&path, out);
            } else if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("volume-curves-")) {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(&scratch.path("data"), &mut out);
    out.into_iter().next()
}

#[test]
fn read_only_curves_refuse_gestures() {
    let scratch = Scratch::new("vol-lane-read-only");
    let (mut harness, hard) = open(&scratch, 4);
    unfold(&mut harness, "Hard");
    add_point(&mut harness, &hard);
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.volume_curves().is_dirty() && !n.app.volume_curves().is_writing());
    drop(harness);
    let file = curves_file(&scratch).expect("the curves file was written");
    let newer = br#"{ "version": 2, "curves": {} }"#;
    fs::write(&file, newer).unwrap();
    // A fresh start on the same data: the newer file makes the curves read-only.
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, hard.clone());
    step_until(&mut harness, Duration::from_secs(10), |n| n.app.mapset_overview().rows.len() == 4 && !n.app.mapset_overview_in_flight());
    harness.run_steps(3);
    unfold(&mut harness, "Hard");
    assert_eq!(harness.state().app.volume_curves().load_state(), CurveLoad::ReadOnly);
    let at = lane_at(&harness, "Hard", 0.4, 60.0);
    click_at(&mut harness, at, 1);
    right_click(&mut harness, at);
    click_at(&mut harness, at, 2);
    assert!(curve(&harness, &hard).is_empty(), "no gesture edits read-only curves");
    let texts: Vec<String> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t.starts_with("Read-only: Volume curves were saved by a newer dawsu!")), "the status shows: {texts:?}");
    assert!(harness.get_by_label("Undo volume change").accesskit_node().is_disabled(), "Undo is off");
    harness.run_steps(5);
    assert_eq!(fs::read(&file).unwrap(), newer, "the newer file is never overwritten");
}

#[test]
fn status_note_never_covers_points() {
    let scratch = Scratch::new("vol-lane-status-note");
    let (mut harness, hard) = open(&scratch, 4);
    unfold(&mut harness, "Hard");
    add_point(&mut harness, &hard);
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.volume_curves().is_dirty() && !n.app.volume_curves().is_writing());
    drop(harness);
    let file = curves_file(&scratch).expect("the curves file was written");
    fs::write(&file, b"not json").unwrap();
    // A fresh start: the unreadable file is kept aside and the lane stays editable with a status.
    let mut harness = build_harness(&scratch);
    open_copied_map_to_overview(&mut harness, hard.clone());
    step_until(&mut harness, Duration::from_secs(10), |n| n.app.mapset_overview().rows.len() == 4 && !n.app.mapset_overview_in_flight());
    harness.run_steps(3);
    unfold(&mut harness, "Hard");
    assert_eq!(harness.state().app.volume_curves().load_state(), CurveLoad::Ready);
    assert!(harness.state().app.volume_curves().status().is_some(), "a status is set");
    // A loud point at the lane's far left, where a note in the time area would sit.
    let at = lane_at(&harness, "Hard", 0.02, 90.0);
    click_at(&mut harness, at, 1);
    let points = curve(&harness, &hard);
    assert_eq!(points.len(), 1, "{points:?}");
    let dot = point_pos(&harness, "Hard", points[0]);
    harness.run_steps(1);
    let area_left = lane_rect(&harness, "Hard").left() + names_w(&harness);
    let shapes = harness.output().shapes.clone();
    let circle = shapes.iter().rposition(|c| matches!(&c.shape, egui::Shape::Circle(s) if s.center.distance(dot) < 1.5)).expect("the point is painted");
    for c in &shapes[circle + 1..] {
        let covers = c.clip_rect.contains(dot) && c.shape.visual_bounding_rect().contains(dot);
        assert!(!covers || matches!(c.shape, egui::Shape::LineSegment { .. } | egui::Shape::Path(_)), "nothing is painted over the point: {:?}", c.shape);
    }
    let note = shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Text(t) if t.galley.text().starts_with("Volume curves file was unreadable") => Some(t.pos),
        _ => None,
    });
    assert!(note.is_some_and(|pos| pos.x < area_left), "the status sits in the header column: {note:?}");
    // And the point where the note used to be still drags.
    let to = lane_at(&harness, "Hard", 0.3, 40.0);
    drag(&mut harness, dot, to, false);
    let moved = curve(&harness, &hard);
    assert!(moved.len() == 1 && moved[0].time_ms > points[0].time_ms && (38..=42).contains(&moved[0].volume), "the point drags: {moved:?}");
}

// P3-05 S7: the Group header and the "Write volume curves…" button.

fn row_path(harness: &Harness<'_, Native>, version: &str) -> PathBuf {
    harness.state().app.mapset_overview().rows.iter().find(|r| r.version == version).map(|r| r.path.clone()).expect("the row exists")
}

fn group(harness: &Harness<'_, Native>) -> Option<GroupMode> {
    harness.state().app.volume_curves().group()
}

fn click_label(harness: &mut Harness<'_, Native>, label: &str) {
    harness.get_by_label(label).click();
    harness.run_steps(2);
}

/// Holds the pointer still over `label` long enough for its tooltip.
fn hover_label(harness: &mut Harness<'_, Native>, label: &str) {
    let at = harness.get_by_label(label).rect().center();
    harness.input_mut().events.push(egui::Event::PointerMoved(at));
    harness.run_steps(60);
}

fn write_disabled(harness: &Harness<'_, Native>) -> bool {
    harness.get_by_label(volume_header::WRITE).accesskit_node().is_disabled()
}

#[test]
fn group_absolute_edit_shows_on_every_row() {
    let scratch = Scratch::new("vol-group-absolute");
    let (mut harness, hard) = open(&scratch, 4);
    assert!(harness.query_by_label("Group").is_none(), "Group shows only while a Vol lane is open");
    unfold(&mut harness, "Hard");
    assert!(harness.query_by_label("Absolute").is_none(), "the switch shows only while Group is on");
    click_label(&mut harness, "Group");
    assert_eq!(group(&harness), Some(volume_header::GROUP_START), "Group turns on in Relative");
    click_label(&mut harness, "Absolute");
    assert_eq!(group(&harness), Some(GroupMode::Absolute));
    click_label(&mut harness, "Relative");
    assert_eq!(group(&harness), Some(GroupMode::Relative), "the switch goes back to Relative");
    click_label(&mut harness, "Absolute");
    assert_eq!(group(&harness), Some(GroupMode::Absolute));
    let added = add_point(&mut harness, &hard);
    for v in ["Hitsounds", "Normal", "Easy"] {
        assert_eq!(curve(&harness, &row_path(&harness, v)), vec![added], "Absolute copies Hard's curve to {v}");
    }
    // The copied point shows in another row's lane.
    unfold(&mut harness, "Easy");
    let dot = point_pos(&harness, "Easy", added);
    harness.run_steps(1);
    let painted = harness.output().shapes.iter().any(|c| matches!(&c.shape, egui::Shape::Circle(s) if s.center.distance(dot) < 1.5));
    assert!(painted, "Easy's lane draws the copied point");
    // One undo brings every row's old (empty) curve back.
    click_label(&mut harness, "Undo volume change");
    for v in ["Hitsounds", "Hard", "Normal", "Easy"] {
        assert!(curve(&harness, &row_path(&harness, v)).is_empty(), "undo clears {v} again");
    }
    click_label(&mut harness, "Group");
    assert_eq!(group(&harness), None, "the button turns Group off");
}

#[test]
fn group_relative_edit_keeps_row_offsets() {
    let scratch = Scratch::new("vol-group-relative");
    let (mut harness, hard) = open(&scratch, 4);
    let easy = row_path(&harness, "Easy");
    // Group off: each click changes only its own row.
    unfold(&mut harness, "Easy");
    let at = lane_at(&harness, "Easy", 0.3, 40.0);
    click_at(&mut harness, at, 1);
    unfold(&mut harness, "Hard");
    let at = lane_at(&harness, "Hard", 0.3, 80.0);
    click_at(&mut harness, at, 1);
    let (h0, e0) = (curve(&harness, &hard), curve(&harness, &easy));
    assert!(h0.len() == 1 && e0.len() == 1 && h0[0].time_ms == e0[0].time_ms, "one point each at the same time: {h0:?} {e0:?}");
    click_label(&mut harness, "Group");
    assert_eq!(group(&harness), Some(GroupMode::Relative));
    // Lower Hard's point at its own time.
    let from = point_pos(&harness, "Hard", h0[0]);
    let to = egui::pos2(from.x, point_pos(&harness, "Hard", VolumePoint { volume: 40, ..h0[0] }).y);
    drag(&mut harness, from, to, false);
    let (h1, e1) = (curve(&harness, &hard), curve(&harness, &easy));
    assert!(h1.len() == 1 && e1.len() == 1 && h1[0].volume < h0[0].volume, "Hard got quieter: {h1:?} {e1:?}");
    let expected = (f64::from(e0[0].volume) * f64::from(h1[0].volume) / f64::from(h0[0].volume)).round();
    assert!((f64::from(e1[0].volume) - expected).abs() <= 1.0, "Easy moves by the same ratio: {e0:?} -> {e1:?}, Hard {h0:?} -> {h1:?}");
    let db = |a: u32, b: u32| 20.0 * (f64::from(a) / f64::from(b)).log10();
    assert!((db(e1[0].volume, h1[0].volume) - db(e0[0].volume, h0[0].volume)).abs() < 0.5, "the dB offset between the rows stays: {e1:?} {h1:?}");
    for v in ["Hitsounds", "Normal"] {
        assert!(curve(&harness, &row_path(&harness, v)).is_empty(), "{v} has no points, so it stays as it is");
    }
}

#[test]
fn write_volume_curves_opens_change_review() {
    let scratch = Scratch::new("vol-write-review");
    let (mut harness, hard) = open(&scratch, 4);
    let before = osu_bytes(&hard);
    unfold(&mut harness, "Hard");
    for fraction in [0.02, 0.98] {
        let at = lane_at(&harness, "Hard", fraction, 20.0);
        click_at(&mut harness, at, 1);
    }
    assert_eq!(curve(&harness, &hard).len(), 2);
    assert!(!write_disabled(&harness), "a curve with points enables the Write");
    click_label(&mut harness, volume_header::WRITE);
    step_until(&mut harness, Duration::from_secs(10), |n| n.app.output_review().is_some() || n.app.error().is_some());
    harness.run_steps(2);
    let error = harness.state().app.error().map(str::to_string);
    assert!(harness.state().app.output_review().is_some(), "the Write opens the change review: {error:?}");
    assert!(harness.query_by_label("Write volume curves").is_some(), "the review is drawn on the Overview");
    assert!(harness.query_by_label_contains(ONE_WAY).is_some(), "the review says a Write is one-way");
    assert_eq!(harness.state().overview.screen, Screen::Overview, "the Overview stays");
    assert_eq!(osu_bytes(&hard), before, "nothing is written before the review is applied");
}

#[test]
fn write_button_disabled_when_no_curve() {
    let scratch = Scratch::new("vol-write-disabled");
    let (mut harness, hard) = open(&scratch, 4);
    assert!(harness.query_by_label(volume_header::WRITE).is_some(), "the Write button shows with every lane folded");
    assert!(write_disabled(&harness), "no curve: the Write is disabled");
    unfold(&mut harness, "Hard");
    assert!(write_disabled(&harness), "still no curve");
    hover_label(&mut harness, volume_header::WRITE);
    assert!(harness.query_by_label_contains("A Write is one-way").is_some(), "the disabled button's tooltip says a Write is one-way");
    let node = harness.get_by_label_contains(volume_header::POINT_FIRST);
    let tip = node.accesskit_node().label().or_else(|| node.accesskit_node().value()).unwrap_or_default().to_string();
    assert!(
        tip.starts_with(volume_header::POINT_FIRST) && tip.contains("A Write is one-way"),
        "the tooltip says why first, then that a Write is one-way: {tip:?}"
    );
    let added = add_point(&mut harness, &hard);
    assert!(!write_disabled(&harness), "a point enables the Write");
    let at = point_pos(&harness, "Hard", added);
    right_click(&mut harness, at);
    assert!(curve(&harness, &hard).is_empty(), "the curve is cleared");
    assert!(write_disabled(&harness), "a cleared curve disables the Write again");
}

/// R-P3-05-S7 review: the Write's reason order is busy, then loading, then no point, and an
/// already selected Absolute or Relative sends no second change.
#[test]
fn write_reasons_come_in_order_and_a_selected_mode_click_changes_nothing() {
    let scratch = Scratch::new("vol-write-reasons");
    let (mut harness, hard) = open(&scratch, 4);
    unfold(&mut harness, "Hard");
    assert_eq!(volume_header::write_blocked(&harness.state().app), Some(volume_header::POINT_FIRST));
    harness.state_mut().app.set_busy_for_test(true);
    assert_eq!(volume_header::write_blocked(&harness.state().app), Some(volume_header::BUSY_FIRST), "busy comes before no point");
    harness.state_mut().app.set_busy_for_test(false);
    add_point(&mut harness, &hard);
    assert_eq!(volume_header::write_blocked(&harness.state().app), None, "a point enables the Write");
    click_label(&mut harness, "Group");
    click_label(&mut harness, "Absolute");
    assert_eq!(group(&harness), Some(GroupMode::Absolute));
    click_label(&mut harness, "Absolute");
    assert_eq!(group(&harness), Some(GroupMode::Absolute), "a click on the selected mode keeps it");
}

#[test]
fn g_still_zooms_out() {
    let scratch = Scratch::new("vol-group-g");
    let (mut harness, _) = open(&scratch, 4);
    unfold(&mut harness, "Hard");
    click_label(&mut harness, "Group");
    assert_eq!(group(&harness), Some(GroupMode::Relative));
    harness.key_press(egui::Key::H);
    harness.run_steps(2);
    let zoomed_in = harness.state().overview.view.zoom;
    harness.key_press(egui::Key::G);
    harness.run_steps(2);
    assert!(harness.state().overview.view.zoom < zoomed_in, "G zooms the Overview out");
    assert_eq!(group(&harness), Some(GroupMode::Relative), "G leaves Group editing alone");
    // The bindable command has no default key and toggles the same way as the button.
    assert!(harness.state().app.keymap().keys_of("toggleGroupEditing").is_empty(), "no default key");
    harness.state_mut().app.command("toggleGroupEditing");
    assert_eq!(group(&harness), None);
    harness.state_mut().app.command("toggleGroupEditing");
    assert_eq!(group(&harness), Some(volume_header::GROUP_START));
}

#[test]
fn bound_group_key_toggles_group_on_the_overview() {
    use dawsu_editor::keys::{Key, KeyCombination, Mods};
    let scratch = Scratch::new("vol-group-bound-key");
    let (mut harness, _) = open(&scratch, 4);
    let ctrl_alt = egui::Modifiers::CTRL | egui::Modifiers::ALT;
    harness.key_press_modifiers(ctrl_alt, egui::Key::K);
    harness.run_steps(2);
    assert_eq!(group(&harness), None, "an unbound key leaves Group off");
    // A user binds a key to the command (it has no default key).
    harness.state_mut().app.keymap_mut().change("toggleGroupEditing", &[KeyCombination::new(Key::K, Mods::CTRL.union(Mods::ALT))]);
    harness.key_press_modifiers(ctrl_alt, egui::Key::K);
    harness.run_steps(2);
    assert_eq!(group(&harness), Some(volume_header::GROUP_START), "the bound key reaches the command on the Overview");
    harness.key_press_modifiers(ctrl_alt, egui::Key::K);
    harness.run_steps(2);
    assert_eq!(group(&harness), None, "the bound key turns Group off again");
    assert_eq!(harness.state().overview.screen, Screen::Overview, "the Overview stays");
}

/// In a small window no volume control covers another one or leaves its place.
#[test]
fn volume_controls_fit_a_cramped_window() {
    let scratch = Scratch::new("vol-header-cramped");
    let (mut harness, _) = open_at(&scratch, 4, CRAMPED_SIZE);
    unfold(&mut harness, "Hard");
    click_label(&mut harness, "Group");
    harness.run_steps(2);
    let lane = lane_rect(&harness, "Hard");
    let names = egui::Rect::from_min_max(lane.min, egui::pos2(lane.left() + names_w(&harness), lane.bottom()));
    let of = |label: &str| harness.get_by_label(label).rect();
    let controls = ["Undo volume change", "Redo volume change", "Group", "Relative", "Absolute"].map(of);
    for (i, a) in controls.iter().enumerate() {
        assert!(names.contains_rect(*a), "{a:?} in the names column {names:?}");
        assert!(controls[i + 1..].iter().all(|b| !a.shrink(0.5).intersects(b.shrink(0.5))), "{a:?} covers another control: {controls:?}");
    }
    assert_label_in_viewport(&harness, volume_header::WRITE, "Write volume curves at 1024x640");
    // The lane still takes a point.
    let hard = row_path(&harness, "Hard");
    let at = lane_at(&harness, "Hard", 0.5, 50.0);
    click_at(&mut harness, at, 1);
    assert_eq!(curve(&harness, &hard).len(), 1, "a click in the lane adds a point");
}

/// Drawing a volume curve changes the colors and heights of the hits at once, and no `.osu` file.
#[test]
fn drawing_volume_previews_on_the_hits_without_touching_a_file() {
    let scratch = Scratch::new("vol-preview");
    let (mut harness, hard) = open(&scratch, 4);
    let before = osu_bytes(&hard);
    unfold(&mut harness, "Hitsounds");
    let colors = |harness: &Harness<'_, Native>| -> Vec<egui::Color32> {
        let row = row_rect(harness, "Hitsounds");
        let bands = crate::overview_screen::LEGEND.map(|(v, ..)| crate::timeline::overview_colour(v));
        let meshes = harness.output().shapes.iter().filter_map(|c| match &c.shape {
            egui::Shape::Mesh(mesh) if row.contains(mesh.calc_bounds().center()) => Some(mesh.clone()),
            _ => None,
        });
        meshes.flat_map(|m| m.vertices.chunks(4).map(|v| v[0].color).filter(|c| bands.contains(c)).collect::<Vec<_>>()).collect()
    };
    let loud = crate::timeline::overview_colour(80);
    let soft = crate::timeline::overview_colour(20);
    assert!(colors(&harness).contains(&loud) && !colors(&harness).contains(&soft), "the hits play loud: {:?}", colors(&harness));
    for fraction in [0.02, 0.98] {
        let at = lane_at(&harness, "Hitsounds", fraction, 20.0);
        click_at(&mut harness, at, 1);
    }
    harness.run_steps(1);
    assert!(!colors(&harness).is_empty() && colors(&harness).iter().all(|c| *c == soft), "every hit under the curve looks soft: {:?}", colors(&harness));
    assert_eq!(osu_bytes(&hard), before, "drawing changes no .osu file");
    // With the lane folded the hits show what the files have.
    let at = harness.get_by_label("Vol: Hitsounds").rect().center();
    click_at(&mut harness, at, 1);
    assert!(colors(&harness).contains(&loud), "the files' own volumes again");
}

/// Down folds the row away while one of its points is dragged: the drag ends with the button.
#[test]
fn a_drag_ends_when_its_row_folds_away() {
    let scratch = Scratch::new("vol-drag-row-folds");
    let (mut harness, _) = open(&scratch, 4);
    unfold(&mut harness, "Hitsounds");
    let at = lane_at(&harness, "Hitsounds", 0.5, 50.0);
    click_at(&mut harness, at, 1);
    let to = at + egui::vec2(60.0, -10.0);
    press(&mut harness, at, egui::PointerButton::Primary, true);
    harness.input_mut().events.push(egui::Event::PointerMoved(to));
    harness.step();
    assert!(harness.state().overview.vol.drag.is_some(), "the point moves with the pointer");
    harness.key_press(egui::Key::ArrowDown);
    harness.run_steps(3);
    press(&mut harness, to, egui::PointerButton::Primary, false);
    harness.run_steps(2);
    assert!(harness.state().overview.vol.drag.is_none(), "nothing is dragged any more");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(harness.state().start.home, "Esc goes to the songs again");
}

#[test]
fn group_button_stays_under_the_pointer() {
    for (name, size) in [("vol-group-still-wide", DEFAULT_SIZE), ("vol-group-still-cramped", CRAMPED_SIZE)] {
        let scratch = Scratch::new(name);
        let (mut harness, _) = open_at(&scratch, 4, size);
        unfold(&mut harness, "Hard");
        harness.run_steps(2);
        let before = harness.get_by_label("Group").rect();
        click_label(&mut harness, "Group");
        harness.run_steps(2);
        assert_eq!(group(&harness), Some(volume_header::GROUP_START));
        let on = harness.get_by_label("Group").rect();
        assert_eq!(on, before, "{size:?}: turning Group on leaves the Group button in place");
        click_label(&mut harness, "Group");
        harness.run_steps(2);
        assert_eq!(group(&harness), None);
        assert_eq!(harness.get_by_label("Group").rect(), before, "{size:?}: turning Group off leaves it in place too");
        assert!(harness.query_by_label("Absolute").is_none(), "{size:?}: the switch hides while Group is off");
    }
}
