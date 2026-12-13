//! `Focus` vs. `Studio` workspace toolbar preset helpers, first-launch onboarding modal,
//! and Preferences section (Wave 3 UX polish).

use dawsu_application::{Application, WorkspacePreset};
use eframe::egui::{self, CornerRadius, RichText, Sense, Stroke, vec2};

/// Fixed logical width of the `Focus | Studio` toggle in the top bar, right of the transport (both modes).
pub const WORKSPACE_TOGGLE_WIDTH: f32 = 96.0;

/// The toggle's width at the ribbon's narrowest step: one letter per half (`F | S`), the full names
/// in the tooltips and for screen readers.
pub const WORKSPACE_TOGGLE_SHORT_WIDTH: f32 = 44.0;

/// The toggle's width, full or `short` (the ribbon's narrowest step).
pub fn workspace_toggle_width(short: bool) -> f32 {
    if short { WORKSPACE_TOGGLE_SHORT_WIDTH } else { WORKSPACE_TOGGLE_WIDTH }
}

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

/// Computes which ribbon wells appear for `preset` and the active editor tab.
///
/// - In `Studio`, every well behaves as in the full DAW layout (switching between the Drum
///   instrument well and the Keysounds instrument well when `keys_mode` is active).
/// - In `Focus`, the `Hitsounds` tab simplifies to `Select / Draw / Erase`, `Vol`, `Audition`,
///   and `Snap + Grid` (hiding `Event Color`, `Object lines`, `Playhead`, and the `Drum VST3`
///   slot on the Hitsounds tab), while `Drums` keeps its `drum_instrument_well` and `Keysounds`
///   keeps its `keysound_instrument` well and `keysounds_toggles_well`. The `Focus | Studio`
///   toggle sits in the top bar, right of the transport, in both modes.
pub fn ribbon_visibility(preset: WorkspacePreset, drums_view: bool, keys_mode: bool, has_drum_vst: bool, force_open_picker: bool) -> RibbonVisibility {
    match preset {
        WorkspacePreset::Studio => RibbonVisibility {
            drum_instrument: !keys_mode && (drums_view || has_drum_vst || force_open_picker),
            keysound_instrument: keys_mode,
            event_color: true,
            object_lines: true,
            playhead: true,
            audition: true,
            tight: false,
            narrow_snap: false,
        },
        WorkspacePreset::Focus => RibbonVisibility {
            drum_instrument: !keys_mode && (drums_view || force_open_picker),
            keysound_instrument: keys_mode,
            event_color: false,
            object_lines: false,
            playhead: false,
            audition: true,
            tight: false,
            narrow_snap: false,
        },
    }
}

/// What Studio adds, said on both halves of the toggle.
const STUDIO_ADDS: &str = "Studio adds Event Color, Object lines, the Playhead controls and the Drum VST3 slot to the toolbar.";

