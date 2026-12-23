//! The status bar (MAP.md W5-1, Tauri `StatusBar.svelte`, `lib/statusbar.js`, `lib/hints.js` and
//! `lib/controls.js`): playback speed and Keep pitch, Playing or Stopped, the selection, the status
//! line or the hover hints, a changed .osu on disk, Save's problems with Next problem, audio
//! warnings, Cancel job; on the right the hit and lane counts, Fit, the zoom slider and the audio
//! device.
//!
//! Not here: Tauri's Pads toggle (beat step pads on the lane rows, removed by owner decision
//! 2026-12-07).

use dawsu_application::Application;
use dawsu_application::view::SceneSnapshot;
use dawsu_application::wheel::{WheelAction, WheelKeys};
use dawsu_hitsounding::rules::ClientRules;
use eframe::egui::{self, RichText};

pub const PLAYBACK_SPEEDS: [f64; 6] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5];

/// The games playback can sound like, with their names.
const LISTEN_AS: [(ClientRules, &str); 2] = [(ClientRules::Stable, "osu!stable"), (ClientRules::Lazer, "osu!lazer")];

fn listen_as_tip(client: ClientRules) -> &'static str {
    match client {
        ClientRules::Stable => {
            "Playback as in osu!stable: hitnormals at 80%, whistles and claps at 85%, and a volume under 8% counts as 8%. \
             The further left or right the object, the quieter the far ear, and the 9th start of a file stops its oldest one. Only what you hear changes, never the map."
        }
        ClientRules::Lazer => {
            "Playback as in osu!lazer: every sound at the volume you set, and a volume under 5% counts as 5%. \
             The 6th start of a file stops its oldest one, and slider ticks stay as at the slider's start. Only what you hear changes, never the map."
        }
    }
}

// This list includes audio warnings for hits that were successfully written.
pub(crate) fn issue_label(count: usize) -> String {
    format!("{count} {} to review", if count == 1 { "issue" } else { "issues" })
}

pub fn selection_label(count: usize) -> String {
    format!("{count} {}", if count == 1 { "hit selected" } else { "hits selected" })
}

/// `problemTooltip`: the first ten problems, then how many more.
pub fn problem_tooltip(messages: &[&str]) -> String {
    let messages: Vec<&str> = messages.iter().copied().filter(|m| !m.is_empty()).collect();
    let mut lines: Vec<String> = messages.iter().take(10).map(|m| m.to_string()).collect();
    if messages.len() > 10 {
        lines.push(format!("and {} more", messages.len() - 10));
    }
    lines.join("\n")
}

/// `hitLaneCounts`.
/// One word per count (build 3 finding 35): a "moment" is a time with one or more sounds, a
/// "sound" is one lane at one moment.
pub fn sound_moment_lane_counts(sounds: usize, moments: usize, lanes: usize) -> String {
    let n = |count: usize, one: &str, many: &str| format!("{count} {}", if count == 1 { one } else { many });
    format!("{} · {} · {} shown", n(sounds, "sound", "sounds"), n(moments, "moment", "moments"), n(lanes, "lane", "lanes"))
}

/// The same switch in Preferences.
pub fn listen_as_row(ui: &mut egui::Ui, app: &mut Application) {
    ui.horizontal(|ui| {
        ui.label("Playback sounds like");
        for (client, name) in LISTEN_AS {
            if ui.selectable_label(app.listen_as() == client, name).on_hover_text(listen_as_tip(client)).clicked() {
                app.set_listen_as(client);
            }
        }
    });
}

/// The open difficulty's moments: the one count the status bar and Export say "moments" for.
pub fn moment_count(app: &Application) -> usize {
    app.document().map_or(0, |document| document.composer.hitsounds().moments().len())
}

/// `audioLabel`: the device's name, or "Audio output".
pub fn audio_label(device: &str) -> (String, String) {
    if device.is_empty() { ("Audio output".into(), "Audio output".into()) } else { (device.into(), format!("Audio output: {device}")) }
}

/// The keys of each wheel gesture over the grid in a preset (`WHEEL_HINTS`): rows, snap, zoom,
/// pan, seek; `None` where the preset has none.
pub fn wheel_hints(preset: &str) -> [Option<&'static str>; 5] {
    if preset == "osu!" {
        [Some("Ctrl+Shift+Wheel"), Some("Ctrl+Wheel"), Some("Alt+Wheel"), None, Some("Wheel")]
    } else {
        [Some("Ctrl+Shift+Wheel"), Some("Alt+Wheel"), Some("Ctrl+Wheel"), Some("Shift+Wheel"), None]
    }
}

