//! Top-bar `osu!stable` Live Sync pill, settings popover, and non-blocking conflict banner.
//!
//! Strictly non-blocking (`<16 ms` UI thread), reads coarse state via `Application::live_sync_view()`
//! and live drift via `Application::live_sync_drift_ms()`, and uses `crate::theme::RADIUS_*` only.

use dawsu_application::{Application, LiveSyncStatus, LiveSyncView, SyncAudioRouting, SyncDirection, TelemetrySource};
use eframe::egui::{self, Color32, CornerRadius, RichText, Sense, Stroke, vec2};

/// Compact top-bar Live Sync pill + popover.
///
/// Renders as a 30×32 icon/dot pill when `icon_only` is true (narrow windows) and as a status-dot
/// + short-label pill at full width. AccessKit label is always `"Live Sync"`.
pub fn top_bar_pill(ui: &mut egui::Ui, app: &mut Application, icon_only: bool) -> egui::Response {
    let p = crate::theme::palette();
    let view = app.live_sync_view();
    let (dot_color, label) = pill_appearance(&view, &p);

    let label = if matches!(view.status, LiveSyncStatus::Off) { "Sync off" } else { label };
    let font = crate::theme::medium(13.);
    let galley = (!icon_only).then(|| ui.painter().layout_no_wrap(label.into(), font, p.text));
    let width = if icon_only {
        30.0
    } else {
        let text_w = galley.as_ref().map_or(0.0, |g| g.size().x);
        (text_w + 42.).ceil()
    };

    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let is_open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let fill = if is_open {
        p.selected
    } else if response.hovered() {
        p.hover
    } else if view.enabled {
        p.control
    } else {
        p.panel
    };
    let border_color = if view.pending_conflict_count > 0 {
        p.error
    } else if matches!(view.status, LiveSyncStatus::Synced) {
        p.play
    } else if is_open {
        p.accent_text()
    } else {
        p.border
    };
    crate::chrome::squircle(ui.painter(), rect, crate::theme::CONTROL, fill, Stroke::new(1.0, border_color));

    if icon_only {
        let center = rect.center();
        if let Some(tex) = crate::chrome::icon(ui.ctx(), "Repeat2") {
            let icon_r = egui::Rect::from_center_size(center - vec2(2.0, 0.0), vec2(14.0, 14.0));
            ui.painter().image(
                tex.id(),
                icon_r,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                if view.enabled { p.text } else { p.secondary },
            );
            ui.painter().circle_filled(egui::pos2(rect.right() - 6.5, rect.top() + 7.5), 3.5, dot_color);
        } else {
            ui.painter().circle_filled(center, 4.0, dot_color);
        }
    } else {
        let dot_center = egui::pos2(rect.left() + 12.5, rect.center().y);
        crate::chrome::draw(ui, "Sync", dot_center, 15., if view.enabled { dot_color } else { p.secondary });
        if let Some(g) = galley {
            ui.painter().galley(egui::pos2(rect.left() + 26.0, rect.center().y - g.size().y * 0.5), g, p.text);
        }
    }

    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Live Sync"));
    let tip = match &view.status {
        LiveSyncStatus::Off if view.paused => PAUSED.to_owned(),
        LiveSyncStatus::Off => "osu!stable Live Sync (off): configure".to_owned(),
        LiveSyncStatus::WaitingForTosu if view.direct_reader_available => {
            "Live Sync: waiting for osu!stable. Open a beatmap in osu!stable's editor.".to_owned()
        }
        LiveSyncStatus::WaitingForTosu => format!("Live Sync: waiting for tosu on 127.0.0.1:{}", view.port),
        LiveSyncStatus::NotInEditor if view.active_source == TelemetrySource::Direct => {
            "Live Sync: connected to osu!stable. Open a beatmap in the editor.".to_owned()
        }
        LiveSyncStatus::NotInEditor => "Live Sync: connected to tosu. Open a beatmap in osu!stable's editor.".to_owned(),
        LiveSyncStatus::LazerUnsupported => "Live Sync: osu!lazer is not supported (osu!stable only)".to_owned(),
        LiveSyncStatus::MapMismatch { .. } => "Live Sync: osu!stable has a different difficulty open".to_owned(),
        LiveSyncStatus::Synced => "Live Sync: locked to osu!stable editor".to_owned(),
    };
    let response = response.on_hover_text(tip);

    egui::Popup::menu(&response).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| popover_contents(ui, app));

    response
}

