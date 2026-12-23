//! One look for each control (owner, 2026-12-23): rows where you pick one, buttons that are on or
//! off, sliders, drop-downs and the small arrows. A setting is a switch (`chrome::switch_row`); a
//! checkbox is only for ticking items in a list. `docs/DESIGN.md` has the rules.

use crate::theme::{self, palette};
use eframe::egui::{self, Color32, Rect, Response, RichText, Sense, Stroke, Ui, pos2, vec2};
use std::ops::RangeInclusive;

/// One choice in a [`Pick`] row.
pub struct Choice<'a, T> {
    value: T,
    label: &'a str,
    name: &'a str,
    tip: &'a str,
    on: bool,
    enabled: bool,
}

impl<'a, T> Choice<'a, T> {
    pub fn new(value: T, label: &'a str, on: bool) -> Self {
        Choice { value, label, name: label, tip: "", on, enabled: true }
    }

    /// The tip under the mouse, also while the choice is grayed out.
    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = tip;
        self
    }

    /// The name for a screen reader, when the label alone says too little.
    pub fn name(mut self, name: &'a str) -> Self {
        self.name = name;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// A row where you pick one: a frame around all choices, the picked one on a gray field.
#[derive(Clone, Copy)]
pub struct Pick {
    height: f32,
    pad: f32,
    font: f32,
    width: Option<f32>,
    wrap: bool,
    column: bool,
}

impl Pick {
    pub const ROW: Pick = Pick { height: 24., pad: 12., font: 12., width: None, wrap: false, column: false };
    /// For popups and panels with little room.
    pub const SMALL: Pick = Pick { height: 20., pad: 8., font: 11.5, width: None, wrap: false, column: false };

    /// The height with the frame, for the row a label stands in.
    pub fn outer_height(self) -> f32 {
        self.height + 8.
    }

    /// The choices share `width`.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Goes on at a next line when the choices do not fit.
    pub fn wrapped(mut self) -> Self {
        self.wrap = true;
        self
    }

    /// The choices stand under each other.
    pub fn column(mut self) -> Self {
        self.column = true;
        self
    }

    /// Returns the choice you clicked, also when it was picked already.
    pub fn show<T: Copy>(self, ui: &mut Ui, choices: &[Choice<'_, T>]) -> Option<T> {
        const MARGIN: f32 = 3.;
        const GAP: f32 = 2.;
        let p = palette();
        let mut picked = None;
        // egui moves a frame to the next line of a row that wraps only when we ask for it.
        if ui.layout().main_wrap() && self.width.is_none() && !self.wrap && !self.column && ui.cursor().left() > ui.max_rect().left() + 1. {
            let text = |c: &Choice<'_, T>| ui.painter().layout_no_wrap(c.label.to_owned(), self.font_of(c.on), p.text).size().x;
            let wide: f32 = choices.iter().map(|c| text(c) + 2. * self.pad + GAP).sum::<f32>() - GAP + 2. * MARGIN + 2.;
            if wide > ui.available_size_before_wrap().x {
                ui.end_row();
            }
        }
        egui::Frame::new().fill(p.canvas).stroke(Stroke::new(1., p.border)).corner_radius(theme::RADIUS_PANEL).inner_margin(MARGIN).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            let inside = self.width.map(|w| w - 2. * MARGIN - 2.);
            let each = match inside {
                Some(w) if !self.column => Some(((w - GAP * (choices.len() as f32 - 1.)) / choices.len() as f32).max(8.)),
                other => other,
            };
            let mut row = |ui: &mut Ui| {
                for choice in choices {
                    if self.segment(ui, choice, each).clicked() {
                        picked = Some(choice.value);
                    }
                }
            };
            if self.column {
                ui.vertical(|ui| row(ui));
            } else if self.wrap {
                ui.horizontal_wrapped(|ui| row(ui));
            } else {
                ui.horizontal(|ui| row(ui));
            }
        });
        picked
    }

    fn font_of(self, on: bool) -> egui::FontId {
        if on { theme::semibold(self.font) } else { theme::medium(self.font) }
    }

    fn segment<T>(self, ui: &mut Ui, choice: &Choice<'_, T>, width: Option<f32>) -> Response {
        let p = palette();
        let enabled = choice.enabled && ui.is_enabled();
        let ink = if !enabled {
            theme::off_ink(ui)
        } else if choice.on {
            p.accent_text_on(p.selected)
        } else {
            p.secondary
        };
        let text = ui.painter().layout_no_wrap(choice.label.to_owned(), self.font_of(choice.on), ink);
        let size = vec2(width.unwrap_or(text.size().x + 2. * self.pad), self.height);
        let (rect, response) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
        let fill = if choice.on {
            p.selected
        } else if enabled && response.hovered() {
            p.hover
        } else {
            Color32::TRANSPARENT
        };
        crate::chrome::squircle_filled(ui.painter(), rect, theme::CONTROL, fill);
        focus_ring(ui, rect, &response);
        ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).galley(rect.center() - text.size() * 0.5, text, ink);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, choice.on, choice.name));
        if choice.tip.is_empty() { response } else { response.on_hover_text(choice.tip).on_disabled_hover_text(choice.tip) }
    }
}