/// `wheelIntent`: what a wheel tick over the timeline does (rows, snap, zoom, pan, seek).
pub fn wheel_intent(osu: bool, ctrl: bool, shift: bool, alt: bool, horizontal: bool, over_grid: bool) -> [bool; 5] {
    let rows = ctrl && shift;
    let snap = !horizontal && if osu { ctrl } else { alt && !ctrl };
    let zoom = !horizontal && if osu { alt && !ctrl } else { ctrl };
    let pan = horizontal || (!osu && shift);
    let seek = osu && (shift || over_grid);
    [rows, snap, zoom, pan, seek]
}

/// What the wheel does over the timeline with `keys` held, in a preset the user did not change.
pub fn preset_wheel(osu: bool, keys: WheelKeys) -> WheelAction {
    let ctrl = matches!(keys, WheelKeys::Ctrl | WheelKeys::CtrlShift);
    let shift = matches!(keys, WheelKeys::Shift | WheelKeys::CtrlShift);
    let [rows, snap, zoom, pan, seek] = wheel_intent(osu, ctrl, shift, keys == WheelKeys::Alt, false, true);
    match () {
        () if rows => WheelAction::LaneHeight,
        () if snap => WheelAction::Snap,
        () if zoom => WheelAction::Zoom,
        () if pan => WheelAction::Pan,
        () if seek && shift => WheelAction::SeekFar,
        () if seek => WheelAction::Seek,
        () => WheelAction::ScrollLanes,
    }
}

/// What the wheel does over the timeline with `keys` held.
pub fn wheel_action(app: &Application, osu: bool, keys: WheelKeys) -> WheelAction {
    app.wheel_choice(osu, keys).unwrap_or_else(|| preset_wheel(osu, keys))
}

/// `wheel_hints` with the user's own choices.
fn wheel_hints_now(app: &Application, osu: bool) -> [Option<&'static str>; 5] {
    [WheelAction::LaneHeight, WheelAction::Snap, WheelAction::Zoom, WheelAction::Pan, WheelAction::Seek]
        .map(|action| WheelKeys::ALL.into_iter().find(|keys| wheel_action(app, osu, *keys) == action).map(WheelKeys::name))
}

pub fn tool_title(name: &str, key: Option<&str>) -> String {
    match key.filter(|k| !k.is_empty()) {
        Some(key) => format!("{name} ({key})"),
        None => name.to_string(),
    }
}

/// `presetSummary`: the first-launch chooser's paragraph for a preset.
pub fn preset_summary(preset: &str) -> String {
    let osu = preset == "osu!";
    let lead = if osu { "osu! Editor: arrow keys move on snap, Space plays." } else { "DAW-like: the editor\u{2019}s default timeline shortcuts." };
    let tools = if osu { "1 Select, 2 Draw, 4 Erase, 5 Mute, 6 Ramp" } else { "1 Select, 2 Draw, 3 Erase, 4 More tools, 5 Mute, 6 Ramp" };
    let hints = wheel_hints(preset);
    let wheel: Vec<String> = [(2, "zooms"), (1, "steps the snap"), (3, "pans"), (4, "seeks")]
        .iter()
        .filter_map(|(i, verb)| hints[*i].map(|keys| format!("{keys} {verb}")))
        .collect();
    format!("{lead} Tools: {tools}. {}.", wheel.join(", "))
}

