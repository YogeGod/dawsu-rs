//! GUI Test Helper (plan S3, test builds only): "Point at it", Claude's highlights and the box
//! tool in the real app loop. A pick names the widget egui's own hit test found (never a hidden
//! row or a widget behind a modal) and never clicks it; the box tool never drags in the editor.

use super::test_helper::{
    build_helper_harness, build_helper_harness_at, click_at, open_panel, outbox_files, press, step_until_helper, type_text, wait_for_hello, with_helper,
};
use super::{DEFAULT_SIZE, copy_fixture_map, open_copied_map, selection_count, total_hits};
use crate::debug_drawer::test_helper::Tab;
use crate::debug_drawer::test_helper::{self as helper, BoxTool, FORGET_LABEL, POINT_HINT, POINT_LABEL};
use crate::{Native, theme};
use dawsu_test_helper::checklist::{Checklist, Item, VERSION};
use dawsu_test_helper::protocol::{Element, HighlightTarget};
use dawsu_test_helper::{Envelope, HelperDirs, Message, Sender};
use dawsu_test_support::Scratch;
use eframe::egui::{self, Event};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(60);

/// A small app: a counter button, 40 rows in a scroll area scrolled to the middle, an optional
/// modal, and the helper drawn at the end of the pass as `Native::finish_frame` does.
#[derive(Default)]
struct Probe {
    count: usize,
    modal: bool,
}

fn probe_harness(scratch: &Scratch) -> (Harness<'static, Probe>, PathBuf) {
    let data = scratch.path("data");
    let root = data.join("test-helper");
    let harness = Harness::builder()
        .with_size(DEFAULT_SIZE)
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .with_context_setup(move |ctx| {
            theme::apply(ctx);
            helper::install(ctx, &data, helper::ALL_ON);
        })
        .build_ui_state(
            |ui, probe: &mut Probe| {
                if ui.button("Count").clicked() {
                    probe.count += 1;
                }
                ui.add_space(200.0);
                egui::ScrollArea::vertical().id_salt("rows").max_height(100.0).vertical_scroll_offset(150.0).show(ui, |ui| {
                    for i in 0..40 {
                        let _ = ui.button(format!("Row {i}"));
                    }
                });
                if probe.modal {
                    egui::Modal::new(egui::Id::unique("probe-modal")).show(ui.ctx(), |ui| ui.label("Busy"));
                }
                helper::end_frame(ui.ctx());
            },
            Probe::default(),
        );
    (harness, root)
}

/// Opens the panel and arms "Point at it" with a click on its button.
fn arm_pick<S>(h: &mut Harness<'_, S>) {
    open_panel(h);
    h.get_by_label(POINT_LABEL).click();
    h.run_steps(2);
    assert!(with_helper(h, |p| p.tools.pick_armed), "the button arms pick mode");
    assert!(h.query_by_label(POINT_HINT).is_some(), "the panel says what to do");
}

/// Clicks at `pos` in pick mode and waits for the pick.
fn pick_at<S>(h: &mut Harness<'_, S>, pos: egui::Pos2) -> Element {
    click_at(h, pos);
    step_until_helper(h, WAIT, "a pick", |p| p.panel.attached.is_some());
    with_helper(h, |p| p.panel.attached.clone()).expect("picked")
}

fn inbox(root: &Path) -> Sender {
    Sender::new(HelperDirs::new(root).inbox(), None)
}

