//! Floating non-modal Sample Editor window: Cubase-style VST3 Inserts rack,
//! Channel Strip, Interactive 4-Band Parametric EQ, Fades & Trim, Layer B, and bottom Waveform analyser.

mod channel_strip;
mod eq_ui;
mod fades_trim;
mod inserts;
mod knob;
mod layer_ui;
mod waveform;

use crate::controls::toggle;
use dawsu_application::Application;
use dawsu_application::sample_editor::{SampleBounceTarget, SampleEditRecipe, SampleEditorSnapshot};
use eframe::egui::{self, Color32, CornerRadius, FontId, RichText, Stroke, vec2};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SampleEditorTab {
    #[default]
    ChannelStrip,
    Equalizer,
    FadesTrim,
    LayerB,
}

#[derive(Default)]
pub struct SampleEditorUiState {
    pub(crate) tab: SampleEditorTab,
    pub(crate) dragging_handle: Option<waveform::TrimHandle>,
    pub(crate) dragging_eq_band: Option<usize>,
    pub(crate) undo_drag_snapshot: Option<SampleEditRecipe>,
    pub has_focus_or_hover: bool,
    /// Armed only after clicking Play inside the Sample Editor; disarmed on any click outside it.
    pub space_armed: bool,
    was_open: bool,
    pub(crate) docked: bool,
    /// The drum map's name for the edited lane, shown before its file name.
    pub(crate) drum_name: Option<String>,
    /// Keysounds hides the hitsound lanes: a bounce may not change or add one there.
    pub(crate) keysounds: bool,
}

/// Whether a control took the wheel's last notch.
fn notch_taken() -> egui::Id {
    egui::Id::unique("sample-editor-notch-taken")
}

/// The notches the wheel turned in this frame, for the control under the pointer. The page gets none
/// of them.
fn wheel_notches(ui: &egui::Ui) -> f32 {
    let notches = ui.input(|i| {
        let turned = |event: &egui::Event| match event {
            egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } => delta.y / 40.0,
            egui::Event::MouseWheel { delta, .. } => delta.y,
            _ => 0.0,
        };
        i.events.iter().map(turned).sum()
    });
    if notches != 0.0 {
        ui.data_mut(|d| d.insert_temp(notch_taken(), true));
        ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
    }
    notches
}

/// Call it before the controls. egui spreads one notch over several frames: the page gets none of the
/// rest either, wherever the pointer is by then.
fn hold_page(ui: &egui::Ui) {
    let rest = ui.input(|i| i.is_scrolling() && !i.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. })));
    if !rest {
        ui.data_mut(|d| d.remove::<bool>(notch_taken()));
    } else if ui.data(|d| d.get_temp::<bool>(notch_taken())).is_some() {
        ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
    }
}

/// The drum map's name for the lane the Sample Editor edits.
pub fn drum_name(app: &Application, scene: Option<&dawsu_application::view::SceneSnapshot>) -> Option<String> {
    let target = app.sample_editor_target_lane()?;
    let lane = app.document()?.composer.lanes.iter().position(|lane| lane == target)?;
    let row = scene?.drum_rows.iter().flatten().find(|row| row.drum_row_index.is_some() && (row.row == Some(lane) || row.rows.contains(&lane)))?;
    row.name.clone()
}

/// Intercepts `Space` (only once Play has been pressed in Sample Editor), `Ctrl+Z`,
/// `Ctrl+Shift+Z`/`Ctrl+Y`, and `Escape` BEFORE main timeline chords whenever the Sample Editor
/// window owns focus. Returns `true` if editor chords should be suppressed for this frame.
pub fn handle_keyboard(ctx: &egui::Context, app: &mut Application, state: &mut SampleEditorUiState) -> bool {
    if !app.sample_editor_is_open() || app.sample_editor_is_kit_sound() {
        state.has_focus_or_hover = false;
        state.space_armed = false;
        state.was_open = false;
        return false;
    }
    if !state.has_focus_or_hover {
        return false;
    }

    let wants_text = ctx.egui_wants_keyboard_input();
    let plain_space_pressed = !wants_text && ctx.input(|i| i.key_pressed(egui::Key::Space) && i.modifiers == egui::Modifiers::NONE);
    if !wants_text {
        if state.space_armed && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
            app.sample_editor_toggle_play();
            return true;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z))
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y))
        {
            app.sample_editor_redo();
            return true;
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
            app.sample_editor_undo();
            return true;
        }
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        if app.sample_editor_snapshot().is_some_and(|s| s.pending_silent_bounce.is_some()) {
            app.sample_editor_cancel_silent_bounce();
        } else {
            app.close_sample_editor();
            state.has_focus_or_hover = false;
            state.space_armed = false;
        }
        return true;
    }
    // When Space wasn't armed via Sample Editor's Play button, let Space pass through to main playback.
    !(plain_space_pressed && !state.space_armed)
}