/// [`Pick::show`] for a value of your own. True when it changed.
pub fn pick_value<T: Copy + PartialEq>(ui: &mut Ui, look: Pick, value: &mut T, choices: &[(T, &str, &str)]) -> bool {
    let choices: Vec<_> = choices.iter().map(|&(v, label, tip)| Choice::new(v, label, *value == v).tip(tip)).collect();
    match look.show(ui, &choices) {
        Some(next) if next != *value => {
            *value = next;
            true
        }
        _ => false,
    }
}

/// The edge of an own control the keyboard is on.
pub(crate) fn focus_ring(ui: &Ui, rect: Rect, response: &Response) {
    if response.has_focus() {
        crate::chrome::squircle_stroke(ui.painter(), rect, theme::CONTROL, Stroke::new(1., palette().focus_text()));
    }
}

/// `Ui::add_enabled`, where a button you cannot click is only a thin line (owner, 2026-12-23). egui
/// itself only fades it, box and all.
pub fn add_enabled(ui: &mut Ui, enabled: bool, widget: impl egui::Widget) -> Response {
    if enabled {
        return ui.add(widget);
    }
    let old = ui.visuals().widgets.inactive;
    off_look(ui);
    let response = ui.add_enabled(false, widget);
    ui.visuals_mut().widgets.inactive = old;
    response
}

/// `Ui::add_enabled_ui` with the same look for the buttons in it.
pub fn enabled_ui<R>(ui: &mut Ui, enabled: bool, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    ui.add_enabled_ui(enabled, |ui| {
        if !enabled {
            off_look(ui);
        }
        add(ui)
    })
}

fn off_look(ui: &mut Ui) {
    // A menu row has no box and no line, on or off. The test helper's light paper keeps its own.
    if ui.visuals().dark_mode && ui.visuals().widgets.inactive.weak_bg_fill != Color32::TRANSPARENT {
        let inactive = &mut ui.visuals_mut().widgets.inactive;
        inactive.weak_bg_fill = Color32::TRANSPARENT;
        // egui fades the line by half.
        inactive.bg_stroke.color = palette().selected;
    }
}

/// A button that is on or off, such as Loop: the border of a normal button, lit while it is on.
pub fn toggle<'a>(on: bool, label: impl Into<RichText>) -> egui::Button<'a> {
    let label: RichText = label.into();
    if !on {
        return egui::Button::new(label).selected(false);
    }
    let (fill, _, ink) = crate::ribbon::active_face(&palette());
    egui::Button::new(label.color(ink)).selected(true).fill(fill).stroke(Stroke::new(1., ink))
}