#[test]
fn helper_pick_names_the_button_and_never_clicks_it() {
    let scratch = Scratch::new("helper-pick-button");
    let (mut h, root) = probe_harness(&scratch);
    wait_for_hello(&mut h, &root);
    let count = h.get_by_label("Count").rect();
    // Control: a plain click counts.
    click_at(&mut h, count.center());
    assert_eq!(h.state().count, 1, "control: the button works");

    arm_pick(&mut h);
    let element = pick_at(&mut h, count.center());
    assert_eq!((element.label.as_deref(), element.role.as_deref()), (Some("Count"), Some("Button")), "{element:?}");
    assert_eq!(element.rect_points.min, [count.min.x, count.min.y]);
    assert_eq!(h.state().count, 1, "the pick did not click the button");
    assert!(!with_helper(&h, |p| p.tools.pick_armed), "one click, one pick");
    h.run_steps(1);
    let said = with_helper(&h, |p| p.panel.bubble.as_ref().map(|b| b.event));
    assert_eq!(said, Some(helper::QuipEvent::Picked), "the mascot says a line about the pick");
    step_until_helper(&mut h, WAIT, "the pick is outlined", |p| p.tools.shown.is_some());
    assert!(h.query_by_label("Pointing at: \"Count\"").is_some(), "the label without the raw role (finding 46)");
    // The pick goes out as `element_picked` and with the next chat message.
    let deadline = std::time::Instant::now() + WAIT;
    while outbox_files(&root, "element_picked").is_empty() {
        assert!(std::time::Instant::now() < deadline, "no element_picked file");
        h.step();
    }
    type_text(&mut h, "this one is grey");
    h.get_by_label("Send").click();
    let deadline = std::time::Instant::now() + WAIT;
    while outbox_files(&root, "chat").is_empty() {
        assert!(std::time::Instant::now() < deadline, "no chat file");
        h.step();
    }
    let chat: Envelope = serde_json::from_slice(&fs::read(&outbox_files(&root, "chat")[0]).unwrap()).unwrap();
    assert!(matches!(chat.message, Message::Chat { element: Some(ref e), .. } if e.label.as_deref() == Some("Count")), "{chat:?}");
    assert!(with_helper(&h, |p| p.panel.attached.is_none()), "Send uses the pick once");
    // After the pick, clicks reach the app again.
    click_at(&mut h, count.center());
    assert_eq!(h.state().count, 2);
}

#[test]
fn helper_pick_never_names_a_row_scrolled_out_of_view() {
    let scratch = Scratch::new("helper-pick-scrolled");
    let (mut h, root) = probe_harness(&scratch);
    wait_for_hello(&mut h, &root);
    // Row 1 is scrolled out: its node stays in the tree with unclipped bounds over empty space.
    let row = h.get_by_label("Row 1").rect();
    let visible = h.get_by_label("Row 8").rect();
    // Rows are about 24 points apart and the area shows 100 points: row 1 is 7 rows above row 8.
    assert!(row.bottom() < visible.top() - 100.0 && row.top() > h.get_by_label("Count").rect().bottom(), "row 1 {row:?} lies above the scroll area");
    arm_pick(&mut h);
    let element = pick_at(&mut h, row.center());
    assert_ne!(element.label.as_deref(), Some("Row 1"), "{element:?}");
    assert_eq!(element.node_id, None, "only containers there: the fallback box {element:?}");
    // Control: a visible row is picked.
    h.get_by_label(FORGET_LABEL).click();
    h.run_steps(2);
    h.get_by_label(POINT_LABEL).click();
    h.run_steps(2);
    let element = pick_at(&mut h, visible.center());
    assert_eq!(element.label.as_deref(), Some("Row 8"), "{element:?}");
}

#[test]
fn helper_pick_with_a_modal_open_names_nothing_behind_it() {
    let scratch = Scratch::new("helper-pick-modal");
    let (mut h, root) = probe_harness(&scratch);
    wait_for_hello(&mut h, &root);
    let count = h.get_by_label("Count").rect();
    h.state_mut().modal = true;
    h.run_steps(2);
    arm_pick(&mut h);
    let element = pick_at(&mut h, count.center());
    assert_ne!(element.label.as_deref(), Some("Count"), "{element:?}");
    assert_eq!(h.state().count, 0);
}