/// Choose one surface for the whole frame, even when the user switches mid-click.
pub fn show(parent: &mut egui::Ui, app: &mut Application, state: &mut SampleEditorUiState) {
    let Some(snap) = app.sample_editor_snapshot().filter(|_| !app.sample_editor_is_kit_sound()) else {
        state.has_focus_or_hover = false;
        state.space_armed = false;
        state.was_open = false;
        return;
    };
    if !state.was_open {
        state.was_open = true;
        state.has_focus_or_hover = true;
        state.space_armed = false;
    }

    let ctx = &parent.ctx().clone();
    let mut open = true;
    let window_id = egui::Id::unique("sample-editor-window");
    let screen = ctx.content_rect().size();
    let max_w = (screen.x - 24.0).max(620.0);
    let max_h = (screen.y - 24.0).max(420.0);
    let mut content = |ui: &mut egui::Ui, height: f32, state: &mut SampleEditorUiState| {
        hold_page(ui);
        show_toolbar(ui, app, &snap, state);
        // Toolbar Undo, Redo or Reset changed the recipe: the controls below show it in this
        // frame, and the next frame repaints the toolbar from the new state too.
        let fresh = (app.sample_editor_revision() != snap.revision).then(|| app.sample_editor_snapshot()).flatten();
        if fresh.is_some() {
            ctx.request_repaint();
        }
        let snap = fresh.as_ref().unwrap_or(&snap);
        ui.add_space(6.0);

        // Keep the bottom health + bounce footer pinned in view even at 125%-150% DPI.
        let body_max_h = (height - 148.0).max(75.0);
        egui::ScrollArea::vertical().id_salt("sample-editor-body").max_height(body_max_h).auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                inserts::show(ui, app, snap);
                ui.add_space(8.0);
                let right_w = ui.available_width().max(520.0);
                ui.vertical(|ui| {
                    ui.set_width(right_w);
                    show_tab_bar(ui, snap, state, false);
                    ui.add_space(4.0);
                    match state.tab {
                        SampleEditorTab::ChannelStrip => channel_strip::show(ui, app, snap, state),
                        SampleEditorTab::Equalizer => eq_ui::show(ui, app, snap, state),
                        SampleEditorTab::FadesTrim => fades_trim::show(ui, app, snap, state),
                        SampleEditorTab::LayerB => layer_ui::show(ui, app, snap, state),
                    }
                });
            });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);

            // Bottom Waveform Analyser (visible across all tabs)
            show_waveform_header(ui, app, snap);
            ui.add_space(3.0);
            waveform::show(ui, app, snap, state);
        });

        ui.add_space(6.0);
        show_health_strip(ui, snap);
        if let Some(err) = &snap.error {
            ui.add_space(4.0);
            ui.label(RichText::new(err).color(crate::theme::palette().error));
        }
        if let Some(target) = &snap.pending_silent_bounce {
            if state.keysounds && !matches!(target, SampleBounceTarget::SaveWav(_)) {
                // Asked in Hitsounds, and Keysounds hides the lane it would change.
                app.sample_editor_cancel_silent_bounce();
            } else {
                ui.add_space(4.0);
                show_silent_confirm_banner(ui, app, target.clone());
            }
        }
        ui.add_space(6.0);
        show_bounce_bar(ui, app, snap, state.keysounds);
    };
    let rect = if state.docked {
        let limit = (parent.available_height() * 0.6).max(120.);
        let panel = egui::Panel::bottom("sample-editor-dock").resizable(true).size_range(230_f32.min(limit)..=limit).default_size(360_f32.min(limit)).show(
            parent,
            |ui| {
                ui.horizontal(|ui| {
                    ui.strong("Sample Editor");
                    if ui.button("Float sample editor").clicked() {
                        state.docked = false;
                    }
                    if ui.button("Close sample editor").clicked() {
                        open = false;
                    }
                });
                let height = ui.available_height();
                egui::ScrollArea::both().id_salt("sample-editor-dock-scroll").auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_min_width(800.);
                    content(ui, height, state);
                });
            },
        );
        Some(panel.response.rect)
    } else {
        egui::Window::new("Sample Editor")
            .id(window_id)
            .default_size([960.0_f32.min(max_w), 620.0_f32.min(max_h)])
            .min_size([620.0, 420.0])
            .max_size([max_w, max_h])
            .resizable(true)
            .collapsible(false)
            .open(&mut open)
            .show(ctx, |ui| content(ui, max_h, state))
            .map(|r| r.response.rect)
    };
    if let Some(rect) = rect {
        let click_pos = ctx.input(|i| {
            (i.pointer.primary_pressed() || i.pointer.secondary_pressed()).then(|| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos())).flatten()
        });
        if let Some(pos) = click_pos {
            let on_popup = ctx.layer_id_at(pos).is_some_and(|l| l.order > egui::Order::Middle);
            if rect.contains(pos) {
                state.has_focus_or_hover = true;
            } else if !on_popup {
                state.has_focus_or_hover = false;
                state.space_armed = false;
            }
        }
    }
    if !open {
        state.has_focus_or_hover = false;
        state.space_armed = false;
        state.was_open = false;
        app.close_sample_editor();
    }

    if snap.is_playing || snap.rendering || snap.vst3_loading || snap.bouncing {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}