/// A button of the toolbar with only an icon, lit like every other one while it is on.
pub fn icon_toggle(ui: &mut Ui, icon: &str, size: egui::Vec2, icon_size: f32, on: bool) -> Response {
    let p = palette();
    let (fill, edge, lit) = crate::ribbon::active_face(&p);
    let response = crate::chrome::icon_button(ui, icon, size, icon_size, Color32::TRANSPARENT, fill, on, if on { lit } else { p.secondary });
    if on && ui.is_enabled() {
        crate::chrome::squircle_stroke(ui.painter(), response.rect.shrink(2.), theme::CONTROL, edge);
    }
    response
}

/// `button` lit like the tools of the toolbar while it is `on`. While it is off, egui draws the
/// outline, which follows the mouse and the keyboard: a set `stroke` would replace that.
pub fn lit(button: egui::Button<'_>, on: bool) -> egui::Button<'_> {
    let (fill, edge, _) = crate::ribbon::active_face(&palette());
    if on { button.fill(fill).stroke(edge) } else { button.fill(Color32::TRANSPARENT) }
}

/// The width the two tabs of the bottom panel take from the lane names' column.
pub fn panel_tabs_width(names_w: f32) -> f32 {
    names_w - 25.
}

/// The two tabs of the bottom panel, Volume (or Velocity) and Mixer, in `area`. They look the same
/// and stand in the same corner whichever is open. Returns the one you clicked: true for the Mixer.
pub fn panel_tabs(ui: &Ui, painter: &egui::Painter, area: Rect, lane: (&str, &str), mixer_on: bool) -> Option<bool> {
    painter.rect_filled(area, theme::RADIUS_SMALL, palette().chrome);
    let width = (area.width() - 6.) / 2.;
    let mut picked = None;
    for (i, (name, tip)) in [lane, ("Mixer", "The mixer in this panel")].into_iter().enumerate() {
        let tab = Rect::from_min_size(area.min + vec2(2. + i as f32 * (width + 2.), 2.), vec2(width, area.height() - 4.));
        let on = (i == 1) == mixer_on;
        if panel_tab(ui, painter, tab, name, on).on_hover_text(tip).clicked() && !on {
            picked = Some(i == 1);
        }
    }
    picked
}

/// One of [`panel_tabs`].
pub fn panel_tab(ui: &Ui, painter: &egui::Painter, tab: Rect, name: &str, on: bool) -> Response {
    let p = palette();
    let response = ui.interact(tab, ui.scope_id().with(("panel-tab", name)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, name));
    if on {
        painter.rect_filled(tab, theme::RADIUS_SMALL, p.selected);
        painter.hline(tab.left() + 4. ..=tab.right() - 4., tab.bottom() - 1., Stroke::new(2., p.accent));
    } else if response.hovered() {
        painter.rect_filled(tab, theme::RADIUS_SMALL, p.hover);
    }
    let (font, ink) = if on { (theme::semibold(12.5), p.accent_text_on(p.selected)) } else { (egui::FontId::proportional(12.5), p.secondary) };
    painter.text(tab.center(), egui::Align2::CENTER_CENTER, name, font, ink);
    response
}

/// A slider: a filled line up to a round knob. `set` adds the steps, the unit or a name.
pub fn slider<Num: egui::emath::Numeric>(
    ui: &mut Ui,
    value: &mut Num,
    range: RangeInclusive<Num>,
    set: impl for<'a> FnOnce(egui::Slider<'a>) -> egui::Slider<'a>,
) -> Response {
    ui.scope(|ui| {
        // egui draws the line and the knob in one gray. It keeps the mouse, the keys and the
        // number; the line and the knob are drawn here.
        let visuals = ui.visuals_mut();
        visuals.handle_shape = egui::style::HandleShape::Circle;
        let widgets = &mut visuals.widgets;
        for state in [&mut widgets.noninteractive, &mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
            state.bg_fill = Color32::TRANSPARENT;
            state.fg_stroke.width = 0.;
        }
        let response = ui.add(set(egui::Slider::new(value, range.clone())));

        // The same places as in egui's slider, whose knob stays its radius inside both ends.
        let width = ui.spacing().slider_width;
        let left = if ui.layout().prefer_right_to_left() { response.rect.right() - width } else { response.rect.left() };
        let inset = ui.text_style_height(&egui::TextStyle::Body).max(ui.spacing().interact_size.y) / 2.5;
        let (lo, hi) = (range.start().to_f64(), range.end().to_f64());
        let part = if hi > lo { ((value.to_f64() - lo) / (hi - lo)).clamp(0., 1.) as f32 } else { 0. };
        let track = Rect::from_center_size(pos2(left + width * 0.5, response.rect.center().y), vec2(width, 4.));
        let ink = if ui.is_enabled() { palette().accent_mark() } else { palette().text };
        let look = if response.has_focus() { Knob::Keyboard } else { Knob::mouse(response.hovered() || response.dragged()) };
        paint_slider(ui.painter(), track, left + inset + part * (width - 2. * inset), ink, look);
        response
    })
    .inner
}