#[test]
fn helper_highlight_by_label_outlines_the_element_and_other_sessions_are_dropped() {
    let scratch = Scratch::new("helper-highlight");
    let (mut h, root) = probe_harness(&scratch);
    let session = wait_for_hello(&mut h, &root);
    let count = h.get_by_label("Count").rect();
    let target = HighlightTarget::Label { label: "Count".into(), role: Some("Button".into()) };
    // An earlier app session's highlight comes first and must be dropped (node ids do not carry over).
    inbox(&root).send(&Envelope::new("0123456789abcdef", Message::Highlight { target: target.clone(), seconds: 3.0 })).unwrap();
    inbox(&root).send(&Envelope::new(&session, Message::Reply { text: "after the old highlight".into() })).unwrap();
    step_until_helper(&mut h, WAIT, "the reply after it", |p| !p.panel.lines.is_empty());
    h.run_steps(3);
    assert!(with_helper(&h, |p| p.tools.waiting.is_none() && p.tools.shown.is_none()), "another session's highlight is dropped");

    inbox(&root).send(&Envelope::new(&session, Message::Highlight { target, seconds: 60.0 })).unwrap();
    step_until_helper(&mut h, WAIT, "an outline", |p| p.tools.shown.is_some());
    let shown = with_helper(&h, |p| p.tools.shown.clone()).unwrap();
    assert_eq!(shown.rect, count);
    assert_eq!(shown.seconds, 10.0, "seconds are clamped to 10");

    inbox(&root)
        .send(&Envelope::new(&session, Message::Highlight { target: HighlightTarget::Label { label: "Nope".into(), role: None }, seconds: 2.0 }))
        .unwrap();
    step_until_helper(&mut h, WAIT, "a not-found line", |p| p.panel.lines.iter().any(|l| l.author == helper::Author::Helper));
    let line = with_helper(&h, |p| p.panel.lines.back().map(|l| l.text.clone())).unwrap();
    assert!(line.contains("\"Nope\"") && line.contains("not on screen"), "{line}");
}