const PAUSED: &str = "Live Sync is off while a project is open: osu! has the map open, not the project.";

/// Popover body for Live Sync settings and actions (shared between the top-bar pill and narrow-window `…` menu).
pub fn popover_contents(ui: &mut egui::Ui, app: &mut Application) {
    let p = crate::theme::palette();
    let view = app.live_sync_view();
    ui.set_min_width(296.0);
    ui.set_max_width(328.0);
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
    ui.spacing_mut().item_spacing.y = crate::theme::SPACE_S;

    // Header + master enable toggle.
    ui.horizontal(|ui| {
        ui.label(RichText::new("osu!stable Live Sync").font(crate::theme::semibold(13.5)).color(p.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut enabled = view.enabled;
            if ui.add_enabled(!view.paused, egui::Checkbox::new(&mut enabled, "Enable Live Sync")).on_disabled_hover_text(PAUSED).changed() {
                app.set_live_sync_enabled(enabled);
            }
        });
    });

    // Live status summary + drift readout when synced.
    status_section(ui, app, &view);
    if let Some(message) = view.delivery_status {
        ui.label(message);
    }

    // Inline conflict actions if any moments were edited on both sides.
    if view.pending_conflict_count > 0 {
        ui.separator();
        conflict_inline_card(ui, app, view.pending_conflict_count);
    }

    ui.separator();

    // Direction selector.
    ui.label(RichText::new("Sync direction").small().strong().color(p.secondary));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (dir, label, tip) in [
            (SyncDirection::FollowOsu, "Follow osu!", "osu!stable drives dawsu! playback and merges .osu saves."),
            (SyncDirection::Bidirectional, "Bidirectional", "Follow osu!stable and send dawsu! seeks back via osu://edit/."),
            (SyncDirection::EditsOnly, "Edits only", "Keep transport independent; only merge on-disk .osu saves."),
        ] {
            let selected = view.direction == dir;
            let btn = ui.add(egui::Button::selectable(selected, label)).on_hover_text(tip);
            if btn.clicked() && !selected {
                app.set_live_sync_direction(dir);
            }
        }
    });

    ui.add_space(2.0);

    // Audio routing selector (all 3 explicit modes).
    ui.label(RichText::new("Audio routing").small().strong().color(p.secondary));
    for (routing, label, tip) in [
        (SyncAudioRouting::SongInOsu, "Song in osu!stable", "Mute dawsu!'s song bus non-destructively while synced; hear hitsounds and instruments in dawsu!."),
        (SyncAudioRouting::AllInDawsu, "All audio in dawsu!", "Play both song and hitsounds in dawsu! (mute osu!stable in-game or in Windows Volume Mixer)."),
        (SyncAudioRouting::VisualOnly, "Visual follow only", "Follow osu!stable's playhead visually while keeping dawsu! audio silent."),
    ] {
        let selected = view.audio_routing == routing;
        if ui.add(egui::Button::selectable(selected, label)).on_hover_text(tip).clicked() && !selected {
            app.set_live_sync_audio_routing(routing);
        }
    }
    if view.audio_routing == SyncAudioRouting::SongInOsu {
        ui.label(RichText::new("Tip: Set osu! Effect volume to 0% to hear only dawsu! hitsounds.").small().color(p.muted));
    }

    ui.separator();

    // Manual static offset slider (-150..+150 ms) + Reset.
    ui.horizontal(|ui| {
        ui.label(RichText::new("Sync offset").small().strong().color(p.secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Reset 0 ms").on_hover_text("Reset sync offset to 0 ms").clicked() {
                app.set_live_sync_offset_ms(0.0);
            }
        });
    });
    let mut offset = view.offset_ms;
    let slider = egui::Slider::new(&mut offset, -150.0..=150.0).suffix(" ms").step_by(1.0);
    let slider_resp = ui.add(slider);
    slider_resp.widget_info(|| egui::WidgetInfo::slider(true, f64::from(offset), "Sync offset"));
    if slider_resp.changed() {
        app.set_live_sync_offset_ms(offset);
    }

    ui.separator();

    // Bidirectional control & automation toggles.
    let mut control_play = view.control_osu_play;
    if ui
        .checkbox(&mut control_play, "Control osu! Play/Pause (focuses osu!)")
        .on_hover_text("Focuses the matching osu!stable editor window, sends Space, and restores focus to dawsu!.")
        .changed()
    {
        app.set_live_sync_control_osu_play(control_play);
    }

    let mut auto_push = view.auto_push_edits;
    if ui
        .checkbox(&mut auto_push, "Auto-save edits while paused")
        .on_hover_text("Saves edits to disk once both editors are paused. Enable reload on return to request Ctrl+L automatically.")
        .changed()
    {
        app.set_live_sync_auto_push_edits(auto_push);
    }

    if cfg!(windows) && view.direction == SyncDirection::Bidirectional && auto_push && app.document().is_some() {
        let mut request = app.live_reload_on_return();
        if ui
            .checkbox(&mut request, "Request reload on return to stable")
            .on_hover_text(
                "This difficulty only. After saving, switch to stable within 60 seconds while paused. Sends Ctrl+L once. Check unsaved work before confirming.",
            )
            .changed()
        {
            app.set_live_reload_on_return(request);
        }
        if request {
            let mut confirm = app.live_confirm_reload();
            ui.label("Auto-confirm can discard unsaved osu! edits.");
            if ui.checkbox(&mut confirm, "Auto-confirm for this difficulty").changed() {
                app.set_live_confirm_reload(confirm);
            }
        }
    }

    let mut auto_switch = view.auto_switch_diff;
    if ui
        .checkbox(&mut auto_switch, "Auto-switch difficulty when clean")
        .on_hover_text("Automatically open osu!stable's active difficulty when dawsu! has no unsaved edits.")
        .changed()
    {
        app.set_live_sync_auto_switch_diff(auto_switch);
    }
}