/// How the knob of a slider stands out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Knob {
    Rest,
    /// Under the mouse: a little bigger.
    Hot,
    /// The keyboard is on it: bigger, with a light edge.
    Keyboard,
}

impl Knob {
    pub(crate) fn mouse(hot: bool) -> Knob {
        if hot { Knob::Hot } else { Knob::Rest }
    }
}

/// The line of a slider, filled up to its round knob.
pub(crate) fn paint_slider(painter: &egui::Painter, track: Rect, knob_x: f32, ink: Color32, knob: Knob) {
    let p = palette();
    painter.rect_filled(track, theme::RADIUS_MARK, p.major);
    painter.rect_filled(track.with_max_x(knob_x), theme::RADIUS_MARK, ink);
    let edge = if knob == Knob::Keyboard { Stroke::new(1.5, p.text) } else { Stroke::new(1.2, p.canvas) };
    painter.circle(pos2(knob_x, track.center().y), if knob == Knob::Rest { 5.5 } else { 6.5 }, ink, edge);
}

/// Where a small arrow points.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

/// The one small arrow of the app: two thin lines (owner, 2026-12-23).
pub fn paint_arrow(painter: &egui::Painter, c: egui::Pos2, way: Way, ink: Color32) {
    let (side, tip) = match way {
        Way::Up => (vec2(4., 0.), vec2(0., -2.)),
        Way::Down => (vec2(4., 0.), vec2(0., 2.)),
        Way::Left => (vec2(0., 4.), vec2(-2., 0.)),
        Way::Right => (vec2(0., 4.), vec2(2., 0.)),
    };
    for end in [c - side - tip, c + side - tip] {
        painter.line_segment([end, c + tip], Stroke::new(1.4, ink));
    }
}

/// The small arrow as a part of a button: `Button::new((text, arrow(Way::Down, ink)))`.
pub fn arrow(way: Way, ink: Color32) -> egui::Atom<'static> {
    egui::Atom::paint(vec2(9., 9.), move |ui: &Ui, args| paint_arrow(ui.painter(), args.rect.center(), way, ink))
}

/// A small button that opens a list.
pub fn list_button(ui: &mut Ui, label: &str) -> Response {
    let ink = if ui.is_enabled() { palette().text } else { theme::off_ink(ui) };
    let response = ui.add(egui::Button::new((label, arrow(Way::Down, ink))).small());
    named_list(ui, &response, label);
    response
}

/// The name of a button that opens a list, for a screen reader.
pub fn named_list(ui: &Ui, response: &Response, label: &str) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), format!("{label} ▾")));
}

fn combo_arrow(ui: &Ui, rect: Rect, visuals: &egui::style::WidgetVisuals, _open: bool) {
    paint_arrow(ui.painter(), rect.center(), Way::Down, visuals.fg_stroke.color);
}

