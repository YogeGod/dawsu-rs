//! Rose paper and ink for helper areas only. All ornaments are paint, with no hit targets.
use crate::theme;
use eframe::egui::{self, Color32, Painter, Pos2, Shape, Stroke, vec2};
#[cfg(feature = "test-helper")]
use eframe::egui::{Rect, pos2};

const INK: Color32 = Color32::from_rgb(72, 32, 62);
const ROSE: Color32 = Color32::from_rgb(164, 34, 88);
const PAPER: Color32 = Color32::from_rgb(255, 227, 238);
const WHITE: Color32 = Color32::from_rgb(255, 248, 248);
const LINE: Color32 = Color32::from_rgb(216, 128, 161);
const PETAL: Color32 = Color32::from_rgb(255, 161, 193);
const BLUSH: Color32 = Color32::from_rgb(255, 201, 219);

pub(super) fn palette() -> theme::Palette {
    theme::Palette {
        text: INK,
        muted: Color32::from_rgb(118, 65, 94),
        accent: ROSE,
        focus: ROSE,
        warning: Color32::from_rgb(133, 60, 33),
        error: Color32::from_rgb(171, 22, 59),
        ..theme::palette()
    }
}

pub(super) fn paper(ui: &mut egui::Ui) -> egui::Frame {
    let v = ui.visuals_mut();
    *v = egui::Visuals::light();
    v.extreme_bg_color = WHITE;
    v.faint_bg_color = BLUSH;
    v.selection.bg_fill = PETAL;
    v.selection.stroke = Stroke::new(1.5, INK);
    v.hyperlink_color = ROSE;
    v.widgets.noninteractive.fg_stroke.color = INK;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    for (w, fill, border) in [
        (&mut v.widgets.inactive, WHITE, LINE),
        (&mut v.widgets.hovered, BLUSH, ROSE),
        (&mut v.widgets.active, PETAL, ROSE),
        (&mut v.widgets.open, BLUSH, ROSE),
    ] {
        w.weak_bg_fill = fill;
        w.bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, border);
        w.fg_stroke.color = INK;
        w.corner_radius = 7.into();
    }
    egui::Frame::popup(ui.style()).inner_margin(10).corner_radius(15).fill(PAPER).stroke(Stroke::new(1.6, ROSE))
}

/// Five split petals, a warm centre and ink stamens. Use a little asymmetry like a brush stamp.
pub(super) fn blossom(p: &Painter, c: Pos2, r: f32, turn: f32, fill: Color32) {
    for i in 0..5 {
        let d = egui::Vec2::angled(turn + i as f32 * std::f32::consts::TAU / 5.0) * r;
        let s = d.rot90();
        let at = |x: f32, y: f32| c + d * y + s * x;
        let edge = vec![c, at(-0.31, 0.43), at(-0.33, 0.8), at(-0.16, 1.0), at(0.0, 0.82), at(0.16, 0.99), at(0.35, 0.72), at(0.27, 0.39)];
        p.add(Shape::convex_polygon(edge[0..5].to_vec(), fill, Stroke::NONE));
        p.add(Shape::convex_polygon(vec![c, edge[4], edge[5], edge[6], edge[7]], fill, Stroke::NONE));
        p.add(Shape::closed_line(edge, Stroke::new((r * 0.055).max(0.6), LINE)));
        p.line_segment([c, at(0.03, 0.41)], Stroke::new(0.8, ROSE));
    }
    p.circle(c, r * 0.19, Color32::from_rgb(255, 215, 113), Stroke::new(0.8, ROSE));
}

pub(super) fn header(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(22.0, 24.0), egui::Sense::hover());
    blossom(ui.painter(), r.center(), 11.0, 0.4, PETAL);
    ui.label(egui::RichText::new("dawsu! TEST helper").strong().color(ROSE));
}