/// The editor inside the hitsound pack maker, without the lane and VST3 controls. True when Reset
/// was clicked; the pack maker owns Undo and resets every selected sound.
pub(crate) fn show_kit_sound(ui: &mut egui::Ui, app: &mut Application, state: &mut SampleEditorUiState, can_reset: bool) -> bool {
    let Some(snap) = app.sample_editor_snapshot() else { return false };
    hold_page(ui);
    let mut reset = false;
    ui.horizontal(|ui| {
        let play = if snap.is_playing { "Stop" } else { "Play" };
        if crate::chrome::primary_button(ui, play, true).on_hover_text("Space").clicked() {
            app.sample_editor_toggle_play();
        }
        if ui.add(toggle(snap.looping, "Loop")).clicked() {
            app.sample_editor_set_looping(!snap.looping);
        }
        let original = snap.ab_original;
        let compare = crate::controls::add_enabled(ui, snap.is_dirty || original, toggle(original, "Original"));
        if compare.on_hover_text("Hear the sound without your edits").clicked() {
            app.sample_editor_set_ab_original(!original);
        }
        reset = crate::controls::add_enabled(ui, can_reset, egui::Button::new("Reset")).on_hover_text("Remove the edits of every selected sound").clicked();
        if snap.rendering {
            ui.spinner();
        }
    });
    ui.add_space(6.0);
    egui::ScrollArea::both().id_salt("kit-sound-editor").auto_shrink([false, false]).show(ui, |ui| {
        show_waveform_header(ui, app, &snap);
        ui.add_space(3.0);
        waveform::show(ui, app, &snap, state);
        ui.add_space(8.0);
        show_tab_bar(ui, &snap, state, true);
        ui.add_space(6.0);
        match state.tab {
            SampleEditorTab::ChannelStrip | SampleEditorTab::LayerB => channel_strip::show(ui, app, &snap, state),
            SampleEditorTab::Equalizer => eq_ui::show(ui, app, &snap, state),
            SampleEditorTab::FadesTrim => fades_trim::show(ui, app, &snap, state),
        }
        ui.add_space(8.0);
        show_health_strip(ui, &snap);
        if let Some(err) = &snap.error {
            ui.label(RichText::new(err).color(crate::theme::palette().error));
        }
    });
    if snap.is_playing || snap.rendering {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
    }
    reset
}

