//! P3-05 S6: the `Vol` lane under Overview rows (draw, move, delete and switch curve points by
//! hand; one undo step per gesture; 6-100 %; no `.osu` change; no seek or open).

use super::overview_screen::{click_at, four_diff_mapset, history_version, osu_bytes, row_rect};
use super::*;
use crate::overview_screen::Screen;
use crate::overview_screen::volume_lane::{self, Act, LaneState};
use dawsu_application::mapset_overview::DiffSummary;
use dawsu_application::mapset_overview::volume_curves::{CurveLoad, VolumeCurvesState};
use dawsu_hitsounding::volume_envelope::{CurveKind, VolumePoint};

/// The 4-difficulty mapset on the Overview with all rows read; returns the `[Hard]` path as
/// the documents and rows hold it.
fn open(scratch: &Scratch, rows: usize) -> (Harness<'static, Native>, PathBuf) {
    let (_, hard) = four_diff_mapset(scratch);
    if rows == 5 {
        let text = fs::read_to_string(&hard).unwrap().replace("Mode: 0", "Mode: 1").replace("Version:Hard", "Version:Taiko");
        fs::write(hard.with_file_name("dawsu! - Journey (Tests) [Taiko].osu"), text).unwrap();
    }
    let mut harness = build_harness(scratch);
    open_copied_map_to_overview(&mut harness, hard.clone());
    step_until(&mut harness, Duration::from_secs(10), |n| n.app.mapset_overview().rows.len() == rows && !n.app.mapset_overview_in_flight());
    harness.run_steps(3);
    (harness, fs::canonicalize(&hard).unwrap())
}

/// Unfolds `version`'s lane and waits until its curves are loaded (or read-only).
fn unfold(harness: &mut Harness<'_, Native>, version: &str) {
    let at = harness.get_by_label(&format!("Vol: {version}")).rect().center();
    click_at(harness, at, 1);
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
    let left = rect.left() + crate::overview_screen::HEADER_W;
    let (top, bottom) = (rect.top() + 5.0, rect.bottom() - 5.0);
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
            harness.input_mut().events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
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
    let left = rect.left() + crate::overview_screen::HEADER_W;
    let m = harness.state().overview.view.mapping(left, rect.right() - left, harness.state().app.duration_ms());
    let (top, bottom) = (rect.top() + 5.0, rect.bottom() - 5.0);
    egui::pos2(m.x_of(p.time_ms as f64), bottom - p.volume as f32 / 100.0 * (bottom - top))
}

#[test]
fn vol_toggle_unfolds_lane_for_that_row_only() {
    let scratch = Scratch::new("vol-lane-toggle");
    let (mut harness, _) = open(&scratch, 4);
    for v in ["Hitsounds", "Hard", "Normal", "Easy"] {
        assert!(harness.query_by_label(&format!("Vol: {v}")).is_some(), "{v} has a Vol toggle");
        assert!(harness.query_by_label(&format!("Vol lane: {v}")).is_none(), "{v} starts folded");
    }
    let hard_row = row_rect(&harness, "Hard");
    unfold(&mut harness, "Hard");
    for v in ["Hitsounds", "Normal", "Easy"] {
        assert!(harness.query_by_label(&format!("Vol lane: {v}")).is_none(), "only Hard unfolds, not {v}");
    }
    assert_eq!(row_rect(&harness, "Hard"), hard_row, "the row itself is unchanged");
    let lane = lane_rect(&harness, "Hard");
    assert!((lane.height() - volume_lane::LANE_H).abs() < 0.5 && lane.top() >= hard_row.bottom(), "a 48 px lane under the row");
    let at = harness.get_by_label("Vol: Hard").rect().center();
    click_at(&mut harness, at, 1);
    assert!(harness.query_by_label("Vol lane: Hard").is_none(), "the toggle folds it again");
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
    unfold(&mut harness, "Normal");
    let at = lane_at(&harness, "Hard", 0.3, 50.0);
    click_at(&mut harness, at, 1);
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
fn double_click_toggles_ramp_step() {
    let scratch = Scratch::new("vol-lane-toggle-kind");
    let (mut harness, hard) = open(&scratch, 4);
    unfold(&mut harness, "Hard");
    let added = add_point(&mut harness, &hard);
    assert_eq!(added.curve, CurveKind::Linear, "a new point is a Ramp");
    let at = point_pos(&harness, "Hard", added);
    // Straight after the click that added it, as a mapper does.
    click_at(&mut harness, at, 2);
    let points = curve(&harness, &hard);
    assert_eq!(points.len(), 1, "a double-click on a point adds none: {points:?}");
    assert_eq!(points[0].curve, CurveKind::Step, "a double-click switches it to Step");
    click_at(&mut harness, at, 2);
    assert_eq!(curve(&harness, &hard)[0].curve, CurveKind::Linear, "and back to Ramp");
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
    assert!(harness.query_by_label("Vol: Taiko").is_none(), "no Vol toggle on a taiko row");
    assert!(harness.query_by_label("Vol: Hard").is_some(), "osu!standard rows keep theirs");
    let taiko = harness.state().app.mapset_overview().rows.iter().find(|r| r.version == "Taiko").unwrap().clone();
    assert!(!volume_lane::supported(&taiko));
    let n = harness.state().app.volume_curves().curves().len();
    assert!(!harness.state_mut().app.volume_curve_edit(&taiko.path, dawsu_hitsounding::volume_group::CurveEdit::Add { time_ms: 1000, volume: 50, curve: CurveKind::Linear }));
    assert_eq!(harness.state().app.volume_curves().curves().len(), n);
}

/// A lane on its own, with curves in the given state; records what it asks.
fn lane_alone(diff: DiffSummary, curves: VolumeCurvesState) -> Harness<'static, (LaneState, Vec<Act>)> {
    let mut lanes = LaneState::default();
    lanes.open.insert(diff.path.clone());
    Harness::builder().with_size(egui::vec2(1000.0, 200.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui_state(
        move |ui, (lanes, acts): &mut (LaneState, Vec<Act>)| {
            let view = crate::overview_screen::view::View::default();
            acts.extend(volume_lane::show(ui, &curves, &view, lanes, &diff, 10_000.0, &|ms, _| ms));
        },
        (lanes, Vec::new()),
    )
}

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
    let at = egui::pos2(rect.left() + crate::overview_screen::HEADER_W + 200.0, rect.center().y);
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
    let texts: Vec<String> = harness.output().shapes.iter().filter_map(|c| match &c.shape {
        egui::Shape::Text(t) => Some(t.galley.text().to_string()),
        _ => None,
    }).collect();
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
    let texts: Vec<String> = harness.output().shapes.iter().filter_map(|c| match &c.shape {
        egui::Shape::Text(t) => Some(t.galley.text().to_string()),
        _ => None,
    }).collect();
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
    let area_left = lane_rect(&harness, "Hard").left() + crate::overview_screen::HEADER_W;
    let shapes = harness.output().shapes.clone();
    let circle = shapes
        .iter()
        .rposition(|c| matches!(&c.shape, egui::Shape::Circle(s) if s.center.distance(dot) < 1.5))
        .expect("the point is painted");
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