/// A small branch in the free end of the tab row, even when the page is full.
#[cfg(feature = "test-helper")]
pub(super) fn sprig(ui: &egui::Ui) {
    let room = ui.available_rect_before_wrap();
    if room.width() < 74.0 {
        return;
    }
    let p = ui.painter();
    let end = room.right_center() - vec2(3.0, 0.0);
    let at = |x: f32, y: f32| end + vec2(-x, y);
    p.add(Shape::line(vec![at(0.0, 5.0), at(24.0, -2.0), at(39.0, 2.0), at(62.0, -4.0)], Stroke::new(1.3, LINE)));
    for (x, y, r, color) in [(12., 1., 7., WHITE), (29., -1., 10., PETAL), (48., 0., 6., WHITE)] {
        blossom(p, at(x, y), r, x, color);
    }
}

/// A flowering branch in the unused space below the empty chat hint.
#[cfg(feature = "test-helper")]
pub(super) fn orchard(ui: &egui::Ui, rect: Rect) {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let at = |x: f32, y: f32| pos2(rect.right() - x, rect.bottom() - y);
    let branch = Stroke::new(2.2, LINE);
    for points in [
        vec![at(-4.0, 4.0), at(36.0, 32.0), at(74.0, 46.0), at(103.0, 69.0), at(154.0, 75.0)],
        vec![at(36.0, 32.0), at(50.0, 71.0), at(41.0, 99.0), at(48.0, 125.0)],
        vec![at(50.0, 71.0), at(27.0, 75.0)],
        vec![at(74.0, 46.0), at(115.0, 38.0), at(141.0, 19.0)],
    ] {
        p.add(Shape::line(points, branch));
    }
    for (x, y, a) in [(48., 125., -0.8), (141., 19., 0.4), (154., 75., -0.2), (60., 60., -1.0), (89., 36., 2.2)] {
        let c = at(x, y);
        let d = egui::Vec2::angled(a) * 15.;
        let s = d.rot90() * 0.36;
        p.add(Shape::convex_polygon(vec![c, c + d * 0.4 + s, c + d, c + d * 0.5 - s], BLUSH, Stroke::new(0.9, LINE)));
        p.line_segment([c, c + d * 0.7], Stroke::new(0.8, LINE));
    }
    for (x, y, r, a) in [
        (42., 39., 26., 0.4),
        (79., 51., 18., 0.9),
        (46., 97., 15., 0.1),
        (105., 70., 13., 0.7),
        (124., 31., 10., 0.2),
        (27., 75., 10., 0.8),
        (148., 74., 7., 0.4),
    ] {
        blossom(&p, at(x, y), r, a, if r > 16.0 { PETAL } else { WHITE });
    }
    for (x, y, a) in [(90., 109., 0.7), (159., 51., -0.8), (190., 90., 1.3), (228., 38., -0.4), (258., 107., 0.3), (195., 18., 0.8), (66., 139., -0.6)] {
        let c = at(x, y);
        let d = egui::Vec2::angled(a) * 7.0;
        let s = d.rot90() * 0.55;
        p.add(Shape::convex_polygon(vec![c - d, c - s, c + d * 0.8 - s * 0.6, c + d, c + s], PETAL, Stroke::NONE));
    }
}

#[cfg(feature = "test-helper")]
pub(super) fn page(ui: &egui::Ui, rect: Rect) {
    ui.painter().rect(rect.expand(3.), 9., WHITE, Stroke::new(1., LINE), egui::StrokeKind::Inside);
}

#[cfg(feature = "test-helper")]
pub(super) fn message(ui: &mut egui::Ui, who: &str, text: &str, mine: bool) {
    let fill = if mine { PAPER } else { Color32::from_rgb(246, 232, 247) };
    egui::Frame::new().inner_margin(7).corner_radius(8).fill(fill).show(ui, |ui| {
        ui.label(egui::RichText::new(who).small().strong().color(ROSE));
        ui.add(egui::Label::new(text).wrap());
    });
}

pub(super) fn primary(text: &'static str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text).strong().color(Color32::WHITE)).fill(ROSE)
}