fn show_toolbar(ui: &mut egui::Ui, app: &mut Application, snap: &SampleEditorSnapshot, state: &mut SampleEditorUiState) {
    let p = crate::theme::palette();
    ui.horizontal_wrapped(|ui| {
        if !state.docked && ui.button("Dock sample editor").clicked() {
            state.docked = true;
        }
        let current = app.document().and_then(|d| d.composer.lanes.get(app.active_lane())).is_some_and(|lane| Some(lane) == app.sample_editor_target_lane());
        let title = match &state.drum_name {
            Some(name) => format!("{name} · {}", snap.target_label),
            None => snap.target_label.clone(),
        };
        ui.label(RichText::new(title).strong().color(if current { p.accent_text() } else { p.text }));
        ui.separator();

        let play_label = if snap.is_playing { "Stop" } else { "Play" };
        if ui.button(play_label).on_hover_text("Play or stop sample preview (Space)").clicked() {
            state.has_focus_or_hover = true;
            state.space_armed = true;
            app.sample_editor_toggle_play();
        }
        if ui.add(toggle(snap.looping, "Loop")).on_hover_text("Loop sample audition").clicked() {
            app.sample_editor_set_looping(!snap.looping);
        }

        // A/B shows only when the recipe, Layer B, or VST3 inserts are active.
        if snap.is_dirty {
            ui.separator();
            let ab_label = if snap.ab_original { "A/B: Original" } else { "A/B: Edited" };
            if ui.add(toggle(snap.ab_original, ab_label)).on_hover_text("Compare original vs edited sound").clicked() {
                app.sample_editor_set_ab_original(!snap.ab_original);
            }
        } else if snap.ab_original {
            app.sample_editor_set_ab_original(false);
        }

        ui.separator();
        if crate::controls::add_enabled(ui, snap.can_undo, egui::Button::new("Undo")).on_hover_text("Undo sample edit (Ctrl+Z)").clicked() {
            app.sample_editor_undo();
        }
        if crate::controls::add_enabled(ui, snap.can_redo, egui::Button::new("Redo")).on_hover_text("Redo sample edit (Ctrl+Shift+Z)").clicked() {
            app.sample_editor_redo();
        }
        // The Mixer's effects of a lane stay, so on their own they are nothing to reset.
        let edited = !snap.recipe.is_default() || snap.layer_b_label.is_some() || !snap.shared_with_mixer && snap.is_dirty;
        if crate::controls::add_enabled(ui, edited, egui::Button::new("Reset")).on_hover_text("Reset all sample edits").clicked() {
            app.sample_editor_reset();
        }
    });
}

fn show_waveform_header(ui: &mut egui::Ui, app: &mut Application, snap: &SampleEditorSnapshot) {
    use crate::zoom_sliders::Ask;
    let p = crate::theme::palette();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Waveform").strong().size(11.0).color(p.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let span = (snap.view_end_frac - snap.view_start_frac).max(0.05);
            let names = ["Zoom out waveform", "Zoom in waveform", "Fit: show the whole sound"];
            let next = match crate::zoom_sliders::buttons(ui, egui::Sense::click(), names, span < 1.0, span > 0.05) {
                Some(Ask::Out) => (span * 1.5).min(1.0),
                Some(Ask::In) => (span * 0.65).max(0.05),
                Some(Ask::Fit) => 1.0,
                None => return,
            };
            let center = 0.5 * (snap.view_start_frac + snap.view_end_frac);
            let start = (center - next * 0.5).clamp(0.0, 1.0 - next);
            app.sample_editor_set_zoom(start, start + next);
        });
    });
}