/// Renders the `Focus | Studio` toggle in the top bar (`header::right`), the current mode
/// highlighted. `short` (the top bar from its step 2) shows one letter per half; the tooltips and
/// screen readers keep the full names. Returns the mode the user clicked when it differs from `preset`.
pub fn workspace_toggle(ui: &mut egui::Ui, preset: WorkspacePreset, short: bool) -> Option<WorkspacePreset> {
    let p = crate::theme::palette();
    let width = workspace_toggle_width(short);
    let (outer, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
    ui.painter().rect(outer, CornerRadius::same(crate::theme::RADIUS_SMALL), p.control, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let half = (width - 4.0) * 0.5;
    let mut picked = None;
    for (i, (mode, label, letter, tip)) in [
        (WorkspacePreset::Focus, "Focus", "F", format!("Focus mode: the simple hitsounding toolbar. {STUDIO_ADDS}")),
        (WorkspacePreset::Studio, "Studio", "S", format!("Studio mode: the full toolbar. {STUDIO_ADDS}")),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = egui::Rect::from_min_size(egui::pos2(outer.left() + 2.0 + half * i as f32, outer.top() + 2.0), vec2(half, outer.height() - 4.0));
        let resp = ui.interact(rect, ui.make_persistent_id(("workspace-toggle", label)), Sense::click());
        let active = preset == mode;
        // The mode in use is the lit half: the accent fill with its own ink. The other half stays
        // dim (owner, 2026-12-12: the inactive half read brighter than the active one).
        let fill = if active {
            p.accent
        } else if resp.hovered() {
            p.hover
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill);
        let ink = if active { p.accent_ink } else { p.muted };
        let font = if active { crate::theme::semibold(11.5) } else { crate::theme::medium(11.5) };
        let galley = ui.painter().layout_no_wrap(if short { letter } else { label }.into(), font, ink);
        ui.painter().galley(egui::pos2(rect.center().x - galley.size().x * 0.5, rect.center().y - galley.size().y * 0.5), galley, ink);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
        if resp.on_hover_text(tip).clicked() && !active {
            picked = Some(mode);
        }
    }
    picked
}

/// Draft selection inside the combined first-launch onboarding modal before the user confirms both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirstLaunchState {
    pub key_preset: &'static str,
    pub workspace_preset: WorkspacePreset,
}

impl Default for FirstLaunchState {
    fn default() -> Self {
        Self { key_preset: "osu!", workspace_preset: WorkspacePreset::Focus }
    }
}

/// Draws the combined 2-section first-launch dialog (Keyboard preset + Workspace mode) and commits
/// both atomically when confirmed, leaving `first_launch` set until confirmed.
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
                ui.label(
                    RichText::new("Pick how you want controls and the toolbar to start. You can change either anytime in Preferences or the View menu.")
                        .color(p.secondary),
                );
                ui.add_space(10.0);

                ui.label(RichText::new("1. Keyboard & wheel controls").strong());
                ui.add_space(4.0);
                picked |= choice_card(ui, state.key_preset == "osu!", "osu! Editor", &crate::status::preset_summary("osu!"), || state.key_preset = "osu!");
                ui.add_space(6.0);
                picked |= choice_card(ui, state.key_preset == "DAW", "DAW-like", &crate::status::preset_summary("DAW"), || state.key_preset = "DAW");

                ui.add_space(12.0);
                ui.label(RichText::new("2. Workspace toolbar").strong());
                ui.add_space(4.0);
                picked |= choice_card(
                    ui,
                    state.workspace_preset == WorkspacePreset::Focus,
                    "Focus mode",
                    "Clean hitsounding toolbar (Select, Draw, Erase, Vol, Audition, Snap & Grid). Switch to Studio anytime in one click.",
                    || state.workspace_preset = WorkspacePreset::Focus,
                );
                ui.add_space(6.0);
                picked |= choice_card(
                    ui,
                    state.workspace_preset == WorkspacePreset::Studio,
                    "Studio mode",
                    "Full DAW toolbar with Event Color, Object lines, Playhead controls, and the Drum VST3 slot always visible.",
                    || state.workspace_preset = WorkspacePreset::Studio,
                );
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
        app.complete_first_launch(state.key_preset, state.workspace_preset);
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

/// Renders the Workspace mode section inside Preferences › Editor view.
pub fn prefs_section(ui: &mut egui::Ui, app: &mut Application) {
    ui.separator();
    ui.label(RichText::new("Workspace toolbar").strong());
    let mut focus = app.preferences().workspace_preset.is_focus();
    if crate::chrome::segmented_tabs(ui, &mut focus, &[(true, "Focus mode", true), (false, "Studio mode", true)]) {
        let preset = if focus { WorkspacePreset::Focus } else { WorkspacePreset::Studio };
        app.set_workspace_preset(preset);
        let body = if focus { "Simplified Hitsounds toolbar active. Click Studio on the toolbar anytime to expand." } else { "Full DAW toolbar active." };
        crate::toasts::show(crate::toasts::Input { tone: "success", title: "Workspace updated".into(), body: body.into(), ..Default::default() });
    }
    let note = if focus {
        "Hitsounds tab keeps Select, Draw, Erase, Vol, Audition, and Snap & Grid. All shortcuts, menus, and Ctrl+K stay active."
    } else {
        "Full DAW toolbar with Event Color, Object lines, Playhead controls, and Drum VST3 slot."
    };
    ui.label(RichText::new(note).small().color(crate::theme::palette().secondary));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ribbon_visibility_simplifies_hitsounds_in_focus_and_preserves_drums_and_keysounds() {
        // Focus on Hitsounds hides Event Color, Object lines, Playhead, and Drum VST3 even if loaded.
        let focus_hs = ribbon_visibility(WorkspacePreset::Focus, false, false, true, false);
        assert!(!focus_hs.drum_instrument);
        assert!(!focus_hs.keysound_instrument);
        assert!(!focus_hs.event_color);
        assert!(!focus_hs.object_lines);
        assert!(!focus_hs.playhead);

        // Focus on Drums tab shows Drum VST3 slot; Keysounds swaps to Keysounds instrument well.
        let focus_drums = ribbon_visibility(WorkspacePreset::Focus, true, false, false, false);
        assert!(focus_drums.drum_instrument);
        assert!(!focus_drums.keysound_instrument);

        let focus_keys = ribbon_visibility(WorkspacePreset::Focus, true, true, true, false);
        assert!(!focus_keys.drum_instrument);
        assert!(focus_keys.keysound_instrument);

        // Studio keeps all wells active on Hitsounds.
        let studio_hs = ribbon_visibility(WorkspacePreset::Studio, false, false, true, false);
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

    #[test]
    fn the_toggle_is_shorter_at_the_top_bars_narrow_steps() {
        assert_eq!(workspace_toggle_width(false), WORKSPACE_TOGGLE_WIDTH);
        assert_eq!(workspace_toggle_width(true), WORKSPACE_TOGGLE_SHORT_WIDTH);
        const { assert!(WORKSPACE_TOGGLE_SHORT_WIDTH < WORKSPACE_TOGGLE_WIDTH) };
    }
}