/// A drop-down with the small arrow.
pub fn combo<'a>(id: impl egui::AsIdSalt) -> egui::ComboBox<'a> {
    egui::ComboBox::from_id_salt(id).icon(combo_arrow)
}

/// [`combo`] with its name beside it.
pub fn combo_label<'a>(label: impl egui::IntoAtoms<'a>) -> egui::ComboBox<'a> {
    egui::ComboBox::from_label(label).icon(combo_arrow)
}

/// The arrow of a `CollapsingHeader`: right while it is folded, down while it is open.
pub fn fold_arrow(ui: &mut Ui, open: f32, response: &Response) {
    let ink = ui.style().interact(response).fg_stroke.color;
    paint_arrow(ui.painter(), response.rect.center(), if open > 0.5 { Way::Down } else { Way::Right }, ink);
}

/// `Ui::menu_button` with the small arrow when it sits inside another menu.
pub fn submenu<R>(ui: &mut Ui, label: impl Into<egui::WidgetText>, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<Option<R>> {
    if !egui::containers::menu::is_in_menu(ui) {
        return ui.menu_button(label.into(), add);
    }
    let (response, inner) = submenu_button(ui, label.into()).ui(ui, add);
    egui::InnerResponse::new(inner.map(|i| i.inner), response)
}

/// A menu row that opens another menu, with the small arrow at its right.
pub fn submenu_button<'a>(ui: &Ui, label: impl egui::IntoAtoms<'a>) -> egui::containers::menu::SubMenuButton<'a> {
    let ink = if ui.is_enabled() { palette().text } else { theme::off_ink(ui) };
    egui::containers::menu::SubMenuButton::from_button(egui::Button::new(label).right_text(arrow(Way::Right, ink)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    fn harness<'a>(add: impl FnMut(&mut Ui) + 'a) -> Harness<'a> {
        let mut harness = Harness::builder().with_size(vec2(420., 260.)).with_context_setup(theme::apply).build_ui(add);
        harness.run_steps(3);
        harness
    }

    fn shapes(harness: &Harness<'_>) -> Vec<egui::Shape> {
        fn flat(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
            match shape {
                egui::Shape::Vec(all) => all.iter().for_each(|s| flat(s, out)),
                other => out.push(other.clone()),
            }
        }
        let mut out = Vec::new();
        harness.output().shapes.iter().for_each(|c| flat(&c.shape, &mut out));
        out
    }

    /// The fills and the lines painted with their middle inside `area`.
    fn faces(harness: &Harness<'_>, area: Rect) -> (Vec<Color32>, Vec<Color32>) {
        let (mut fills, mut lines) = (Vec::new(), Vec::new());
        let mut add = |bounds: Rect, fill: Color32, line: Color32, width: f32| {
            if area.expand(1.).contains_rect(bounds) && bounds.width() > 12. {
                fills.extend((fill.a() > 0).then_some(fill));
                lines.extend((width > 0. && line.a() > 0).then_some(line));
            }
        };
        for shape in shapes(harness) {
            match &shape {
                // The panel behind a control that is alone in it.
                egui::Shape::Rect(r) if r.fill == palette().panel => {}
                egui::Shape::Rect(r) => add(r.rect, r.fill, r.stroke.color, r.stroke.width),
                egui::Shape::Path(p) => {
                    let line = if let egui::epaint::ColorMode::Solid(color) = p.stroke.color { color } else { Color32::TRANSPARENT };
                    add(Rect::from_points(&p.points), p.fill, line, p.stroke.width);
                }
                _ => {}
            }
        }
        (fills, lines)
    }

    /// The knob: its place and color. egui's own knob is there too, but invisible.
    fn knob(harness: &Harness<'_>) -> (egui::Pos2, Color32) {
        let circles = shapes(harness).into_iter().filter_map(|s| match s {
            egui::Shape::Circle(c) if c.fill.a() > 0 || c.stroke.width > 0. => Some((c.center, c.fill)),
            _ => None,
        });
        let circles: Vec<_> = circles.collect();
        assert_eq!(circles.len(), 1, "one knob: {circles:?}");
        circles[0]
    }

    /// Owner, 2026-12-23: a blue line filled up to a round knob on every slider.
    #[test]
    fn a_slider_is_filled_up_to_its_knob() {
        let p = palette();
        for layout in [egui::Layout::left_to_right(egui::Align::Center), egui::Layout::right_to_left(egui::Align::Center)] {
            for value in [5, 40, 100] {
                let mut value = value;
                let harness = harness(move |ui| {
                    ui.with_layout(layout, |ui| slider(ui, &mut value, 5..=100, |s| s.text("Volume").suffix("%")));
                });
                let area = harness.get_by_role(egui::accesskit::Role::Slider).rect();
                let (at, ink) = knob(&harness);
                assert_eq!(ink, p.accent_mark());
                assert!(area.contains(at), "the knob {at:?} sits on the slider {area:?}");
                let part = (at.x - area.left()) / area.width();
                let want = (value - 5) as f32 / 95.;
                assert!((part - want).abs() < 0.09, "{value} is at {part:.2}, not {want:.2}");
                let filled = shapes(&harness).into_iter().find_map(|s| match s {
                    egui::Shape::Rect(r) if r.fill == p.accent_mark() => Some(r.rect),
                    _ => None,
                });
                assert_eq!(filled.expect("a filled line").right(), at.x);
            }
        }
    }

    #[test]
    fn a_slider_still_follows_the_mouse_and_the_keys() {
        let value = std::cell::Cell::new(0);
        let mut harness = harness(|ui| {
            let mut v = value.get();
            slider(ui, &mut v, 0..=100, |s| s.text("Volume"));
            value.set(v);
        });
        let area = harness.get_by_role(egui::accesskit::Role::Slider).rect();
        harness.drag_at(area.center());
        harness.run_steps(2);
        harness.drop_at(area.center());
        harness.run_steps(2);
        assert_eq!(value.get(), 50);
        harness.get_by_role(egui::accesskit::Role::Slider).focus();
        harness.run_steps(2);
        harness.key_press(egui::Key::ArrowRight);
        harness.run_steps(2);
        assert!(value.get() > 50, "the arrow key moves it: {}", value.get());
    }

    /// Owner, 2026-12-23: a button you cannot click is only a thin line.
    #[test]
    fn a_button_you_cannot_click_is_only_a_line() {
        for enabled in [true, false] {
            let harness = harness(move |ui| {
                ui.vertical(|ui| {
                    crate::chrome::primary_button(ui, "Primary", enabled);
                    crate::chrome::secondary_button(ui, "Secondary", enabled);
                    crate::chrome::danger_button(ui, "Danger", true, enabled);
                    add_enabled(ui, enabled, egui::Button::new("Plain"));
                    enabled_ui(ui, enabled, |ui| list_button(ui, "List"));
                    add_enabled(ui, enabled, toggle(false, "Loop"));
                    let reason = (!enabled).then_some("No sample");
                    crate::browser_preview::button(ui, "Assign", vec2(120., 26.), crate::browser_preview::Style::Assign, reason, "");
                });
            });
            for name in ["Primary", "Secondary", "Danger", "Plain", "List ▾", "Loop", "Assign"] {
                let (fills, lines) = faces(&harness, harness.get_by_label(name).rect());
                assert_eq!(!fills.is_empty(), enabled, "{name}, enabled {enabled}: {fills:?}");
                assert!(enabled || lines.len() == 1, "{name}: one thin line, {lines:?}");
            }
        }
    }

    #[test]
    fn a_menu_row_you_cannot_click_has_no_line() {
        let mut harness = harness(|ui| {
            ui.menu_button("Menu", |ui| {
                theme::menu(ui);
                add_enabled(ui, false, egui::Button::new("Off row"));
            });
        });
        harness.get_by_label("Menu").click();
        harness.run_steps(4);
        let (fills, lines) = faces(&harness, harness.get_by_label("Off row").rect());
        assert!(fills.is_empty() && lines.is_empty(), "{fills:?} {lines:?}");
    }

    /// Owner, 2026-12-23: one frame around all choices, so the ones that are off look clickable too.
    #[test]
    fn one_frame_holds_all_choices() {
        let p = palette();
        let value = std::cell::Cell::new(1);
        let mut harness = harness(|ui| {
            let mut v = value.get();
            pick_value(ui, Pick::ROW, &mut v, &[(1, "Merge", ""), (2, "Append", ""), (3, "Replace", "")]);
            value.set(v);
        });
        let all = ["Merge", "Append", "Replace"].map(|name| harness.get_by_label(name).rect());
        let frame = shapes(&harness).into_iter().find_map(|s| match s {
            egui::Shape::Rect(r) if r.fill == p.canvas && r.stroke.color == p.border => Some(r.rect),
            _ => None,
        });
        let frame = frame.expect("a frame");
        assert!(all.iter().all(|r| frame.contains_rect(*r)), "{frame:?} holds {all:?}");
        assert_eq!(faces(&harness, all[0]).0, [p.selected]);
        assert!(faces(&harness, all[1]).0.is_empty());
        harness.get_by_label("Append").click();
        harness.run_steps(2);
        assert_eq!(value.get(), 2);
        // The keyboard shows where it is, and Space picks.
        harness.get_by_label("Replace").focus();
        harness.run_steps(2);
        assert_eq!(faces(&harness, all[2]).1, [p.focus_text()]);
        harness.key_press(egui::Key::Space);
        harness.run_steps(2);
        assert_eq!(value.get(), 3);
    }

    /// Beside a text in a row that wraps, such as the tilt of the spectrum.
    #[test]
    fn choices_that_do_not_fit_go_to_the_next_line() {
        for (room, wraps) in [(300., false), (170., true), (90., true)] {
            let harness = harness(move |ui| {
                ui.set_max_width(room);
                ui.horizontal_wrapped(|ui| {
                    ui.label("A4 440.0 Hz");
                    pick_value(ui, Pick::SMALL, &mut 0, &[(0, "Flat", ""), (3, "+3", ""), (4, "+4.5", "")]);
                });
                ui.horizontal_wrapped(|ui| pick_value(ui, Pick::SMALL, &mut 0, &[(0, "Alone", "")]));
            });
            let rect = |name: &str| harness.get_by_label(name).rect();
            assert_eq!(rect("Flat").top() > rect("A4 440.0 Hz").bottom(), wraps, "{room}");
            assert_eq!(rect("Flat").top(), rect("+4.5").top(), "the choices stay together");
            assert!(rect("Alone").top() - rect("Flat").bottom() < 16., "no empty line before it");
        }
    }

    #[test]
    fn choices_of_one_width_fill_it() {
        let harness = harness(|ui| {
            Pick::SMALL.width(300.).show(ui, &[Choice::new(1, "Soft", true), Choice::new(2, "Normal", false), Choice::new(3, "Drum", false)]);
        });
        let all = ["Soft", "Normal", "Drum"].map(|name| harness.get_by_label(name).rect());
        assert!((all[2].right() - all[0].left() - 292.).abs() < 0.5, "{all:?}");
        assert!(all.iter().all(|r| (r.width() - all[0].width()).abs() < 0.1), "{all:?}");
    }

    #[test]
    fn a_button_that_is_on_or_off_always_has_a_border() {
        for on in [false, true] {
            let harness = harness(move |ui| {
                ui.add(toggle(on, "Loop"));
            });
            let (fills, lines) = faces(&harness, harness.get_by_label("Loop").rect());
            assert_eq!((fills.len(), lines.len()), (1, 1), "on {on}: {fills:?} {lines:?}");
            assert_eq!(lines[0] == crate::ribbon::active_face(&palette()).2, on, "lit only while on");
        }
    }
}