/// Compact non-blocking conflict banner rendered at the top of the editor when a 3-way `.osu`
/// merge detected moments edited in both `osu!stable` and `dawsu!`.
pub fn conflict_banner(ui: &mut egui::Ui, app: &mut Application) {
    let view = app.live_sync_view();
    if view.pending_conflict_count == 0 {
        return;
    }
    let p = crate::theme::palette();
    let n = view.pending_conflict_count;
    let noun = if n == 1 { "moment" } else { "moments" };
    let tint = Color32::from_rgba_unmultiplied(p.warning.r(), p.warning.g(), p.warning.b(), 28);

    egui::Frame::new().fill(tint).stroke(Stroke::new(1.0, p.warning)).corner_radius(CornerRadius::ZERO).inner_margin(egui::Margin::symmetric(12, 4)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_centered(|ui| {
                let (dot_r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                ui.painter().circle_filled(dot_r.center(), 3.5, p.warning);
                ui.add_space(4.0);
                ui.label(RichText::new(format!("{n} {noun} edited in both osu! and dawsu!")).font(crate::theme::medium(12.5)).color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if ui.small_button("Take osu!").on_hover_text("Replace conflicted moments with osu!'s saved hitsounds").clicked() {
                        app.resolve_live_sync_conflicts(true);
                    }
                    if ui.small_button("Keep dawsu!").on_hover_text("Keep dawsu!'s unsaved hitsounds on conflicted moments").clicked() {
                        app.resolve_live_sync_conflicts(false);
                    }
                });
            });
        },
    );
}

