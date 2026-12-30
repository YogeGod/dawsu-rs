//! Studio toolbar visibility and first-launch keyboard choices.

use dawsu_application::{Application, WorkspacePreset};
use eframe::egui::{self, CornerRadius, RichText, Sense, Stroke, vec2};

/// Which optional wells and toggles render on the top workspace ribbon for the active mode & preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RibbonVisibility {
    pub drum_instrument: bool,
    pub keysound_instrument: bool,
    pub event_color: bool,
    pub object_lines: bool,
    pub playhead: bool,
    /// `Audition` in the toolbar (false while the narrow-window fit moves it to the `…` menu).
    pub audition: bool,
    /// The snap slider at its short width with its stops closer together (narrow-window fit).
    pub narrow_snap: bool,
    /// The last narrow-window step: groups sit 4 px apart instead of 8.
    pub tight: bool,
}

/// All saved profiles use Studio. Keep reading the old preset for compatibility.
pub fn ribbon_visibility(_preset: WorkspacePreset, drums_view: bool, keys_mode: bool, has_drum_vst: bool, force_open_picker: bool) -> RibbonVisibility {
    RibbonVisibility {
        drum_instrument: !keys_mode && (drums_view || has_drum_vst || force_open_picker),
        keysound_instrument: keys_mode,
        event_color: true,
        object_lines: true,
        playhead: true,
        audition: true,
        tight: false,
        narrow_snap: false,
    }
}

/// Draft selection inside the keyboard setup dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirstLaunchState {
    pub key_preset: &'static str,
}

impl Default for FirstLaunchState {
    fn default() -> Self {
        Self { key_preset: "osu!" }
    }
}

/// Choose keyboard and wheel controls before opening the editor.
pub fn show_first_launch(ctx: &egui::Context, app: &mut Application, state: &mut FirstLaunchState) {
    let p = crate::theme::palette();
    let mut open = true;
    let mut confirm = false;
    let mut picked = false;
    let body_scroll_max = (ctx.content_rect().height() - 168.0).clamp(160.0, 480.0);
    let mut spec = crate::chrome::ModalSpec::new("first-launch-setup", "Welcome to dawsu!", 580.0);
    spec.max_height = 520.0;
    spec.close_on_backdrop = false;
    spec.close_on_escape = false;
    spec.show_close = false;

    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            egui::ScrollArea::vertical().id_salt("first-launch-body").max_height(body_scroll_max).auto_shrink([false, true]).show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.label(RichText::new("Choose your controls. You can change them later in Preferences.").color(p.secondary));
                ui.add_space(10.0);

                ui.label(RichText::new("Keyboard & wheel controls").strong());
                ui.add_space(4.0);
                picked |= choice_card(ui, state.key_preset == "osu!", "osu! Editor", &crate::status::preset_summary("osu!"), || state.key_preset = "osu!");
                ui.add_space(6.0);
                picked |= choice_card(ui, state.key_preset == "DAW", "DAW-like", &crate::status::preset_summary("DAW"), || state.key_preset = "DAW");
            });
        });
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::primary_button(ui, "Continue", true).clicked() {
                    confirm = true;
                }
            });
        });
    });

    if !confirm && !picked && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
        confirm = true;
    }
    if confirm {
        app.complete_first_launch(state.key_preset, WorkspacePreset::Studio);
    }
}

fn choice_card(ui: &mut egui::Ui, selected: bool, title: &str, body: &str, on_pick: impl FnOnce()) -> bool {
    let p = crate::theme::palette();
    let fill = if selected { p.selected } else { p.chrome };
    let stroke = Stroke::new(if selected { 1.5 } else { 1.0 }, if selected { p.accent } else { p.border });
    let title_ink = if selected { p.accent_text_on(fill) } else { p.text };
    let frame = egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width((ui.available_width()).max(200.0));
            ui.horizontal(|ui| {
                let (dot_rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                let center = dot_rect.center();
                ui.painter().circle_stroke(center, 6.0, Stroke::new(1.5, if selected { p.accent } else { p.muted }));
                if selected {
                    ui.painter().circle_filled(center, 3.0, p.accent);
                }
                ui.label(RichText::new(title).strong().color(title_ink));
            });
            ui.label(RichText::new(body).small().color(p.secondary));
        });
    let resp = ui.interact(frame.response.rect, ui.make_persistent_id(("first-launch-choice", title)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, title));
    if resp.clicked() {
        on_pick();
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_toolbar_is_the_same_for_legacy_focus_profiles() {
        let old = ribbon_visibility(WorkspacePreset::Focus, false, false, true, false);
        let studio_hs = ribbon_visibility(WorkspacePreset::Studio, false, false, true, false);
        assert_eq!(old, studio_hs);
        assert!(studio_hs.drum_instrument);
        assert!(!studio_hs.keysound_instrument);
        assert!(studio_hs.event_color);
        assert!(studio_hs.object_lines);
        assert!(studio_hs.playhead);

        // Studio in Keysounds mode swaps Drum VST3 out and shows the Keysounds instrument well even with Drum VST loaded.
        let studio_keys = ribbon_visibility(WorkspacePreset::Studio, true, true, true, true);
        assert!(!studio_keys.drum_instrument);
        assert!(studio_keys.keysound_instrument);
    }
}