fn show_tab_bar(ui: &mut egui::Ui, snap: &SampleEditorSnapshot, state: &mut SampleEditorUiState, kit: bool) {
    let p = crate::theme::palette();
    let layer_label = if snap.layer_b_label.is_some() { "Layer B ●" } else { "Layer B" };
    let tabs = [
        (SampleEditorTab::ChannelStrip, "Channel Strip"),
        (SampleEditorTab::Equalizer, "Equalizer"),
        (SampleEditorTab::FadesTrim, "Fades & Trim"),
        (SampleEditorTab::LayerB, layer_label),
    ];
    // A pack sound is layered in the sound list instead.
    let tabs = if kit { &tabs[..3] } else { &tabs[..] };
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for &(tab, label) in tabs {
            let active = state.tab == tab;
            let font = if active { crate::theme::semibold(11.5) } else { FontId::proportional(11.5) };
            let galley = ui.painter().layout_no_wrap(label.to_string(), font, if active { p.text } else { p.secondary });
            let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 18.0, 24.0), egui::Sense::click());
            let fill = if active {
                p.panel.lerp_to_gamma(p.accent, 0.14)
            } else if resp.hovered() {
                p.hover
            } else {
                Color32::TRANSPARENT
            };
            if fill != Color32::TRANSPARENT {
                ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill);
            }
            if active {
                ui.painter().hline(rect.left() + 3.0..=rect.right() - 3.0, rect.bottom() - 1.0, Stroke::new(2.0, p.accent));
            }
            ui.painter().galley(
                egui::pos2(rect.center().x - galley.size().x * 0.5, rect.center().y - galley.size().y * 0.5),
                galley,
                if active { p.text } else { p.secondary },
            );
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, label));
            if resp.clicked() {
                state.tab = tab;
            }
        }
    });
    let r = row.response.rect;
    ui.painter().hline(r.left()..=ui.max_rect().right(), r.bottom(), Stroke::new(1.0, p.border));
}

fn show_health_strip(ui: &mut egui::Ui, snap: &SampleEditorSnapshot) {
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(p.chrome)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if let Some(m) = snap.metrics {
                    let rate_khz = m.sample_rate as f32 / 1000.0;
                    let ch_label = if m.channels == 1 { "Mono" } else { "Stereo" };
                    ui.label(
                        RichText::new(format!(
                            "{:.0} ms · {:.1} kHz {} · Peak {:.1} dB · TP {:.1} dBTP · RMS {:.1} dB",
                            m.duration_ms, rate_khz, ch_label, m.sample_peak_db, m.true_peak_dbtp, m.rms_db
                        ))
                        .font(FontId::monospace(10.5))
                        .color(p.muted),
                    );
                    if m.was_downsampled {
                        pill(ui, "Resampled -> 48 kHz", Color32::from_rgb(55, 85, 130));
                    }
                    if m.was_downmixed {
                        pill(ui, "Downmixed -> Stereo", Color32::from_rgb(55, 85, 130));
                    }
                    if m.comp_peak_gr_db > 0.1 {
                        pill(ui, &format!("GR -{:.1} dB", m.comp_peak_gr_db), Color32::from_rgb(130, 85, 45));
                    }
                    let active_vst = snap.vst3_slots.iter().filter(|s| !s.bypassed).count();
                    if active_vst > 0 {
                        pill(ui, &format!("VST3 FX: {active_vst}"), Color32::from_rgb(45, 110, 145));
                    }
                } else if snap.rendering {
                    ui.label(RichText::new("Rendering preview…").size(11.0).color(p.muted));
                }

                if let Some(health) = &snap.health {
                    if health.is_healthy() {
                        pill(ui, "osu! RC: OK", Color32::from_rgb(35, 115, 65));
                    } else {
                        for warn in health.warnings().iter().take(3) {
                            pill(ui, warn, Color32::from_rgb(160, 105, 30));
                        }
                    }
                }
            });
        });
}

fn pill(ui: &mut egui::Ui, text: &str, fill: Color32) {
    egui::Frame::new().fill(fill).corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL)).inner_margin(egui::Margin::symmetric(7, 2)).show(ui, |ui| {
        ui.label(RichText::new(text).size(10.5).color(Color32::WHITE));
    });
}

fn show_silent_confirm_banner(ui: &mut egui::Ui, app: &mut Application, target: SampleBounceTarget) {
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(160, 105, 30, 45))
        .stroke(Stroke::new(1.0, Color32::from_rgb(190, 130, 40)))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Output is silent (below -90 dBFS). Bounce standard 44-byte silent WAV?").color(p.text));
                if ui.button("Confirm silent WAV").clicked()
                    && let Err(err) = app.sample_editor_start_bounce(target, true)
                {
                    app.set_error(Some(err));
                }
                if ui.button("Cancel").clicked() {
                    app.sample_editor_cancel_silent_bounce();
                }
            });
        });
}