fn status_section(ui: &mut egui::Ui, app: &mut Application, view: &LiveSyncView) {
    let p = crate::theme::palette();
    match &view.status {
        LiveSyncStatus::Off if view.paused => {
            ui.label(RichText::new(PAUSED).small().color(p.muted));
        }
        LiveSyncStatus::Off => {
            ui.label(RichText::new("Off. Enable to follow osu!stable editor transport and merge .osu saves.").small().color(p.muted));
        }
        LiveSyncStatus::WaitingForTosu => {
            if view.direct_reader_available {
                ui.label(RichText::new("Waiting for osu!stable…").small().strong().color(p.secondary));
                ui.label(
                    RichText::new("Reading osu!stable directly at 120 Hz (no tosu required). Open your beatmap in osu!stable's editor.").small().color(p.muted),
                );
            } else {
                ui.label(RichText::new("Waiting for tosu fallback…").small().strong().color(p.secondary));
                let msg = if view.tosu_not_found {
                    format!("Could not find tosu.exe automatically. Locate it below or start tosu on 127.0.0.1:{}.", view.port)
                } else {
                    format!("Launching or waiting for tosu on 127.0.0.1:{}…", view.port)
                };
                ui.label(RichText::new(msg).small().color(p.muted));
                if ui.small_button("Locate tosu.exe…").clicked()
                    && let Some(path) = rfd::FileDialog::new().set_title("Locate tosu.exe").add_filter("tosu executable", &["exe"]).pick_file()
                {
                    app.set_live_sync_tosu_path(path);
                }
            }
        }
        LiveSyncStatus::NotInEditor => {
            let msg = if view.active_source == TelemetrySource::Direct {
                "Connected to osu!stable. Open your beatmap in the editor."
            } else {
                "Connected to tosu. Open your beatmap in osu!stable's editor."
            };
            ui.label(RichText::new(msg).small().color(p.warning));
        }
        LiveSyncStatus::LazerUnsupported => {
            ui.label(RichText::new("osu!lazer detected. Live Sync supports osu!stable only.").small().color(p.error));
        }
        LiveSyncStatus::MapMismatch { display_name, .. } => {
            ui.label(RichText::new(format!("Different map open in osu!: {display_name}")).small().color(p.warning));
            let short_diff = short_diff_label(display_name);
            let btn_label = format!("Switch to {short_diff}");
            if ui.button(btn_label).clicked() {
                app.switch_to_live_sync_map();
            }
        }
        LiveSyncStatus::Synced => {
            let drift = app.live_sync_drift_ms();
            let drift_text = if drift.abs() < 0.05 { "0.0 ms".to_owned() } else { format!("{drift:+.1} ms") };
            let source_label = match view.active_source {
                TelemetrySource::Direct => "Synced · Direct 120 Hz",
                TelemetrySource::Tosu => "Synced · tosu fallback",
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(source_label).small().strong().color(p.play));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("Drift {drift_text}")).small().monospace().color(p.secondary));
                });
            });
            if view.active_source == TelemetrySource::Tosu
                && let Some(tick_ms) = app.live_sync_tick_ms()
                && tick_ms > 80.0
            {
                ui.label(RichText::new(format!("tosu polls every ~{:.0} ms. Set POLL_RATE=25 in tosu.env for faster sync.", tick_ms)).small().color(p.muted));
            }
            if view.last_orphaned_count > 0 {
                ui.label(
                    RichText::new(format!("{} deleted-object hit moment(s) preserved as orphaned hits.", view.last_orphaned_count)).small().color(p.warning),
                );
            }
        }
    }
    if let Some(err) = &view.last_error {
        ui.label(RichText::new(err).small().color(p.error));
    }
}

fn conflict_inline_card(ui: &mut egui::Ui, app: &mut Application, count: usize) {
    let p = crate::theme::palette();
    let noun = if count == 1 { "moment" } else { "moments" };
    egui::Frame::new()
        .fill(p.chrome)
        .stroke(Stroke::new(1.0, p.warning))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.label(RichText::new(format!("{count} {noun} edited in both osu! and dawsu!.")).small().color(p.text));
            ui.horizontal(|ui| {
                if ui.small_button("Keep dawsu!").clicked() {
                    app.resolve_live_sync_conflicts(false);
                }
                if ui.small_button("Take osu!").clicked() {
                    app.resolve_live_sync_conflicts(true);
                }
            });
        });
}

fn pill_appearance(view: &LiveSyncView, p: &crate::theme::Palette) -> (Color32, &'static str) {
    if !view.enabled {
        return (p.disabled, "Live Sync");
    }
    if view.pending_conflict_count > 0 {
        return (p.error, "Sync · Conflict");
    }
    match view.status {
        LiveSyncStatus::Off => (p.disabled, "Live Sync"),
        LiveSyncStatus::WaitingForTosu | LiveSyncStatus::NotInEditor => (p.muted, "Sync · Waiting"),
        LiveSyncStatus::LazerUnsupported => (p.error, "Sync · Lazer"),
        LiveSyncStatus::MapMismatch { .. } => (p.warning, "Sync · Mismatch"),
        LiveSyncStatus::Synced => (p.play, "Sync · osu!"),
    }
}

fn short_diff_label(display_name: &str) -> &str {
    if let (Some(open), Some(close)) = (display_name.rfind('['), display_name.rfind(']'))
        && close > open
    {
        return &display_name[open..=close];
    }
    display_name
}