/// `hintsFor`: the hover hints for a zone (and, on the timeline, the tool and the wheel's gestures).
pub fn hints_for(zone: &str, tool: &str, wheel: [Option<&'static str>; 5]) -> Vec<(String, &'static str)> {
    let row = |keys: &str, action: &'static str| (keys.to_string(), action);
    match zone {
        "timeline" => {
            // A wheel row (zoom 2, seek 4) is left out when the preset has no wheel for it.
            let w = |i: usize, action: &'static str| wheel[i].map(|keys| (keys.to_string(), action));
            let rows: Vec<Option<(String, &'static str)>> = match tool {
                "Draw" => vec![Some(row("Click", "Place hit")), Some(row("Right-click", "Delete")), w(2, "Zoom")],
                "Erase" => vec![Some(row("Click / Drag", "Erase hits")), Some(row("Alt+Click", "Draw hit")), w(2, "Zoom")],
                "Mute" => vec![Some(row("Click / Drag", "Mute hits")), Some(row("Alt+Click", "Draw hit")), w(2, "Zoom")],
                "Grab" => vec![Some(row("Drag", "Pan timeline")), w(2, "Zoom"), w(4, "Seek")],
                "Range" => vec![Some(row("Drag", "Mark range")), Some(row("Ctrl+C / V", "Copy / Paste")), Some(row("Del", "Clear range"))],
                "Ramp" => vec![Some(row("Drag", "Ramp volume")), Some(row("Right-click", "Delete")), w(2, "Zoom")],
                _ => vec![Some(row("Drag", "Box select")), Some(row("Drag hit", "Move")), Some(row("Alt+Click", "Draw hit")), Some(row("Del", "Delete"))],
            };
            rows.into_iter().flatten().collect()
        }
        "ruler" => vec![
            row("Drag top strip", "Cycle range"),
            row("Drag right-to-left", "Skip range"),
            row("Click in range", "Cycle on/off"),
            row("Click outside", "Move playhead"),
            row("Drag ruler up/down", "Zoom"),
            row("Ctrl", "No snap"),
        ],
        "volume" => vec![row("Drag", "Adjust"), row("Alt+Drag", "Paint"), row("Ctrl+Drag", "Spread"), row("Shift+Drag", "Ramp")],
        "lanes" => vec![row("Click", "Audition & select"), row("M", "Mute"), row("S", "Solo"), row("Right-click", "Lane menu")],
        "mixer" => vec![row("Drag fader", "Lane volume"), row("M / S", "Mute / Solo"), row("Click", "Select lane")],
        "browser" => vec![row("Click", "Preview sample"), row("Double-click", "Use sample"), row("Right-click", "Options")],
        "inspector" => vec![row("Click", "Edit properties"), row("Enter", "Apply value")],
        "overview" => vec![row("Click / Drag", "Jump & pan song")],
        _ => Vec::new(),
    }
}

/// What the bar asks of the app's windows. The timeline zoom moved to the timeline's corner
/// sliders (P2-02 S3, `zoom_sliders.rs`).
pub enum Ask {
    Audio,
}

/// Label for the non-clipped status-bar Tap-Record pill while recording is armed.
pub fn tap_record_pill_label(midi_port: Option<&str>) -> String {
    match midi_port {
        Some(port) => {
            let short = if port.chars().count() > 28 { format!("{}…", port.chars().take(27).collect::<String>()) } else { port.to_string() };
            format!("Recording MIDI ({short}) · Esc or Click to stop")
        }
        None => "Recording taps · Press A–; while playing · Esc or Click to stop".into(),
    }
}

/// Disarms and commits active recording (routing hardware MIDI through `toggle_midi_recording`
/// with the open difficulty's snap divisor, and keyboard tap-record through `toggle_tap_recording`).
pub(crate) fn disarm_recording(app: &mut Application) -> Result<(), String> {
    if app.midi_recording_port_name().is_some() {
        let divisor = app.document().map(|d| d.composer.spacing.divisions());
        app.toggle_midi_recording(None, None, divisor).map(|_| ())
    } else {
        app.toggle_tap_recording().map(|_| ())
    }
}

/// Draws the bar. `zone` is where the pointer is (for the hints). `musical_typing` is the
/// Hitsounds/Drums Alt+K mode: an accent chip shows while it is on, and a click ends it.
pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, zone: &str, musical_typing: &mut bool) -> Option<Ask> {
    let p = &crate::theme::palette();
    let mut ask = None;
    let has_map = scene.is_some() && app.document().is_some();
    let busy = app.is_busy();
    // Paint the Logic Pro for iPad deep status-bar surface + crisp 1 px top divider across the full panel width.
    let bar = ui.max_rect();
    let compact = bar.width() < 1080.;
    let tight = bar.width() < 740.;
    // The buttons for a change on disk and for problems are nowhere else, so the speeds make room for them.
    let speed_menu = compact || (bar.width() < 1400. && (app.external_osu_changed() || !app.output_problems().is_empty()));
    let needs_attention = app.external_osu_changed() || !app.output_problems().is_empty() || busy || app.error().is_some();
    let full = egui::Rect::from_min_max(egui::pos2(bar.left() - 12.0, bar.top()), egui::pos2(bar.right() + 12.0, bar.bottom()));
    crate::tour_targets::record_union(ui.ctx(), crate::tour_targets::TourTarget::OverviewAndStatus, full);
    ui.painter().rect_filled(full, 0.0, p.status_bar_bg());
    ui.painter()
        .line_segment([egui::pos2(full.left(), full.top() + 0.5), egui::pos2(full.right(), full.top() + 0.5)], egui::Stroke::new(1.0, p.status_bar_border()));
    ui.horizontal_centered(|ui| {
        // The right part first: the left part then has only the room left, and is cut where it
        // meets it, so a long status or problem line no longer draws over the file name.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (text, tip) = audio_label(app.device_name());
            let device = if tight { "Audio" } else { text.as_str() };
            if ui.add(egui::Button::new(RichText::new(device).size(12.0).color(p.secondary)).frame(false)).on_hover_text(tip).clicked() {
                ask = Some(Ask::Audio);
            }
            if let Some(scene) = scene.filter(|_| has_map) {
                let bar_button = |text: &str, on: bool| {
                    egui::Button::new(RichText::new(text).size(12.0).color(if on { p.accent_text_on(p.selected) } else { p.secondary }))
                        .fill(if on { p.selected } else { p.control })
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(crate::theme::RADIUS_SMALL)
                        .min_size(egui::vec2(0.0, 22.0))
                };
                if *musical_typing
                    && ui
                        .add(bar_button("Typing", true).selected(true))
                        .on_hover_text("Musical Typing (Alt+K): A to ; play the visible rows top-down, without recording. Click or Alt+K to turn off")
                        .clicked()
                {
                    *musical_typing = false;
                }
                if app.tap_recording_armed() {
                    let midi_port = app.midi_recording_port_name().map(str::to_string);
                    let pill_text = tap_record_pill_label(midi_port.as_deref());
                    let tip = match midi_port.as_deref() {
                        Some(port) => format!("Recording MIDI from {port}. Press Esc or click here to stop and commit."),
                        None => "Space commits each pass into one Undo step. Press Esc or click here to stop recording.".to_string(),
                    };
                    let rec_btn = egui::Button::new(RichText::new(&pill_text).size(11.5).family(crate::theme::semi_family()).color(p.warning))
                        .fill(egui::Color32::from_rgba_unmultiplied(p.warning.r(), p.warning.g(), p.warning.b(), 28))
                        .stroke(egui::Stroke::new(1.0, p.warning))
                        .corner_radius(crate::theme::RADIUS_SMALL)
                        .min_size(egui::vec2(0.0, 22.0));
                    let resp = ui.add_enabled(!busy, rec_btn);
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !busy, &pill_text));
                    if resp.on_hover_text(tip).on_disabled_hover_text("Wait for the current background operation to finish.").clicked()
                        && let Err(error) = disarm_recording(app)
                    {
                        app.set_error(Some(error));
                    }
                }
                if !compact || !needs_attention {
                    let sounds = scene.moments.hits_by_time().map(|(_, _, hits)| hits.count()).sum();
                    let counts = sound_moment_lane_counts(sounds, moment_count(app), scene.lane_order.len());
                    let short = format!("{sounds} sounds · {} lanes", scene.lane_order.len());
                    ui.label(RichText::new(if tight { &short } else { &counts }).size(12.5).color(p.secondary)).on_hover_text(counts);
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                if has_map {
                    let speed = app.playback_speed();
                    let keep_pitch = app.preferences().keep_pitch;
                    // Tauri's speed and Pitch buttons (`legacy-chrome.css`): 11 px, active `#454545` + `#5ac8fa`.
                    let small = |text: String, on: bool| {
                        egui::Button::new(RichText::new(text).size(11.0).color(if on { p.accent_text_on(p.selected) } else { p.secondary }))
                            .fill(if on { p.selected } else { egui::Color32::TRANSPARENT })
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(crate::theme::RADIUS_SMALL)
                            .min_size(egui::vec2(0.0, 22.0))
                    };
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let speed_tip = if keep_pitch { "Playback speed (pitch preserved)" } else { "Playback speed (pitch follows speed)" };
                    if speed_menu {
                        let label = format!("{}%", (speed * 100.).round());
                        ui.menu_button(label, |ui| {
                            for s in PLAYBACK_SPEEDS {
                                if ui.add_enabled(!busy, egui::Button::selectable((speed - s).abs() < 1e-6, format!("{}%", (s * 100.).round()))).clicked() {
                                    app.set_speed(s);
                                    ui.close();
                                }
                            }
                            if ui.add_enabled(!busy, egui::Button::selectable(keep_pitch, "Keep pitch")).clicked() {
                                app.set_keep_pitch(!keep_pitch);
                            }
                            for (client, name) in LISTEN_AS {
                                let button = egui::Button::selectable(app.listen_as() == client, format!("Sound like {name}"));
                                if ui.add_enabled(!busy, button).on_hover_text(listen_as_tip(client)).clicked() {
                                    app.set_listen_as(client);
                                }
                            }
                        })
                        .response
                        .on_hover_text(speed_tip);
                    } else {
                        for s in PLAYBACK_SPEEDS {
                            let active = (speed - s).abs() < 1e-6;
                            let label = format!("{}%", (s * 100.0).round());
                            if ui.add_enabled(!busy, small(label, active)).on_hover_text(speed_tip).clicked() {
                                app.set_speed(s);
                            }
                        }
                        let tip =
                            if keep_pitch { "Keep pitch: On (click to pitch-shift with speed)" } else { "Keep pitch: Off (click to preserve song pitch)" };
                        ui.add_space(2.0);
                        if ui.add_enabled(!busy, small("Pitch".into(), keep_pitch)).on_hover_text(tip).clicked() {
                            app.set_keep_pitch(!keep_pitch);
                        }
                        for (client, name) in LISTEN_AS {
                            if ui.add_enabled(!busy, small(name.into(), app.listen_as() == client)).on_hover_text(listen_as_tip(client)).clicked() {
                                app.set_listen_as(client);
                            }
                        }
                    }
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(if app.transport_playing() { "Playing" } else { "Stopped" })
                            .size(12.5)
                            .family(crate::theme::semi_family())
                            .color(if app.transport_playing() { p.play } else { p.secondary }),
                    );
                    ui.label(RichText::new("•").size(8.0).color(p.muted));
                }
                let selected = scene.and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count);
                if selected > 0 && !(tight && needs_attention) {
                    ui.label(RichText::new(selection_label(selected)).color(p.accent_text_on(p.status_bar_bg())));
                }
                if app.external_osu_changed() {
                    ui.label(RichText::new(".osu changed on disk").color(p.warning));
                    if ui.add_enabled(!busy, egui::Button::new("Reload from disk")).clicked() {
                        app.reload_from_disk();
                    }
                    if ui.button("Keep my edits").clicked() {
                        app.dismiss_external_osu_change();
                    }
                }
                let problems: Vec<(String, f64)> = app.output_problems().iter().map(|pr| (pr.message.clone(), pr.time)).collect();
                if !problems.is_empty() {
                    let messages: Vec<&str> = problems.iter().map(|pr| pr.0.as_str()).collect();
                    ui.label(RichText::new(format!("⚠ {}", issue_label(problems.len()))).color(p.warning)).on_hover_text(problem_tooltip(&messages));
                    if ui.add_enabled(!busy, egui::Button::new("Next problem")).on_hover_text("F8 · Shift+F8 goes back").clicked() {
                        // The same command F8 runs: the next one, wrapping, at its time.
                        app.command("nextProblem");
                    }
                }
                if busy && ui.button("Cancel job").clicked() {
                    app.cancel_job();
                }
                let warnings = app.warnings();
                if !warnings.is_empty() {
                    let text = RichText::new(if ui.available_width() < 110. { "⚠" } else { "Audio warnings" }).size(12.0).color(p.warning);
                    let (button, _) = egui::containers::menu::MenuButton::from_button(
                        egui::Button::new(text)
                            .fill(p.control)
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(crate::theme::RADIUS_SMALL)
                            .min_size(egui::vec2(0.0, 22.0)),
                    )
                    .ui(ui, |ui| {
                        for w in warnings {
                            ui.label(w);
                        }
                    });
                    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Audio warnings"));
                    button.on_hover_text("Audio warnings");
                }
                // The status line, or the hover hints when nothing more urgent is said; last, so a narrow
                // window cuts them before the problem and disk-change buttons.
                let status = app
                    .error()
                    .map(str::to_string)
                    .unwrap_or_else(|| if app.status().is_empty() && busy { "Working…".into() } else { app.status().to_string() });
                let priority = app.error().is_some() || busy;
                let osu = app.live_sync_osu_scroll_active() || app.preferences().key_preset == "osu!";
                let hints = if has_map && !priority { hints_for(zone, crate::tools::name(app.tool()), wheel_hints_now(app, osu)) } else { Vec::new() };
                if hints.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&status).size(13.0).color(if app.error().is_some() { p.error } else { p.secondary })).truncate())
                        .on_hover_text(&status);
                } else {
                    if !warnings.is_empty() || !problems.is_empty() || app.external_osu_changed() || (selected > 0 && !(tight && needs_attention)) {
                        ui.label(RichText::new("·").small().color(p.muted));
                    }
                    for (i, (keys, action)) in hints.into_iter().enumerate() {
                        if ui.available_width() < 130. {
                            break;
                        }
                        if i > 0 {
                            ui.label(RichText::new("·").small().color(p.muted));
                        }
                        ui.label(RichText::new(keys).monospace().small().background_color(p.control));
                        ui.label(RichText::new(action).small().color(p.secondary));
                    }
                }
            });
        });
    });
    ask
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn the_status_bar_helpers_equal_the_recorded_js() {
        let c: Value = serde_json::from_str(include_str!("cases/status.json")).unwrap();
        for x in c["counts"].as_array().unwrap() {
            let n = x[0].as_u64().unwrap() as usize;
            assert_eq!(issue_label(n), x[1].as_str().unwrap());
            assert_eq!(selection_label(n), x[2].as_str().unwrap());
        }
        for x in c["tips"].as_array().unwrap() {
            let messages: Vec<&str> = x[0].as_array().unwrap().iter().map(|m| m["message"].as_str().unwrap()).collect();
            assert_eq!(problem_tooltip(&messages), x[1].as_str().unwrap(), "{x}");
        }
        for x in c["audio"].as_array().unwrap() {
            let (text, aria) = audio_label(x[0].as_str().unwrap());
            assert_eq!((text.as_str(), aria.as_str()), (x[1]["text"].as_str().unwrap(), x[1]["ariaLabel"].as_str().unwrap()));
        }
        for x in c["zoom"].as_array().unwrap() {
            assert_eq!(crate::zoom_sliders::zoom_slider_value(x[0].as_f64().unwrap_or(f64::NAN)), x[1].as_f64().unwrap(), "{x}");
        }
        for x in c["hints"].as_array().unwrap() {
            let got = hints_for(x[0].as_str().unwrap_or(""), x[1].as_str().unwrap(), wheel_hints(x[2].as_str().unwrap()));
            let want: Vec<(String, &str)> =
                x[3].as_array().unwrap().iter().map(|h| (h["keys"].as_str().unwrap().to_string(), h["action"].as_str().unwrap())).collect();
            assert_eq!(got, want, "{x}");
        }
        for x in c["presets"].as_array().unwrap() {
            assert_eq!(preset_summary(x[0].as_str().unwrap()), x[1].as_str().unwrap());
            let keys = wheel_hints(x[0].as_str().unwrap());
            for (i, name) in ["rows", "snap", "zoom", "pan", "seek"].iter().enumerate() {
                assert_eq!(keys[i], x[2][name].as_str(), "{x} {name}");
            }
        }
        for x in c["titles"].as_array().unwrap() {
            assert_eq!(tool_title(x[0].as_str().unwrap(), x[1].as_str()), x[2].as_str().unwrap());
        }
        for x in c["intents"].as_array().unwrap() {
            let b = |k: &str| x[0][k].as_bool().unwrap();
            let got = wheel_intent(b("osu"), b("ctrl"), b("shift"), b("alt"), b("horizontal"), b("overGrid"));
            for (i, name) in ["rows", "snap", "zoom", "pan", "seek"].iter().enumerate() {
                assert_eq!(got[i], x[1][name].as_bool().unwrap(), "{x} {name}");
            }
        }
    }

    #[test]
    fn the_hints_follow_the_users_wheel() {
        let mut app = Application::headless();
        for preset in ["osu!", "DAW"] {
            app.choose_key_preset(preset);
            assert_eq!(wheel_hints_now(&app, preset == "osu!"), wheel_hints(preset), "{preset}");
        }
        app.choose_wheel(WheelKeys::None, Some(WheelAction::Zoom));
        app.choose_wheel(WheelKeys::Ctrl, Some(WheelAction::Nothing));
        assert_eq!(wheel_hints_now(&app, false)[2], Some("Wheel"));
        assert_eq!(wheel_hints_now(&app, true), wheel_hints("osu!"), "the other preset keeps its own");
    }

    #[test]
    fn issue_counts_cover_warnings_and_omissions() {
        assert_eq!(issue_label(0), "0 issues to review");
        assert_eq!(issue_label(1), "1 issue to review");
        assert_eq!(issue_label(2), "2 issues to review");
        assert_eq!(issue_label(17), "17 issues to review");
    }

    #[test]
    fn the_counts_use_one_word_each() {
        assert_eq!(sound_moment_lane_counts(15, 10, 4), "15 sounds · 10 moments · 4 lanes shown");
        assert_eq!(sound_moment_lane_counts(1, 1, 1), "1 sound · 1 moment · 1 lane shown");
    }

    /// Build 3 finding 35: the status bar's "moments" is the same count Export says, and a stacked
    /// moment (two sounds at one time) counts once as a moment and twice as sounds.
    #[test]
    fn kittest_the_status_bar_counts_moments_like_export() {
        use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map};
        use egui_kittest::kittest::Queryable;
        let scratch = dawsu_test_support::Scratch::new("kittest-status-moments");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, source);
        harness.run_steps(2);
        let n = harness.state();
        let moments = moment_count(&n.app);
        let scene = n.scene.as_ref().expect("a scene");
        let sounds: usize = scene.moments.hits_by_time().map(|(_, _, hits)| hits.count()).sum();
        assert!(moments > 0 && sounds > moments, "the map has a stacked moment: {sounds} sounds, {moments} moments");
        let label = sound_moment_lane_counts(sounds, moments, scene.lane_order.len());
        assert!(harness.query_by_label(&label).is_some(), "the status bar says {label}");

        // Delete lanes until one object's moment has no sound left: it is still a moment.
        let lanes: Vec<_> = n.app.document().unwrap().composer.hitsounds().lanes().iter().map(|l| l.identity.clone()).collect();
        let has_empty = |n: &crate::Native| n.app.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.hits().count() == 0);
        for lane in lanes {
            if has_empty(harness.state()) {
                break;
            }
            let (map, revision) = {
                let d = harness.state().app.document().unwrap();
                (d.path.clone(), d.composer.history.version())
            };
            let _ = harness.state_mut().app.delete_lane(&map, &lane, revision);
            harness.run_steps(2);
        }
        let n = harness.state();
        assert!(has_empty(n), "a moment with no sound");
        let export_moments = n.app.document().unwrap().composer.hitsounds().moments().len();
        let scene = n.scene.as_ref().expect("a scene");
        let sounds: usize = scene.moments.hits_by_time().map(|(_, _, hits)| hits.count()).sum();
        assert!(sounds < export_moments, "{sounds} sounds, {export_moments} moments");
        let label = sound_moment_lane_counts(sounds, export_moments, scene.lane_order.len());
        assert!(harness.query_by_label(&label).is_some(), "the status bar says Export's {export_moments} moments: {label}");
    }

    #[test]
    fn tap_record_pill_label_reflects_keyboard_a_to_semicolon_and_midi_port() {
        let kb = tap_record_pill_label(None);
        assert!(kb.contains("A–;"), "expected accurate A–; keys, got {kb}");
        assert!(!kb.contains("Numpad"), "must not advertise unsupported Numpad keys: {kb}");
        assert!(kb.contains("Esc"), "expected Esc disarm hint: {kb}");

        let midi = tap_record_pill_label(Some("TD-17"));
        assert!(midi.contains("TD-17") && midi.contains("MIDI"), "expected MIDI port in {midi}");

        let long_midi = tap_record_pill_label(Some("USB MIDI Interface Port With A Very Long Driver Name"));
        assert!(long_midi.contains('…') && long_midi.chars().count() < 80, "long port name must truncate cleanly: {long_midi}");
    }
}