fn show_bounce_bar(ui: &mut egui::Ui, app: &mut Application, snap: &SampleEditorSnapshot, keysounds: bool) {
    let why = |reason| if keysounds { "Switch to Hitsounds or Drums to change lanes. Save WAV copy… works here." } else { reason };
    let busy = app.is_busy() || app.is_stroke_open() || snap.bouncing;
    ui.horizontal(|ui| {
        let replace_btn = crate::controls::add_enabled(
            ui,
            snap.can_replace_lane && !busy && !keysounds,
            egui::Button::new("Bounce & Replace lane").min_size(vec2(150.0, 28.0)),
        )
        .on_hover_text("Every hit on this lane plays the new sound. Ctrl+Z in the timeline brings the old one back.")
        .on_disabled_hover_text(why("Unavailable for slider-body or standalone samples; use Bounce to new lane or Save WAV copy."));
        if replace_btn.clicked()
            && let Err(err) = app.sample_editor_start_bounce(SampleBounceTarget::ReplaceLane, false)
        {
            app.set_error(Some(err));
        }

        let new_lane_btn = crate::controls::add_enabled(
            ui,
            snap.can_bounce_new_lane && !busy && !keysounds,
            egui::Button::new("Bounce to new lane").min_size(vec2(140.0, 28.0)),
        )
        .on_hover_text("Adds the new sound as its own lane without hits. The lanes you have keep their sounds.")
        .on_disabled_hover_text(why("Open a difficulty to add a bounced lane."));
        if new_lane_btn.clicked()
            && let Err(err) = app.sample_editor_start_bounce(SampleBounceTarget::NewLane, false)
        {
            app.set_error(Some(err));
        }

        let save_btn = crate::controls::add_enabled(ui, !busy, egui::Button::new("Save WAV copy…").min_size(vec2(120.0, 28.0)))
            .on_hover_text("Saves the new sound as a file you choose. The map stays as it is.");
        if save_btn.clicked()
            && let Some(dest) = pick_save_wav_path(&snap.target_label)
            && let Err(err) = app.sample_editor_start_bounce(SampleBounceTarget::SaveWav(dest), false)
        {
            app.set_error(Some(err));
        }

        if snap.bouncing {
            ui.spinner();
            ui.label(RichText::new("Bouncing with VST3 FX…").size(11.0).color(crate::theme::palette().muted));
        }
    });
    ui.label(RichText::new(bounce_result(snap)).size(11.0).color(crate::theme::palette().muted));
}

/// What the bounce buttons do to the map, in one line.
fn bounce_result(snap: &SampleEditorSnapshot) -> String {
    let layers = if snap.layer_b_label.is_some() { "Layer A and Layer B become one sound. " } else { "" };
    let effect = if snap.can_replace_lane {
        format!("Replace changes {}. New lane keeps it and adds a lane.", snap.target_label)
    } else {
        "The sound you opened stays as it is.".into()
    };
    format!("{layers}{effect}")
}

