use super::{Prefs, asio_driver_missing, buffer_error, can_apply, caption, midi_port_label, scan_summary, selected_midi_port_index, toast};
use crate::colour::js_number;
use dawsu_application::desktop_services::audio_output_settings;
use dawsu_application::{Application, OutputBackend};
use eframe::egui::{self, RichText};

fn backend_id(backend: OutputBackend) -> String {
    serde_json::to_value(backend).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

/// Reads the output settings for `backend` (the saved one when `None`), as `audio_outputs` does.
fn load_audio(app: &Application, state: &mut Prefs, backend: Option<OutputBackend>) {
    let snapshot = audio_output_settings(app, backend);
    state.backend = Some(snapshot.backend);
    state.device = snapshot.device.clone().unwrap_or_default();
    state.buffer = snapshot.buffer_ms.map(|ms| ms.to_string()).unwrap_or_default();
    state.apply_error.clear();
    state.audio = Some(snapshot);
}

pub(super) fn audio(ui: &mut egui::Ui, app: &mut Application, state: &mut Prefs) {
    let p = &crate::theme::palette();
    if state.audio.is_none() {
        load_audio(app, state, None);
    }
    let Some(config) = state.audio.clone() else { return };
    let backend = state.backend.unwrap_or(config.backend);
    let id = backend_id(backend);
    let locked = app.is_playing() || app.is_busy();
    let load_error = config.error.clone().unwrap_or_default();
    ui.label(RichText::new("Output device").strong());
    if !config.current.is_empty() {
        caption(ui, &format!("Active: {}{}", config.current, config.effective_buffer_ms.map(|ms| format!(" ({ms} ms)")).unwrap_or_default()));
    }
    let mut reload = None;
    crate::controls::enabled_ui(ui, !locked, |ui| {
        egui::Grid::new("pref-audio").num_columns(2).show(ui, |ui| {
            ui.label("Backend");
            let shown = config.available.iter().find(|b| b.id == backend).map_or("", |b| b.label);
            crate::controls::combo("pref-backend").selected_text(shown).show_ui(ui, |ui| {
                for option in &config.available {
                    if ui.selectable_label(option.id == backend, option.label).clicked() && option.id != backend {
                        reload = Some(option.id);
                    }
                }
            });
            ui.end_row();
            ui.label("Device");
            let none = if id == "asio" { "Choose an ASIO driver" } else { "Device default" };
            let shown = config.devices.iter().find(|d| d.id == state.device).map_or(none, |d| d.name.as_str()).to_string();
            crate::controls::enabled_ui(ui, load_error.is_empty(), |ui| {
                crate::controls::combo("pref-device").selected_text(shown).width(300.0).show_ui(ui, |ui| {
                    if ui.selectable_label(state.device.is_empty(), none).clicked() {
                        state.device.clear();
                        state.apply_error.clear();
                    }
                    for device in &config.devices {
                        if ui.selectable_label(device.id == state.device, &device.name).clicked() {
                            state.device = device.id.clone();
                            state.apply_error.clear();
                        }
                    }
                });
            });
            ui.end_row();
            ui.label("Buffer (ms)");
            if ui.add(egui::TextEdit::singleline(&mut state.buffer).hint_text("Device default").desired_width(120.0)).changed() {
                state.apply_error.clear();
            }
            ui.end_row();
        });
    });
    if let Some(next) = reload {
        load_audio(app, state, Some(next));
    }
    if id == "mme" {
        caption(ui, "MME enforces a 60 ms (3 × 20 ms) minimum hardware queue.");
    }
    for message in [load_error.clone(), buffer_error(&id, &state.buffer), state.apply_error.clone()].into_iter().filter(|m| !m.is_empty()) {
        ui.label(RichText::new(message).color(p.error));
    }
    if asio_driver_missing(&id, &state.device) && load_error.is_empty() {
        caption(ui, "Choose an ASIO driver first.");
    }
    ui.horizontal(|ui| {
        if crate::chrome::primary_button(ui, "Apply output", can_apply(locked, &load_error, &id, &state.device, &state.buffer)).clicked() {
            let ms = if state.buffer.is_empty() { None } else { Some(js_number(&state.buffer) as u32) };
            let device = Some(state.device.clone()).filter(|d| !d.is_empty());
            match app.set_output_settings(backend, device, ms) {
                Ok(()) => {
                    load_audio(app, state, Some(backend));
                    let current = state.audio.as_ref().map(|a| a.current.clone()).unwrap_or_default();
                    toast("success", "Audio output updated", if current.is_empty() { "Active device applied.".into() } else { current });
                }
                Err(error) => {
                    toast("error", "Audio output", error.clone());
                    state.apply_error = error;
                }
            }
        }
        if app.is_playing() {
            caption(ui, "Stop playback to switch output device.");
        }
    });
    ui.separator();
    ui.label(RichText::new("Playback").strong());
    ui.horizontal(|ui| {
        ui.label("Song offset (ms)");
        let mut offset = app.song_offset();
        if ui.add(egui::DragValue::new(&mut offset).range(-60000.0..=60000.0).speed(1.0)).changed() {
            app.set_song_offset(offset);
        }
    });
    let mut back = app.preferences().return_on_stop;
    if crate::chrome::switch_row(ui, &mut back, "Return playhead to start position on Stop", true).changed() {
        app.update_preferences(|p| p.return_on_stop = back);
        app.save_preferences();
    }
    let mut pitch = app.preferences().keep_pitch;
    if crate::chrome::switch_row(ui, &mut pitch, "Keep song pitch when playback speed is slowed or sped up", true).changed() {
        app.set_keep_pitch(pitch);
    }
}

/// MIDI input port, VST3 plug-ins (scan, retry blocked, drum-map toggle) and SoundFont / SFZ test.
pub(super) fn midi_and_vst3(ui: &mut egui::Ui, app: &mut Application, state: &mut Prefs) {
    let p = &crate::theme::palette();
    if state.midi_ports.is_none() {
        state.midi_ports = Some(dawsu_application::list_midi_input_ports());
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("MIDI input").strong());
        if ui.button("Refresh").clicked() {
            state.midi_ports = Some(dawsu_application::list_midi_input_ports());
            state.midi_error.clear();
        }
    });
    caption(ui, "MIDI Record in the transport bar listens on this port.");
    let ports = state.midi_ports.clone().unwrap_or_default();
    let saved = app.preferences().midi_input_port.clone();
    let has_saved = saved.as_deref().map(str::trim).is_some_and(|s| !s.is_empty());
    if ports.is_empty() && !has_saved {
        caption(ui, "No MIDI input ports found. Connect a MIDI keyboard or drum pad, then press Refresh.");
    } else {
        if ports.is_empty() {
            caption(ui, "No MIDI input ports connected. Connect a device and press Refresh, or reset to First available port.");
        }
        let selected_idx = selected_midi_port_index(saved.as_deref(), &ports);
        let shown = midi_port_label(saved.as_deref(), &ports);
        let mut picked: Option<Option<(usize, String)>> = None;
        ui.horizontal(|ui| {
            ui.label("Input port");
            crate::controls::combo("pref-midi-port").selected_text(shown).width(300.0).show_ui(ui, |ui| {
                if ui.selectable_label(!has_saved, "First available port").clicked() {
                    picked = Some(None);
                }
                for (index, name) in ports.iter().enumerate() {
                    if ui.selectable_label(selected_idx == Some(index), name).clicked() {
                        picked = Some(Some((index, name.clone())));
                    }
                }
            });
        });
        if let Some(choice) = picked {
            match choice {
                None => {
                    app.set_midi_input_port(None);
                    match app.select_midi_input_port(None) {
                        Ok(_) => state.midi_error.clear(),
                        Err(err) => state.midi_error = err,
                    }
                }
                Some((idx, name)) => {
                    app.set_midi_input_port(Some(name));
                    match app.select_midi_input_port(Some(idx)) {
                        Ok(_) => state.midi_error.clear(),
                        Err(err) => state.midi_error = err,
                    }
                }
            }
        }
    }
    if !state.midi_error.is_empty() {
        ui.label(RichText::new(&state.midi_error).color(p.error));
    }
    ui.separator();
    if state.scanning {
        if let Some(result) = app.poll_vst3_scan() {
            state.scanning = false;
            state.scan = Some(result.map_err(|e| e.to_string()).and_then(|r| serde_json::to_value(r).map_err(|e| e.to_string())));
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("VST3 plug-ins").strong());
        if crate::controls::add_enabled(ui, !state.scanning, egui::Button::new(if state.scanning { "Scanning…" } else { "Scan VST3 plug-ins" })).clicked() {
            app.spawn_vst3_scan(false);
            state.scanning = true;
        }
    });
    caption(
        ui,
        "Scans the system VST3 folder. Keysound tracks and the drum instrument can use the instruments found. A scan opens every plug-in, so it can take minutes.",
    );
    match &state.scan {
        Some(Err(error)) => {
            ui.label(RichText::new(error).color(p.error));
        }
        Some(Ok(report)) => {
            let plugins = report["plugins"].as_array().cloned().unwrap_or_default();
            let instruments = plugins.iter().filter(|p| p["is_instrument"].as_bool() == Some(true)).count();
            let skipped = report["skipped"].as_array().map_or(0, Vec::len);
            caption(ui, &scan_summary(plugins.len(), instruments, skipped));
            let blocked = report["blocked"].as_array().map_or(0, Vec::len);
            if blocked > 0 {
                ui.horizontal(|ui| {
                    caption(ui, &format!("{blocked} {} skipped after an earlier scan crash or timeout.", if blocked == 1 { "plug-in" } else { "plug-ins" }));
                    if crate::controls::add_enabled(ui, !state.scanning, egui::Button::new("Retry blocked plug-ins")).clicked() {
                        app.spawn_vst3_scan(true);
                        state.scanning = true;
                    }
                });
            }
            egui::ScrollArea::vertical().id_salt("pref-plugins").max_height(180.0).show(ui, |ui| {
                for plugin in &plugins {
                    let kind = if plugin["is_instrument"].as_bool() == Some(true) {
                        " · Instrument"
                    } else if plugin["is_effect"].as_bool() == Some(true) {
                        " · Effect"
                    } else {
                        ""
                    };
                    ui.horizontal(|ui| {
                        ui.label(plugin["name"].as_str().unwrap_or(""));
                        caption(ui, &format!("{}{kind}", plugin["vendor"].as_str().unwrap_or("")));
                    });
                }
            });
        }
        None => {}
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(RichText::new("SoundFont / SFZ sampler").strong());
        if ui.button("Test .sf2 / .sfz…").clicked()
            && let Some(path) = rfd::FileDialog::new().set_title("Pick a SoundFont or SFZ").add_filter("SoundFont or SFZ", &["sf2", "sfz"]).pick_file()
        {
            state.soundfont = Some(app.inspect_soundfont_file(&path).and_then(|s| serde_json::to_value(s).map_err(|e| e.to_string())));
        }
    });
    caption(ui, "Plays .sf2 and .sfz instruments directly without a VST3 plug-in. Attach one to a keysound track in the Keysounds Inspector.");
    match &state.soundfont {
        Some(Err(error)) => {
            ui.label(RichText::new(error).color(p.error));
        }
        Some(Ok(summary)) => {
            let regions = summary["regionCount"].as_u64().unwrap_or(0);
            let presets = summary["presets"].as_array().map_or(0, Vec::len);
            caption(
                ui,
                &format!(
                    "{} ({}) · {regions} region{}{}",
                    summary["name"].as_str().unwrap_or(""),
                    summary["format"].as_str().unwrap_or("").to_uppercase(),
                    if regions == 1 { "" } else { "s" },
                    if presets > 1 { format!(" · {presets} presets") } else { String::new() }
                ),
            );
            if ui.button("Preview C4").clicked() {
                let path = std::path::PathBuf::from(summary["path"].as_str().unwrap_or(""));
                if let Err(error) = app.audition_soundfont_note(&path, 0, 60, 100, 300.0) {
                    state.soundfont = Some(Err(error));
                }
            }
        }
        None => {}
    }
}
