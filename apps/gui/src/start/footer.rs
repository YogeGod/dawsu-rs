//! The line under the song list: the setup steps, the drop hint and the keys.

use super::setup::{Setup, Step, setup_checklist};
use crate::overview_screen::button::Button;
use crate::theme::Palette;
use eframe::egui::{self, Align2, FontId, Popup, PopupCloseBehavior, Rect, RichText, Sense, pos2, vec2};

pub(super) const HEIGHT: f32 = 32.0;
const KEYS: &str = "↑↓ Browse · Space Listen · Enter Open";
const DROP: &str = "Or drop an .osu, .osz or folder anywhere";

/// What the line asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ask {
    /// A setup step's action (`Step::action`).
    Step(&'static str),
    /// Hide the setup steps for good.
    Dismiss,
}

pub(super) fn show(ui: &mut egui::Ui, rect: Rect, setup: &Setup<'_>, dismissed: bool, busy: bool, p: &Palette) -> Option<Ask> {
    ui.painter().rect_filled(rect, 0.0, p.chrome);
    let mut left = rect.left() + 16.0;
    let mut ask = None;
    let (visible, done, steps) = setup_checklist(setup, dismissed);
    if visible {
        let text = format!("Setup {done} of {}", steps.len());
        let button = Button { height: 24.0, ..Button::new(&text) };
        let response = button.show(ui, egui::Id::unique("song-list-setup"), pos2(left, rect.center().y - 12.0), p);
        left = response.rect.right() + 14.0;
        Popup::menu(&response).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(300.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            for step in &steps {
                if line(ui, step, !busy && !(step.id == "first-map" && step.done), p) {
                    ask = Some(Ask::Step(step.action));
                }
            }
            if crate::chrome::secondary_button(ui, "Dismiss", true).on_hover_text("Hides these steps; everything stays in Preferences").clicked() {
                ask = Some(Ask::Dismiss);
            }
            if ask.is_some() {
                ui.close();
            }
        });
    }
    let font = || FontId::proportional(12.0);
    let hint = ui.painter().text(pos2(left, rect.center().y), Align2::LEFT_CENTER, DROP, font(), p.secondary);
    let keys = ui.painter().layout_no_wrap(KEYS.to_owned(), font(), p.muted);
    if hint.right() + keys.size().x + 40.0 < rect.right() {
        ui.painter().galley(pos2(rect.right() - 16.0 - keys.size().x, rect.center().y - keys.size().y * 0.5), keys, p.muted);
    }
    ask
}

fn line(ui: &mut egui::Ui, step: &Step, enabled: bool, p: &Palette) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), if enabled { Sense::click() } else { Sense::hover() });
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, format!("{}: {}", step.label, step.state)));
    if enabled && response.hovered() {
        crate::chrome::squircle_filled(ui.painter(), rect, crate::theme::CONTROL, p.hover);
    }
    let at = pos2(rect.left() + 15.0, rect.center().y);
    if step.done {
        ui.painter().circle_filled(at, 8.0, p.accent);
        crate::chrome::draw(ui, "Check", at, 11.0, p.accent_ink);
    } else {
        ui.painter().circle_stroke(at, 7.25, egui::Stroke::new(1.5, p.muted));
    }
    let area = Rect::from_min_max(pos2(rect.left() + 32.0, rect.top()), rect.max - vec2(8.0, 0.0));
    let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(step.id).max_rect(area).layout(egui::Layout::left_to_right(egui::Align::Center)));
    ui.add(egui::Label::new(RichText::new(step.label).family(crate::theme::semi_family()).color(p.text)).selectable(false));
    ui.add(egui::Label::new(RichText::new(&step.detail).size(12.0).color(p.muted)).truncate().selectable(false));
    response.on_hover_text(&step.detail).clicked()
}
