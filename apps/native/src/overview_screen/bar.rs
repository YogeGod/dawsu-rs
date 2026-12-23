//! The bar over the picture: the way back to the songs, the playhead buttons, what the marks mean,
//! the zoom, and which difficulty is heard.

use super::{Ask, State, listen, view};
use crate::map_scene::paint;
use crate::theme::{self, Palette};
use dawsu_application::Application;
use eframe::egui::{self, Color32, RichText, Sense, Stroke, pos2, vec2};
use std::path::Path;

/// The volume colors by name, each with a volume that has it (`timeline::overview_colour`) and its
/// range (OD3, SD4).
pub(crate) const LEGEND: [(i32, &str, &str); 3] = [(20, "Soft", "Volume below 45%"), (60, "Medium", "Volume 45% to 74%"), (100, "Loud", "Volume 75% and up")];
/// Goes back to the songs.
const SONGS: &str = "Songs";
/// The room the legend needs at the bar's right.
const LEGEND_W: f32 = 430.0;

pub(super) fn show(
    ui: &mut egui::Ui,
    app: &mut Application,
    st: &mut State,
    follow: &mut crate::follow_ui::FollowState,
    title: &str,
    anchor: Option<&Path>,
) -> Option<Ask> {
    let p = theme::palette();
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, p.chrome);
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, p.border));
    let mut ask = None;
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_space(12.0);
        if songs_button(ui, &p) {
            ask = Some(Ask::Songs);
        }
        let (at, _) = ui.allocate_exact_size(vec2(12.0, 16.0), Sense::hover());
        crate::chrome::draw(ui, "ChevronRight", at.center(), 12.0, p.muted);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(12.0);
            let name = |path: &Path| super::integrity::name_of(&app.mapset_overview().rows, path);
            let anchor_name = anchor.map(name).unwrap_or_default();
            ask = listen::header(ui, app, &app.mapset_overview().rows, anchor, &anchor_name).or(ask.take());
            divider(ui, &p);
            zoom(ui, st, &p);
            divider(ui, &p);
            if ui.available_width() > LEGEND_W + 330.0 {
                legend(ui, &p);
                divider(ui, &p);
            } else {
                ui.label(RichText::new("Colors").size(12.0).color(p.muted)).on_hover_ui(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| legend(ui, &p));
                });
            }
            // The editor ribbon's own playhead group: Follow (amber while suspended), Centre, Return
            // on stop, on the shared preferences.
            let group = vec2(96.0, 30.0);
            ui.allocate_ui_with_layout(group, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                crate::transport::playhead_group_compact(ui, app, follow, true);
            });
            crate::status::skin_sounds_sign(ui, app);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(title).font(theme::semibold(14.0)).color(p.text)).truncate().selectable(false));
            });
        });
    });
    ask
}

fn songs_button(ui: &mut egui::Ui, p: &Palette) -> bool {
    let text = ui.painter().layout_no_wrap(SONGS.to_owned(), theme::medium(14.0), p.secondary);
    let (rect, response) = ui.allocate_exact_size(vec2(text.size().x + 38.0, 28.0), Sense::CLICK);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, SONGS));
    if response.hovered() {
        crate::chrome::squircle_filled(ui.painter(), rect, theme::CONTROL, p.hover);
    }
    let ink = if response.hovered() { p.text } else { p.secondary };
    crate::chrome::draw(ui, "House", pos2(rect.left() + 15.0, rect.center().y), 15.0, ink);
    ui.painter().galley_with_override_text_color(pos2(rect.left() + 30.0, rect.center().y - text.size().y * 0.5), text, ink);
    response.on_hover_text("Back to your songs (Esc)").clicked()
}

fn divider(ui: &mut egui::Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 20.0), Sense::hover());
    ui.painter().vline(rect.center().x, rect.y_range(), Stroke::new(1.0, p.border));
}

/// − 1.0× +, right to left. The number shows the whole song again.
fn zoom(ui: &mut egui::Ui, st: &mut State, p: &Palette) {
    let zoom = st.view_target().zoom;
    let mut to = None;
    let step = |ui: &mut egui::Ui, icon: &str, label: &str, on: bool| {
        let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
        super::button::icon(ui, rect, egui::Id::unique(("overview-zoom", label)), icon, label, on, p).on_hover_text(label).clicked()
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if step(ui, "ZoomIn", "Zoom in", zoom < view::MAX_ZOOM) {
            to = Some(zoom * BUTTON_STEP);
        }
        let (rect, response) = ui.allocate_exact_size(vec2(42.0, 28.0), Sense::CLICK);
        let text = format!("{zoom:.1}×");
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
        if response.hovered() {
            crate::chrome::squircle_filled(ui.painter(), rect, theme::CONTROL, p.hover);
        }
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, &text, egui::FontId::monospace(12.0), p.text);
        if response.on_hover_text("Show the whole song • Ctrl+wheel zooms at the pointer").clicked() {
            to = Some(view::MIN_ZOOM);
        }
        if step(ui, "ZoomOut", "Zoom out", zoom > view::MIN_ZOOM) {
            to = Some(zoom / BUTTON_STEP);
        }
    });
    if let Some(zoom) = to {
        let mut target = st.view_target();
        target.set_zoom(zoom);
        st.glide_to(ui, target);
    }
}

/// One press of a zoom button.
const BUTTON_STEP: f32 = 1.5;

/// What every mark means, right to left.
fn legend(ui: &mut egui::Ui, p: &Palette) {
    ui.spacing_mut().item_spacing.x = 5.0;
    let word = |ui: &mut egui::Ui, text: &str, tip: &str, mark: &dyn Fn(&egui::Painter, egui::Pos2)| {
        ui.label(RichText::new(text).size(12.0).color(p.secondary)).on_hover_text(tip);
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
        mark(ui.painter(), rect.center());
        ui.add_space(4.0);
    };
    word(ui, "Object", "An object after the last hitsound", &|painter, at| {
        painter.circle_filled(at, 3.0, p.muted);
    });
    word(ui, "Different", "Only this difficulty has this hitsound", &|painter, at| {
        paint::diamond(painter, at, 5.5, Color32::TRANSPARENT, Stroke::new(1.3, p.warning));
        paint::diamond(painter, at, 2.2, p.warning, Stroke::NONE);
    });
    word(ui, "Missing", "The main difficulty has a hitsound here", &|painter, at| {
        paint::diamond(painter, at, 4.5, Color32::TRANSPARENT, Stroke::new(1.3, p.error));
    });
    for (volume, text, tip) in LEGEND.into_iter().rev() {
        word(ui, text, tip, &|painter, at| paint::diamond(painter, at, 4.5, crate::timeline::overview_colour(volume), Stroke::NONE));
    }
}
