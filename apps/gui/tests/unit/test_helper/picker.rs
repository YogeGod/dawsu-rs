use super::*;
use accesskit::Role;

fn node(id: u64, role: Role, label: Option<&str>, rect: [f32; 4]) -> TreeNode {
    TreeNode { id, role, label: label.map(str::to_owned), bounds: Some(Rect::from_min_max(pos2(rect[0], rect[1]), pos2(rect[2], rect[3]))) }
}

fn window_and_button() -> Vec<TreeNode> {
    vec![
        node(1, Role::Window, Some("Tour"), [100.0, 100.0, 500.0, 400.0]),
        node(2, Role::Button, Some("Next"), [400.0, 350.0, 480.0, 380.0]),
        node(3, Role::GenericContainer, None, [0.0, 0.0, 1600.0, 900.0]),
    ]
}

#[test]
fn a_button_inside_a_window_wins_over_the_window() {
    let nodes = window_and_button();
    // The hash order of egui's sets must not matter.
    for hovered in [[1, 2, 3], [3, 2, 1], [2, 3, 1]] {
        assert_eq!(pick(&nodes, &hovered, &[]).map(|n| n.id), Some(2), "{hovered:?}");
    }
}

#[test]
fn only_containers_give_the_fallback_box() {
    let nodes = vec![node(3, Role::GenericContainer, None, [0.0, 0.0, 1600.0, 900.0]), node(4, Role::Pane, Some("Timeline"), [0.0, 300.0, 1600.0, 600.0])];
    assert_eq!(pick(&nodes, &[3, 4], &[]), None);
    let probe = Probe { pos: pos2(812.0, 430.0), hovered: vec![3, 4], around: vec![], own: vec![], ppp: 1.25, waited: 0 };
    let element = probe.resolve(Some(&nodes));
    assert_eq!(element.node_id, None);
    assert_eq!(element.inside.as_deref(), Some("Timeline"));
    assert_eq!(element.rect_points, WireRect { min: [780.0, 398.0], max: [844.0, 462.0] });
    assert_eq!(element.rect_pixels, WireRect { min: [975.0, 497.5], max: [1055.0, 577.5] });
    assert_eq!(element.pointer, Some([812.0, 430.0]));
    assert_eq!(describe(&element), "inside: Timeline, at 812,430");
}

#[test]
fn the_helpers_own_ids_are_skipped() {
    let mut nodes = window_and_button();
    nodes.push(node(9, Role::Button, Some("Send"), [450.0, 360.0, 470.0, 370.0]));
    assert_eq!(pick(&nodes, &[1, 2, 9], &[9]).map(|n| n.id), Some(2));
    assert_eq!(pick(&nodes, &[9], &[9]), None);
}

#[test]
fn a_hovered_id_with_no_node_is_skipped() {
    let nodes = window_and_button();
    assert_eq!(pick(&nodes, &[77, 1], &[]).map(|n| n.id), Some(1), "the window is the only node left");
    assert_eq!(pick(&nodes, &[77], &[]), None);
}

#[test]
fn a_picked_node_records_role_label_and_both_rectangles() {
    let nodes = window_and_button();
    let probe = Probe { pos: pos2(410.0, 360.0), hovered: vec![1, 2], around: vec![], own: vec![], ppp: 2.0, waited: 0 };
    let element = probe.resolve(Some(&nodes));
    assert_eq!((element.node_id, element.role.as_deref(), element.label.as_deref()), (Some(2), Some("Button"), Some("Next")));
    assert_eq!(element.rect_points, WireRect { min: [400.0, 350.0], max: [480.0, 380.0] });
    assert_eq!(element.rect_pixels, WireRect { min: [800.0, 700.0], max: [960.0, 760.0] });
    // Finding 46: the owner sees the label only; Claude still gets the role in the message.
    assert_eq!(describe(&element), "\"Next\"");
    // No tree at all: the fallback box, nothing inside.
    let element = probe.resolve(None);
    assert_eq!((element.node_id, element.inside.as_deref()), (None, None));
}

