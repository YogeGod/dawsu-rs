//! One look for each control (owner, 2026-12-23): rows where you pick one, buttons that are on or
//! off, sliders, drop-downs and the small arrows. A setting is a switch (`chrome::switch_row`); a
//! checkbox is only for ticking items in a list. `docs/DESIGN.md` has the rules.

use crate::theme::{self, palette};
use egui::{Color32, Rect, Response, RichText, Sense, Stroke, Ui, pos2, vec2};
use std::ops::RangeInclusive;

/// One choice in a [`Pick`] row.
pub struct Choice<'a, T> {
    value: T,
    label: &'a str,
    name: &'a str,
    tip: &'a str,
    on: bool,
    enabled: bool,
    icon: Option<egui::TextureId>,
}

impl<'a, T> Choice<'a, T> {
    pub fn new(value: T, label: &'a str, on: bool) -> Self {
        Choice { value, label, name: label, tip: "", on, enabled: true, icon: None }
    }

    /// The tip under the mouse, also while the choice is grayed out.
    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = tip;
        self
    }

    /// A picture before the label, in the ink of the label. The choices need a `width` for it.
    pub fn icon(mut self, icon: Option<egui::TextureId>) -> Self {
        self.icon = icon;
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
        crate::shape::squircle_filled(ui.painter(), rect, theme::CONTROL, fill);
        focus_ring(ui, rect, &response);
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let mut at = rect.center() - text.size() * 0.5;
        if let Some(icon) = choice.icon {
            at.x += 10.;
            let place = Rect::from_center_size(egui::pos2(at.x - 13., rect.center().y), vec2(14., 14.));
            painter.image(icon, place, Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)), ink);
        }
        painter.galley(at, text, ink);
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
pub fn focus_ring(ui: &Ui, rect: Rect, response: &Response) {
    if response.has_focus() {
        crate::shape::squircle_stroke(ui.painter(), rect, theme::CONTROL, Stroke::new(1., palette().focus_text()));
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

/// A lit workspace button: a wash of the accent, its edge, and the accent for its icon and text,
/// which reads on that wash in every color scheme.
pub fn active_face(p: &theme::Palette) -> (Color32, Stroke, Color32) {
    if *p == theme::DARK {
        return (Color32::from_rgb(24, 52, 65), Stroke::new(1., Color32::from_rgb(47, 85, 104)), p.accent);
    }
    let fill = p.canvas.lerp_to_gamma(p.accent_mark(), 0.3);
    let ink = p.accent_text_on(fill);
    (fill, Stroke::new(1., fill.lerp_to_gamma(ink, 0.5)), ink)
}

/// A button that is on or off, such as Loop: the border of a normal button, lit while it is on.
pub fn toggle<'a>(on: bool, label: impl Into<RichText>) -> egui::Button<'a> {
    let label: RichText = label.into();
    if !on {
        return egui::Button::new(label).selected(false);
    }
    let (fill, _, ink) = active_face(&palette());
    egui::Button::new(label.color(ink)).selected(true).fill(fill).stroke(Stroke::new(1., ink))
}

/// `button` lit like the tools of the toolbar while it is `on`. While it is off, egui draws the
/// outline, which follows the mouse and the keyboard: a set `stroke` would replace that.
pub fn lit(button: egui::Button<'_>, on: bool) -> egui::Button<'_> {
    let (fill, edge, _) = active_face(&palette());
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
pub enum Knob {
    Rest,
    /// Under the mouse: a little bigger.
    Hot,
    /// The keyboard is on it: bigger, with a light edge.
    Keyboard,
}

impl Knob {
    pub fn mouse(hot: bool) -> Knob {
        if hot { Knob::Hot } else { Knob::Rest }
    }
}

/// The line of a slider, filled up to its round knob.
pub fn paint_slider(painter: &egui::Painter, track: Rect, knob_x: f32, ink: Color32, knob: Knob) {
    let p = palette();
    painter.rect_filled(track, theme::RADIUS_MARK, p.major);
    painter.rect_filled(track.with_max_x(knob_x), theme::RADIUS_MARK, ink);
    let edge = if knob == Knob::Keyboard { Stroke::new(1.5, p.text) } else { Stroke::new(1.2, p.canvas) };
    painter.circle(pos2(knob_x, track.center().y), if knob == Knob::Rest { 5.5 } else { 6.5 }, ink, edge);
}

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
