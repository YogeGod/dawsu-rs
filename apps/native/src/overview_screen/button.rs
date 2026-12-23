//! The Overview's painted buttons. They never take keyboard focus: a focused button would take
//! Up, Down, Enter and Space from the screen's own keys.

use crate::theme::{self, Palette};
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Response, Sense, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    /// The one main action.
    Primary,
    /// An action over the picture or in a row.
    Plain,
    /// A switch that is on.
    On,
}

pub(crate) struct Button<'a> {
    pub(crate) icon: Option<&'a str>,
    pub(crate) text: &'a str,
    /// The screen reader's name, when the text alone does not say enough.
    pub(crate) label: Option<&'a str>,
    pub(crate) style: Style,
    pub(crate) enabled: bool,
    pub(crate) height: f32,
}

impl<'a> Button<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self { icon: None, text, label: None, style: Style::Plain, enabled: true, height: theme::BUTTON_H }
    }

    fn font(&self) -> FontId {
        theme::semibold(if self.height < 28.0 { 12.0 } else { 13.0 })
    }

    fn pad(&self) -> f32 {
        if self.height < 28.0 { 9.0 } else { 13.0 }
    }

    fn icon_w(&self) -> f32 {
        if self.icon.is_some() { 21.0 } else { 0.0 }
    }

    pub(crate) fn width(&self, ui: &egui::Ui) -> f32 {
        let text = ui.painter().layout_no_wrap(self.text.to_owned(), self.font(), Color32::WHITE).size().x;
        (text + self.icon_w() + 2.0 * self.pad()).ceil()
    }

    /// Draws the button with its top left corner at `at`.
    pub(crate) fn show(&self, ui: &egui::Ui, id: egui::Id, at: Pos2, p: &Palette) -> Response {
        let rect = Rect::from_min_size(at, vec2(self.width(ui), self.height));
        let response = ui.interact(rect, id, if self.enabled { Sense::CLICK } else { Sense::hover() });
        let label = self.label.unwrap_or(self.text);
        response.widget_info(|| match self.style {
            Style::On => egui::WidgetInfo::selected(egui::Role::Button, self.enabled, true, label),
            _ => egui::WidgetInfo::labeled(egui::Role::Button, self.enabled, label),
        });
        let over = self.enabled && response.hovered();
        let fill = match self.style {
            _ if !self.enabled => Color32::TRANSPARENT,
            Style::Primary if over => p.focus,
            Style::Primary => p.accent,
            Style::On => p.chrome.lerp_to_gamma(p.accent, if over { 0.34 } else { 0.26 }),
            Style::Plain if over => p.hover,
            Style::Plain => p.control,
        };
        let ink = match self.style {
            _ if !self.enabled => p.disabled,
            Style::Primary => crate::schemes::readable_ink(fill, &[p.accent_ink, Color32::WHITE, Color32::BLACK]),
            Style::On => crate::schemes::text_on(p.accent, fill),
            Style::Plain => p.text,
        };
        if self.enabled {
            crate::chrome::squircle_filled(ui.painter(), rect, theme::CONTROL, fill);
        } else {
            crate::chrome::off_edge(ui, rect);
        }
        if let Some(icon) = self.icon {
            crate::chrome::draw(ui, icon, pos2(rect.left() + self.pad() + 7.0, rect.center().y), 15.0, ink);
        }
        let text = pos2(rect.left() + self.pad() + self.icon_w(), rect.center().y);
        ui.painter().text(text, egui::Align2::LEFT_CENTER, self.text, self.font(), ink);
        response
    }
}

/// A square button with an icon alone; `label` names it for screen readers.
pub(crate) fn icon(ui: &egui::Ui, rect: Rect, id: egui::Id, name: &str, label: &str, enabled: bool, p: &Palette) -> Response {
    let response = ui.interact(rect, id, if enabled { Sense::CLICK } else { Sense::hover() });
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if enabled && response.hovered() {
        crate::chrome::squircle_filled(ui.painter(), rect, theme::CONTROL, p.hover);
    }
    crate::chrome::draw(ui, name, rect.center(), 15.0, if enabled { p.secondary } else { p.disabled });
    response
}

#[test]
fn a_button_that_is_off_takes_no_click_and_none_takes_focus() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let p = theme::palette();
        let off = Button { enabled: false, ..Button::new("Off") }.show(ui, egui::Id::unique("off"), pos2(10.0, 10.0), &p);
        assert!(!off.sense.senses_click());
        for style in [Style::Primary, Style::Plain, Style::On] {
            let on = Button { style, ..Button::new("On") }.show(ui, egui::Id::unique(("on", style as u8)), pos2(10.0, 60.0), &p);
            assert!(on.sense.senses_click() && !on.sense.is_focusable());
        }
    });
    out.textures_delta.clear();
}