#[test]
fn the_pick_line_names_the_label_without_the_raw_role() {
    let at = |role: Option<&str>, label: Option<&str>| Element {
        role: role.map(str::to_owned),
        label: label.map(str::to_owned),
        inside: Some("Timeline".into()),
        pointer: Some([812.0, 430.0]),
        ..element(Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 10.0)), 1.0)
    };
    assert_eq!(describe(&at(Some("Unknown"), Some("Snap 1/4"))), "\"Snap 1/4\"", "build-3 finding 46");
    assert_eq!(describe(&at(None, Some("Snap 1/4"))), "\"Snap 1/4\"", "a label with no role still shows");
    assert_eq!(describe(&at(Some("Button"), None)), "Button", "no label: the role is all there is");
    assert_eq!(describe(&at(Some("Unknown"), None)), "inside: Timeline, at 812,430", "no label and no real role: where it is");
}

#[test]
fn highlights_resolve_by_id_then_label_and_role_then_rect() {
    let mut nodes = window_and_button();
    nodes.push(node(5, Role::Label, Some("Next"), [10.0, 10.0, 30.0, 20.0]));
    nodes.push(node(6, Role::Button, Some("Next"), [600.0, 600.0, 700.0, 640.0]));
    let rect = |r: [f32; 4]| Some(Rect::from_min_max(pos2(r[0], r[1]), pos2(r[2], r[3])));
    assert_eq!(find_highlight(&nodes, &HighlightTarget::NodeId { node_id: 2 }), rect([400.0, 350.0, 480.0, 380.0]));
    assert_eq!(find_highlight(&nodes, &HighlightTarget::NodeId { node_id: 42 }), None);
    // Same label three times: the smallest wins, whatever the order.
    let by_label = HighlightTarget::Label { label: "Next".into(), role: None };
    assert_eq!(find_highlight(&nodes, &by_label), rect([10.0, 10.0, 30.0, 20.0]));
    nodes.reverse();
    assert_eq!(find_highlight(&nodes, &by_label), rect([10.0, 10.0, 30.0, 20.0]));
    let button = HighlightTarget::Label { label: "Next".into(), role: Some("button".into()) };
    assert_eq!(find_highlight(&nodes, &button), rect([400.0, 350.0, 480.0, 380.0]));
    assert_eq!(find_highlight(&nodes, &HighlightTarget::Label { label: "Nope".into(), role: None }), None);
    let wire = WireRect { min: [1.0, 2.0], max: [30.0, 40.0] };
    assert_eq!(find_highlight(&[], &HighlightTarget::Rect { rect: wire }), rect([1.0, 2.0, 30.0, 40.0]));
    let empty = WireRect { min: [5.0, 5.0], max: [5.0, 9.0] };
    assert_eq!(find_highlight(&[], &HighlightTarget::Rect { rect: empty }), None);
    let nan = WireRect { min: [f32::NAN, 0.0], max: [5.0, 9.0] };
    assert_eq!(find_highlight(&[], &HighlightTarget::Rect { rect: nan }), None);
}

#[test]
fn tree_nodes_read_label_text_from_value() {
    let mut label = accesskit::Node::new(Role::Label);
    label.set_value("Hitsounds");
    label.set_bounds(accesskit::Rect { x0: 1.0, y0: 2.0, x1: 3.0, y1: 4.0 });
    let mut button = accesskit::Node::new(Role::Button);
    button.set_label("Save");
    let update = accesskit::TreeUpdate {
        nodes: vec![(accesskit::NodeId(7), label), (accesskit::NodeId(8), button)],
        tree: None,
        tree_id: accesskit::TreeId::ROOT,
        focus: accesskit::NodeId(7),
    };
    let nodes = tree_nodes(&update);
    assert_eq!(nodes[0], node(7, Role::Label, Some("Hitsounds"), [1.0, 2.0, 3.0, 4.0]));
    assert_eq!((nodes[1].id, nodes[1].label.as_deref(), nodes[1].bounds), (8, Some("Save"), None));
}