/// A copied map with hits, open in the editor.
pub(super) fn editor_with_map(scratch: &Scratch) -> (Harness<'static, Native>, PathBuf) {
    let map = copy_fixture_map(scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Save Pack (dawsu! tests) [Test].osu");
    let (mut h, root) = build_helper_harness(scratch, DEFAULT_SIZE);
    wait_for_hello(&mut h, &root);
    open_copied_map(&mut h, map);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(2);
    (h, root)
}

fn drums_on(h: &Harness<'_, Native>) -> bool {
    h.state().drum_view.as_ref().is_some_and(|v| v.enabled)
}

#[test]
fn helper_pick_in_the_editor_names_drums_without_switching_to_drums() {
    let scratch = Scratch::new("helper-pick-editor");
    let (mut h, _root) = editor_with_map(&scratch);
    let drums = h.get_by_label("Drums").rect();
    assert!(!drums_on(&h));
    arm_pick(&mut h);
    let element = pick_at(&mut h, drums.center());
    assert_eq!(element.label.as_deref(), Some("Drums"), "{element:?}");
    h.run_steps(3);
    assert!(!drums_on(&h), "the pick did not press the Drums pill");
    // Control: a plain click on the pill switches.
    click_at(&mut h, drums.center());
    h.run_steps(2);
    assert!(drums_on(&h), "control: the Drums pill works");
}

#[test]
fn helper_pick_behind_the_closing_modal_names_nothing_from_the_editor() {
    let scratch = Scratch::new("helper-pick-closing");
    let (mut h, _root) = editor_with_map(&scratch);
    let drums = h.get_by_label("Drums").rect();
    let lanes = h.state().scene.as_ref().unwrap().lanes.len();
    assert!((0..lanes).any(|row| h.state_mut().app.toggle_step_hit(row, 0.0)));
    h.run_steps(2);
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    h.run_steps(2);
    assert!(h.state().closing.asking, "the closing modal is open");
    arm_pick(&mut h);
    let element = pick_at(&mut h, drums.center());
    assert_ne!(element.label.as_deref(), Some("Drums"), "{element:?}");
    h.run_steps(2);
    assert!(!drums_on(&h) && h.state().closing.asking, "nothing behind the modal was pressed, and the modal stays");
}

/// Presses at `from`, moves in steps to `to` and releases there.
pub(super) fn drag(h: &mut Harness<'_, Native>, from: egui::Pos2, to: egui::Pos2) {
    h.input_mut().events.push(Event::PointerMoved(from));
    press(h, from, true);
    h.run_steps(1);
    for t in [0.25, 0.5, 1.0] {
        h.input_mut().events.push(Event::PointerMoved(from.lerp(to, t)));
        h.run_steps(1);
    }
    press(h, to, false);
    h.run_steps(2);
}

#[test]
fn helper_box_tool_swallows_its_drag_over_the_timeline() {
    let scratch = Scratch::new("helper-box");
    let (mut h, _root) = editor_with_map(&scratch);
    // Drag across a visible hit, independent of the height of the timeline chrome.
    h.state_mut().app.set_tool(dawsu_editor::tools::ToolKind::Select);
    h.run_steps(2);
    let native = h.state();
    let geom = &native.view.drop_geom;
    let hit = native
        .view
        .header_rects
        .iter()
        .find_map(|(row, rect)| {
            native.lanes.rows[*row].hits_ms.iter().find_map(|ms| {
                let x = geom.time_left + native.view.x_of(*ms);
                (x > geom.time_left + 40. && x < geom.timeline.right() - 40.).then_some(egui::pos2(x, rect.center().y))
            })
        })
        .expect("fixture has a visible hit");
    let (from, to) = (hit - egui::vec2(32., 9.), hit + egui::vec2(32., 9.));
    let (hits, selected) = (total_hits(h.state()), selection_count(h.state()));
    with_helper(&h, |p| p.tools.boxes.arm());
    drag(&mut h, from, to);
    assert_eq!(with_helper(&h, |p| p.tools.boxes), BoxTool::Done(egui::Rect::from_two_pos(from, to)));
    assert_eq!((total_hits(h.state()), selection_count(h.state())), (hits, selected), "the box drag changed nothing in the editor");
    // Control: the same drag with the tool off reaches the timeline.
    with_helper(&h, |p| p.tools.boxes = BoxTool::Off);
    drag(&mut h, from, to);
    assert!(
        total_hits(h.state()) != hits || selection_count(h.state()) != selected,
        "control: the drag from {from:?} to {to:?} on the timeline adds or selects (hits {hits}, selected {selected})"
    );
}

/// Finding 47: the first click on "Point at it" at its top edge did nothing. Every point of the
/// button arms pick mode, edges and corners too, on the first click after the panel opens.
#[test]
fn helper_point_at_it_arms_from_every_edge_of_the_button() {
    for ppp in [1.0, 1.25, 1.5] {
        for tab in [Tab::Chat, Tab::Checklist] {
            point_at_it_edges(ppp, tab);
        }
    }
}

/// A long list or chat fills the page above the button.
fn point_at_it_edges(ppp: f32, tab: Tab) {
    let scratch = Scratch::new("helper-point-edges");
    let dirs = HelperDirs::new(scratch.path("data").join("test-helper"));
    fs::create_dir_all(dirs.root()).unwrap();
    let items = (0..40).map(|i| Item::step("Mascot", &format!("Step {i}, long enough to wrap onto a second line in the panel"), "b2")).collect();
    Checklist { v: VERSION, build: "b2".into(), made_ms: 1, items, unmatched: vec![], areas: vec!["Mascot".into()] }.save(&dirs.checklist()).unwrap();
    let (mut h, root) = build_helper_harness_at(&scratch, DEFAULT_SIZE, ppp);
    let session = wait_for_hello(&mut h, &root);
    for i in 0..30 {
        inbox(&root).send(&Envelope::new(&session, Message::Reply { text: format!("Reply {i}") })).unwrap();
    }
    step_until_helper(&mut h, WAIT, "the list and the replies", |p| p.panel.checklist.list.is_some() && p.panel.lines.len() >= 30);
    with_helper(&h, |p| p.panel.tab = tab);
    let rect = {
        open_panel(&mut h);
        h.get_by_label(POINT_LABEL).rect()
    };
    let (l, r, t, b) = (rect.left() + 0.5, rect.right() - 0.5, rect.top() + 0.5, rect.bottom() - 0.5);
    let points = [(rect.center_top().x, t), (l, t), (r, t), (l, rect.center().y), (r, rect.center().y), (rect.center_bottom().x, b), (l, b), (r, b)];
    for (x, y) in points {
        // A fresh panel each time: the finding was the first click after it opened.
        with_helper(&h, |p| {
            p.panel.open = false;
            p.tools.pick_armed = false;
        });
        h.run_steps(2);
        open_panel(&mut h);
        assert_eq!(h.get_by_label(POINT_LABEL).rect(), rect, "the button stays put");
        h.input_mut().events.push(Event::PointerMoved(egui::pos2(x, y)));
        h.run_steps(1);
        click_at(&mut h, egui::pos2(x, y));
        assert!(with_helper(&h, |p| p.tools.pick_armed), "a click at {x},{y} on {rect:?} at {ppp}x on {tab:?} arms pick mode");
    }
}
