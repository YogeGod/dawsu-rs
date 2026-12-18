//! Keep the editing action clear of the variable-width listening and volume controls.
use super::{Ask, LEGEND, State, listen, openable, rows, view, volume_header, volume_lane};
use dawsu_application::Application;
use eframe::egui::{self, Sense, vec2};
use std::path::Path;

pub(super) fn show(ui: &mut egui::Ui, app: &mut Application, st: &mut State, follow: &mut crate::follow_ui::FollowState, anchor: Option<&Path>) -> Option<Ask> {
    let p = crate::theme::palette();
    let ov = app.mapset_overview();
    let anchor_name = ov
        .rows
        .iter()
        .find(|r| Some(r.path.as_path()) == anchor)
        .map_or_else(|| anchor.and_then(|a| a.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), |r| r.version.clone());
    let mut ask = None;
    // At narrow widths give the edit cue and zoom their own row above the legend.
    let wide = ui.available_width() >= 1500.0;
    if !wide {
        ui.horizontal(|ui| {
            ui.set_height(32.0);
            ui.add_space(8.0);
            ask = edit_action(ui, app, st);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.0);
                zoom_control(ui, st);
            });
        });
    }
    let mut inline = true;
    ui.horizontal(|ui| {
        ui.set_height(32.0);
        ui.add_space(8.0);
        if wide {
            // Leave room for Undo and Redo when a volume lane unfolds.
            ui.spacing_mut().item_spacing.x = 4.0;
            ask = edit_action(ui, app, st);
            ui.add_space(8.0);
        }
        ask = listen::header(ui, app, &app.mapset_overview().rows, anchor, &anchor_name).or(ask.take());
        ui.add_space(8.0);
        // The editor ribbon's own playhead group: Follow (amber while suspended), Centre, Return
        // on stop, on the shared preferences.
        crate::transport::playhead_group_compact(ui, app, follow, true);
        ui.add_space(8.0);
        for (volume, text) in LEGEND {
            let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().rect_filled(rect, crate::theme::RADIUS_MARK, crate::timeline::overview_colour(volume));
            ui.label(egui::RichText::new(text).size(11.0).color(p.secondary));
        }
        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter().rect_filled(rect, crate::theme::RADIUS_MARK, rows::KIAI);
        ui.label(egui::RichText::new("Kiai").size(11.0).color(p.secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(10.0);
            if wide {
                zoom_control(ui, st);
            }
            // The volume curve controls stay on this row only when they clear the legend.
            inline = ui.available_width() >= st.vol_controls_w + ui.spacing().item_spacing.x;
            if inline && let Some(a) = volume_controls(ui, app, st) {
                ask = Some(a);
            }
        });
    });
    if !inline {
        ui.horizontal(|ui| {
            ui.set_height(28.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.0);
                if let Some(a) = volume_controls(ui, app, st) {
                    ask = Some(a);
                }
            });
        });
    }
    ask
}

/// The volume curve controls, right to left: one Undo and Redo pair while any Vol lane is open
/// (P3-05 S6), then Group, Absolute | Relative and "Write volume curves…" (P3-05 S7). Their width
/// is kept so a narrow window puts them on a row of their own, never over the legend.
fn volume_controls(ui: &mut egui::Ui, app: &Application, st: &mut State) -> Option<Ask> {
    let mut ask = None;
    st.vol_controls_w = ui
        .scope(|ui| {
            if let Some(act) = volume_lane::header_buttons(ui, app.volume_curves(), &mut st.vol) {
                ask = Some(Ask::Curve(act));
            }
            ask = volume_header::show(ui, app, !st.vol.open.is_empty()).map(Ask::Volume).or(ask.take());
        })
        .response
        .rect
        .width();
    ask
}

fn edit_action(ui: &mut egui::Ui, app: &Application, st: &State) -> Option<Ask> {
    let p = crate::theme::palette();
    let mut open = None;
    let selected = st.selected.as_ref().and_then(|s| app.mapset_overview().rows.iter().find(|r| &r.path == s));
    if edit_button(ui, selected.is_some_and(openable))
        .on_hover_text("Open the selected difficulty in the editor (Enter)")
        .on_disabled_hover_text(if selected.is_some() { "This difficulty could not be read, so it can't be opened" } else { "Select a difficulty first" })
        .clicked()
        && let Some(row) = selected
    {
        open = Some(Ask::Open { path: row.path.clone(), ms: app.visual_position_ms() });
    }
    ui.allocate_ui_with_layout(vec2(228.0, 32.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(egui::RichText::new("Read-only").font(crate::theme::semibold(12.0)).color(p.text));
        ui.label(egui::RichText::new("Double-click a difficulty or press Enter to edit").size(11.0).color(p.secondary));
    });
    open
}

fn zoom_control(ui: &mut egui::Ui, st: &mut State) {
    let p = crate::theme::palette();
    let mut zoom = st.view.zoom;
    ui.spacing_mut().slider_width = 80.0;
    ui.label(egui::RichText::new(format!("{zoom:.1}×")).size(11.0).color(p.secondary));
    let slider = ui.add(egui::Slider::new(&mut zoom, view::MIN_ZOOM..=view::MAX_ZOOM).text("Zoom").show_value(false));
    if slider.changed() {
        st.view.set_zoom(zoom);
    }
    // A focused slider would take Up/Down/Enter from the screen's own keys (§ 8.1 C1).
    if slider.has_focus() {
        slider.surrender_focus();
    }
}

// The shared primary button uses fixed ink, which falls below 4.5:1 on Grey.
fn edit_button(ui: &mut egui::Ui, enabled: bool) -> egui::Response {
    const LABEL: &str = "Open in editor";
    let p = crate::theme::palette();
    let (rect, response) =
        ui.add_enabled_ui(enabled, |ui| ui.allocate_exact_size(vec2(120.0, crate::theme::BUTTON_H), if enabled { Sense::CLICK } else { Sense::hover() })).inner;
    let fill = if !response.enabled() {
        p.control
    } else if response.hovered() {
        p.focus
    } else {
        p.accent
    };
    let ink = if response.enabled() { crate::schemes::readable_ink(fill, &[p.accent_ink, egui::Color32::WHITE, egui::Color32::BLACK]) } else { p.disabled };
    crate::chrome::squircle_filled(ui.painter(), rect, crate::theme::CONTROL, fill);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, LABEL, crate::theme::semibold(12.0), ink);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, response.enabled(), LABEL));
    response
}

#[test]
fn overview_edit_button_respects_disabled_state_and_leaves_space_for_playback() {
    let mut out = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
        let disabled = edit_button(ui, false);
        assert!(!disabled.enabled());
        assert!(!disabled.sense.senses_click());
        let active = edit_button(ui, true);
        assert!(active.enabled() && active.sense.senses_click());
        assert!(!active.sense.is_focusable());
    });
    out.textures_delta.clear();
}
