//! "Point at it" and Claude's highlights (plan 3.4, S3): which element the owner clicked, and
//! which element a `highlight` names. Both read the AccessKit tree egui sends in its output; the
//! tree is searched only on the pick pass and while a highlight waits, never every frame.
//!
//! **Pick rule (S0).** Node bounds are not clipped and nodes under a modal stay in the tree, so
//! the tree alone picks scrolled-out rows and widgets behind a modal. The pick starts from
//! egui's own hit test instead (`InteractionSnapshot::hovered` on the pick pass), maps each
//! hovered `Id` forward to its node (`Id::accesskit_id`, no `unsafe`), drops the helper's own
//! ids and ids with no node, and takes the smallest node that is not a container. Only
//! containers left: the fallback box around the click (custom-painted areas such as the
//! timeline have no node).

use dawsu_test_helper::protocol::{Element, HighlightTarget, Rect as WireRect};
use eframe::egui::{self, Pos2, Rect, accesskit, pos2, vec2};

/// Side of the fallback box around the click, in points.
pub(crate) const FALLBACK_SIDE: f32 = 64.0;
/// Longest highlight, in seconds (a `highlight` asking for more is clamped).
pub(crate) const MAX_HIGHLIGHT_SECS: f32 = 10.0;
/// How long a fresh pick is outlined, so the owner sees what was picked.
pub(crate) const PICK_FLASH_SECS: f32 = 2.0;
/// Passes a pick or highlight waits for a tree before it gives up (AccessKit was just enabled).
pub(crate) const TREE_WAIT_PASSES: u32 = 10;

/// One AccessKit node, as the pick rule needs it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TreeNode {
    /// The node id: the egui `Id` value of the widget.
    pub(crate) id: u64,
    pub(crate) role: accesskit::Role,
    pub(crate) label: Option<String>,
    /// In points (egui puts the points-to-pixels scale on the root node).
    pub(crate) bounds: Option<Rect>,
}

impl TreeNode {
    fn is_container(&self) -> bool {
        matches!(self.role, accesskit::Role::GenericContainer | accesskit::Role::Pane)
    }

    fn area(&self) -> f32 {
        self.bounds.map_or(f32::INFINITY, |b| b.area())
    }
}

/// The nodes of one tree update. egui puts a `Label`'s text in `value`, every other name in `label`.
pub(crate) fn tree_nodes(update: &accesskit::TreeUpdate) -> Vec<TreeNode> {
    update
        .nodes
        .iter()
        .map(|(id, node)| {
            let label = node.label().or_else(|| (node.role() == accesskit::Role::Label).then(|| node.value()).flatten());
            let bounds = node.bounds().map(|b| Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32)));
            TreeNode { id: id.0, role: node.role(), label: label.map(str::to_owned), bounds }
        })
        .collect()
}

/// The node `pick` chooses among `hovered` (egui `Id` values), or `None` for the fallback box.
pub(crate) fn pick<'a>(nodes: &'a [TreeNode], hovered: &[u64], own: &[u64]) -> Option<&'a TreeNode> {
    candidates(nodes, hovered, own).filter(|n| !n.is_container() && n.bounds.is_some()).min_by(|a, b| by_area_then_id(a, b))
}

/// The name of the smallest labelled node around the click (for "inside: Timeline").
pub(crate) fn enclosing(nodes: &[TreeNode], around: &[u64], own: &[u64]) -> Option<String> {
    candidates(nodes, around, own).filter(|n| n.label.is_some()).min_by(|a, b| by_area_then_id(a, b)).and_then(|n| n.label.clone())
}