fn pick_save_wav_path(target_label: &str) -> Option<PathBuf> {
    let stem = std::path::Path::new(target_label).file_stem().and_then(|s| s.to_str()).unwrap_or("sample");
    rfd::FileDialog::new().add_filter("WAV audio", &["wav"]).set_file_name(format!("{stem}_edit.wav")).save_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::sample_checks::encode_pcm16_wav;
    use dawsu_test_support::Scratch;
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use std::time::{Duration, Instant};

    type State = (Application, SampleEditorUiState);
    const LEADING: &str = "Remove leading silence (-60 dB)";

    fn editor_harness(scratch: &Scratch, samples: &[f32]) -> Harness<'static, State> {
        let wav = scratch.path("sample.wav");
        std::fs::write(&wav, encode_pcm16_wav(samples, 44_100, 1).unwrap()).unwrap();
        let mut app = Application::headless();
        app.open_sample_editor_for_file(&wav).unwrap();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1060.0, 760.0))
            .with_step_dt(1.0 / 60.0)
            .allow_missing_glyphs()
            .with_accessibility_check(false)
            .build_ui_state(
                |ui, (app, ui_state): &mut State| {
                    app.poll();
                    show(ui, app, ui_state);
                },
                (app, SampleEditorUiState { tab: SampleEditorTab::FadesTrim, ..Default::default() }),
            );
        settle(&mut harness);
        harness
    }

    /// Steps frames until the background render is done and two more frames are drawn.
    fn settle(harness: &mut Harness<'static, State>) {
        harness.step();
        let deadline = Instant::now() + Duration::from_secs(60);
        while harness.state().0.sample_editor_snapshot().is_none_or(|s| s.rendering || s.metrics.is_none()) {
            harness.step();
            assert!(Instant::now() < deadline, "the sample render did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        harness.run_steps(2);
    }

    fn leading_box(harness: &Harness<'static, State>) -> Option<Toggled> {
        harness.get_by_role_and_label(Role::CheckBox, LEADING).accesskit_node().toggled()
    }

    fn sine(frames: usize) -> Vec<f32> {
        (0..frames).map(|i| (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 44_100.0).sin() as f32 * 0.4).collect()
    }

    #[test]
    fn toolbar_undo_and_reset_update_the_boxes_in_the_same_frame() {
        let scratch = Scratch::new("native-sample-editor-undo-frame");
        let mut harness = editor_harness(&scratch, &sine(4410));
        assert_eq!(leading_box(&harness), Some(Toggled::False));

        harness.get_by_role_and_label(Role::CheckBox, LEADING).click();
        settle(&mut harness);
        assert_eq!(leading_box(&harness), Some(Toggled::True));

        harness.get_by_role_and_label(Role::Button, "Undo").click();
        harness.step();
        assert_eq!(leading_box(&harness), Some(Toggled::False), "Undo shows the old box value in the same frame");
        harness.step();
        let causes = harness.ctx.repaint_causes();
        let _ = harness.run_ok();
        assert!(causes.iter().any(|c| c.file.contains("sample_editor")), "the Undo frame asks for a repaint of the toolbar: {causes:?}");
        assert!(!harness.get_by_role_and_label(Role::Button, "Redo").accesskit_node().is_disabled(), "Redo is enabled after the repaint");

        harness.get_by_role_and_label(Role::Button, "Redo").click();
        harness.step();
        assert_eq!(leading_box(&harness), Some(Toggled::True), "Redo shows the new box value in the same frame");
        settle(&mut harness);

        harness.get_by_role_and_label(Role::Button, "Reset").click();
        harness.step();
        assert_eq!(leading_box(&harness), Some(Toggled::False), "Reset shows the default box value in the same frame");
    }

    #[test]
    fn nothing_to_trim_shows_for_a_fast_onset_only() {
        let scratch = Scratch::new("native-sample-editor-nothing-to-trim");
        let mut harness = editor_harness(&scratch, &sine(4410));
        assert!(harness.query_by_label(fades_trim::NOTHING_TO_TRIM).is_none(), "the box is off: no message");
        harness.get_by_role_and_label(Role::CheckBox, LEADING).click();
        settle(&mut harness);
        assert!(harness.query_by_label(fades_trim::NOTHING_TO_TRIM).is_some(), "a fast onset trims nothing: the message shows");

        let scratch = Scratch::new("native-sample-editor-trims-silence");
        let mut late = vec![0.0; 2205];
        late.extend(sine(4410));
        let mut harness = editor_harness(&scratch, &late);
        harness.get_by_role_and_label(Role::CheckBox, LEADING).click();
        settle(&mut harness);
        assert!(harness.query_by_label(fades_trim::NOTHING_TO_TRIM).is_none(), "50 ms of silence is trimmed: no message");
    }

    #[test]
    fn ab_switch_shows_only_with_an_edit() {
        let scratch = Scratch::new("native-sample-editor-ab");
        let mut harness = editor_harness(&scratch, &sine(4410));
        let ab = |h: &Harness<'static, State>| h.query_by_label_contains("A/B:").is_some();
        assert!(!ab(&harness), "no edit: no A/B switch");

        harness.get_by_role_and_label(Role::CheckBox, LEADING).click();
        settle(&mut harness);
        assert!(ab(&harness), "an edit shows the A/B switch");
        harness.get_by_label("A/B: Edited").click();
        harness.run_steps(2);
        assert!(harness.query_by_label("A/B: Original").is_some());

        harness.get_by_role_and_label(Role::Button, "Reset").click();
        settle(&mut harness);
        assert!(!ab(&harness), "after Reset: no A/B switch");
        assert!(!harness.state().0.sample_editor_snapshot().unwrap().ab_original, "a hidden switch plays the edited sound");
    }
}
