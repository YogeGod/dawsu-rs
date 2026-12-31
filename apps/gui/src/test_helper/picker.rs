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

/// One line for the panel: what the next message points at. The label without its role name (Claude
/// still gets the role in the message); with no label, a real role; else where it is.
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
#[path = "../../../../tests/apps/gui/unit/test_helper/picker.rs"]
mod tests;