fn candidates<'a, 'b>(nodes: &'a [TreeNode], ids: &'b [u64], own: &'b [u64]) -> impl Iterator<Item = &'a TreeNode> + use<'a, 'b> {
    nodes.iter().filter(move |n| ids.contains(&n.id) && !own.contains(&n.id))
}

/// Smallest first; equal sizes by id, so the hash order of the tree never decides.
fn by_area_then_id(a: &TreeNode, b: &TreeNode) -> std::cmp::Ordering {
    a.area().total_cmp(&b.area()).then(a.id.cmp(&b.id))
}

/// Where a `highlight` points in this tree, or `None` when nothing matches. Several nodes with
/// the same label: the smallest one (then the lowest id), so the choice never depends on order.
pub(crate) fn find_highlight(nodes: &[TreeNode], target: &HighlightTarget) -> Option<Rect> {
    match target {
        HighlightTarget::Rect { rect } => rect_from_wire(rect),
        HighlightTarget::NodeId { node_id } => nodes.iter().find(|n| n.id == *node_id).and_then(|n| n.bounds),
        HighlightTarget::Label { label, role } => nodes
            .iter()
            .filter(|n| n.bounds.is_some() && n.label.as_deref() == Some(label.as_str()))
            .filter(|n| role.as_deref().is_none_or(|r| role_name(n.role).eq_ignore_ascii_case(r)))
            .min_by(|a, b| by_area_then_id(a, b))
            .and_then(|n| n.bounds),
    }
}

/// What the chat says when a highlight finds nothing.
pub(crate) fn describe_target(target: &HighlightTarget) -> String {
    match target {
        HighlightTarget::NodeId { node_id } => format!("element {node_id}"),
        HighlightTarget::Label { label, role: Some(role) } => format!("{role} \"{label}\""),
        HighlightTarget::Label { label, role: None } => format!("\"{label}\""),
        HighlightTarget::Rect { .. } => "that area".into(),
    }
}

pub(crate) fn role_name(role: accesskit::Role) -> String {
    format!("{role:?}")
}

/// A rectangle from the wire, if it is finite and not empty.
pub(crate) fn rect_from_wire(rect: &WireRect) -> Option<Rect> {
    let r = Rect::from_min_max(pos2(rect.min[0], rect.min[1]), pos2(rect.max[0], rect.max[1]));
    (r.is_finite() && r.is_positive()).then_some(r)
}

fn to_wire(rect: Rect) -> WireRect {
    WireRect { min: [rect.min.x, rect.min.y], max: [rect.max.x, rect.max.y] }
}

/// An element at `rect` (points), with its pixel rectangle at `ppp`.
pub(crate) fn element(rect: Rect, ppp: f32) -> Element {
    Element {
        node_id: None,
        role: None,
        label: None,
        rect_points: to_wire(rect),
        rect_pixels: to_wire(Rect::from_min_max((rect.min.to_vec2() * ppp).to_pos2(), (rect.max.to_vec2() * ppp).to_pos2())),
        pixels_per_point: ppp,
        inside: None,
        pointer: None,
    }
}

/// What the owner pointed at on the pick pass: egui's hit test at the click.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Probe {
    pub(crate) pos: Pos2,
    /// `InteractionSnapshot::hovered` (egui `Id` values).
    pub(crate) hovered: Vec<u64>,
    /// `InteractionSnapshot::contains_pointer`, for the fallback's "inside".
    pub(crate) around: Vec<u64>,
    /// Hovered ids that belong to the helper's own areas.
    pub(crate) own: Vec<u64>,
    pub(crate) ppp: f32,
    /// Passes already spent waiting for a tree.
    pub(crate) waited: u32,
}

impl Probe {
    /// The picked element in `nodes` (`None`: no tree came, only the fallback box).
    pub(crate) fn resolve(&self, nodes: Option<&[TreeNode]>) -> Element {
        let nodes = nodes.unwrap_or_default();
        if let Some(node) = pick(nodes, &self.hovered, &self.own)
            && let Some(bounds) = node.bounds
        {
            return Element {
                node_id: Some(node.id),
                role: Some(role_name(node.role)),
                label: node.label.clone(),
                pointer: Some([self.pos.x, self.pos.y]),
                ..element(bounds, self.ppp)
            };
        }
        let around: Vec<u64> = self.hovered.iter().chain(&self.around).copied().collect();
        let fallback = Rect::from_center_size(self.pos, vec2(FALLBACK_SIDE, FALLBACK_SIDE));
        Element { inside: enclosing(nodes, &around, &self.own), pointer: Some([self.pos.x, self.pos.y]), ..element(fallback, self.ppp) }
    }
}

/// One line for the panel: what the next message points at. The label alone, without
/// AccessKit's raw role name (build-3 finding 46: `Unknown "Snap 1/4"`); Claude still gets the
/// role in the message. With no label, a real role names it; else where it is.
pub(crate) fn describe(element: &Element) -> String {
    let at = element.pointer.map(|[x, y]| format!("at {x:.0},{y:.0}"));
    let role = element.role.as_deref().filter(|r| *r != role_name(accesskit::Role::Unknown));
    match (&element.label, role, &element.inside) {
        (Some(label), _, _) => format!("\"{label}\""),
        (None, Some(role), _) => role.to_owned(),
        (None, None, Some(inside)) => format!("inside: {inside}, {}", at.unwrap_or_default()),
        (None, None, None) => at.unwrap_or_else(|| "an area".into()),
    }
}

/// The outline of a highlight: pulsing, 2 points wide, drawn just outside `rect`.
pub(crate) fn paint_outline(painter: &egui::Painter, rect: Rect, color: egui::Color32, now: f64) {
    let pulse = 0.6 + 0.4 * ((now * std::f64::consts::TAU * 1.5).sin() as f32).abs();
    let stroke = egui::Stroke::new(2.0, color.gamma_multiply(pulse));
    painter.rect_stroke(rect.expand(2.0), 3.0, stroke, egui::StrokeKind::Outside);
}

#[cfg(test)]
mod tests {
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
}
