//! VST3 Settings & State (MAP.md W3-1 left it for W4-4; Tauri `lanes.js` `openDrumVstModal`):
//! the drum VST3 instrument's picker, live or sample playback, its window, its state to a file or
//! to the map's session, Unload, and the render plan with Render drums to WAVs.

use dawsu_application::bounce_plan::BounceAudioFormat;
use dawsu_application::drum_view::DrumView;
use dawsu_application::{Application, VelocityExportMode};
use eframe::egui::{self, RichText};
use std::path::PathBuf;

#[derive(Default)]
pub struct DrumVstWindow {
    pub open: bool,
    /// The installed plug-ins (label, path), read when the window opens and on Refresh.
    installed: Option<Vec<(String, PathBuf)>>,
    picked: Option<PathBuf>,
    exact: bool,
    status: String,
    render: String,
    /// The render plan's line, read again each second (not each frame) and when Exact changes.
    plan: Option<(f64, bool, String)>,
}

impl DrumVstWindow {
    pub fn show(&mut self) {
        *self = DrumVstWindow { open: true, ..DrumVstWindow::default() };
    }
}

fn mode(exact: bool) -> VelocityExportMode {
    if exact { VelocityExportMode::ExactPerVolume } else { VelocityExportMode::Tiered { max_interval: 20 } }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn window(ctx: &egui::Context, app: &mut Application, drums: &mut DrumView, state: &mut DrumVstWindow) {
    if !state.open {
        return;
    }
    if state.installed.is_none() {
        let list: Vec<(String, PathBuf)> = dawsu_application::vst3::list_installed_vst3_in(app.drum_vst_search_dirs()).into_iter().map(|p| (p.label, p.path)).collect();
        state.status = if list.is_empty() { "No VST3 plug-ins found in the system VST3 folder. Use Browse… to pick one.".into() } else { format!("Found {} in your VST3 folder.", plural(list.len(), "installed VST3 plug-in", "installed VST3 plug-ins")) };
        state.installed = Some(list);
    }
    let live = app.drum_vst().map(|v| (v.plugin_name.clone(), v.plugin_path.clone(), v.is_enabled(), v.routed_notes().len()));
    let loaded = live.is_some();
    let p = &crate::theme::palette();
    let mut load = None;
    let mut open = true;
    let mut spec = crate::chrome::ModalSpec::new("drum-vst", "Drum instrument (VST3)", 620.0);
    spec.radius = 12;
    spec.backdrop_alpha = 166;
    let mut render_now = false;
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            let line = match &live {
                None if state.status.is_empty() => "No VST3 drum instrument loaded.".to_string(),
                None => state.status.clone(),
                Some((name, _, true, lanes)) => format!("Live · {lanes} mapped lanes · {}", if name.is_empty() { "VST3" } else { name }),
                Some((name, ..)) => format!("Sample playback (loaded: {})", if name.is_empty() { "VST3" } else { name }),
            };
            ui.label(RichText::new(line).small().color(p.secondary));
            let mut enabled = live.as_ref().is_some_and(|l| l.2);
            let was_enabled = enabled;
            crate::chrome::switch_row(ui, &mut enabled, "Play the drum rows through the VST3 instrument", loaded);
            if enabled != was_enabled {
                drums.sync_app(app);
                app.set_drum_vst_enabled(enabled);
            }
            ui.separator();
            let installed = state.installed.clone().unwrap_or_default();
            ui.horizontal(|ui| {
                let current = state.picked.clone().or_else(|| live.as_ref().map(|l| PathBuf::from(&l.1)));
                let shown = current.as_ref().map_or_else(
                    || if installed.is_empty() { "No .vst3 plug-ins found in VST3 folder".to_string() } else { "Choose VST3 drum instrument…".to_string() },
                    |path| installed.iter().find(|i| &i.1 == path).map_or_else(|| path.display().to_string(), |i| i.0.clone()),
                );
                egui::ComboBox::from_id_salt("drum-vst-pick").selected_text(shown).width(260.0).show_ui(ui, |ui| {
                    for (label, path) in &installed {
                        if ui.selectable_label(current.as_ref() == Some(path), label).clicked() {
                            state.picked = Some(path.clone());
                        }
                    }
                });
                if crate::chrome::primary_button(ui, "Load", state.picked.is_some()).clicked() {
                    load = state.picked.clone();
                }
                if crate::chrome::secondary_button(ui, "Browse…", true).clicked()
                    && let Some(path) = rfd::FileDialog::new().set_title("Choose a VST3 instrument").add_filter("VST3 plug-in", &["vst3"]).pick_file()
                {
                    load = Some(path);
                }
                if crate::chrome::secondary_button(ui, "Refresh", true).clicked() {
                    state.installed = None;
                }
            });
            ui.horizontal_wrapped(|ui| {
                if crate::chrome::secondary_button(ui, "Open instrument", loaded).clicked()
                    && let Err(error) = app.open_drum_vst_editor()
                {
                    state.status = error;
                }
                if crate::chrome::secondary_button(ui, "Save state…", loaded).clicked()
                    && let Some(path) = rfd::FileDialog::new().set_title("Save Drum VST3 state").set_file_name("drums-state.bin").add_filter("VST3 state", &["bin", "vststate"]).save_file()
                {
                    state.status = match app.save_drum_vst_session_state().map_err(|e| e.to_string()).and_then(|b64| std::fs::write(&path, b64.as_bytes()).map_err(|e| e.to_string())) {
                        Ok(()) => format!("Saved state to {}", path.display()),
                        Err(error) => error,
                    };
                }
                if crate::chrome::secondary_button(ui, "Load state…", loaded).clicked()
                    && let Some(path) = rfd::FileDialog::new().set_title("Load Drum VST3 state").add_filter("VST3 state", &["bin", "vststate"]).pick_file()
                {
                    state.status = match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|raw| app.restore_drum_vst_state_b64(raw.trim()).map_err(|e| e.to_string())) {
                        Ok(()) => format!("Loaded state from {}", path.display()),
                        Err(error) => error,
                    };
                }
                if crate::chrome::secondary_button(ui, "Save to session", loaded).clicked() {
                    state.status = match app.save_drum_vst_session_state() {
                        Ok(_) => "Instrument preset saved to this map's session.".into(),
                        Err(error) => error.to_string(),
                    };
                }
                if crate::chrome::danger_button(ui, "Unload", false, loaded).clicked() {
                    app.unload_drum_vst();
                    drums.sync_app(app);
                }
            });
            ui.separator();
            crate::chrome::switch_row(ui, &mut state.exact, "Exact per-volume WAVs (off = Tiered)", true);
            let now = ui.input(|i| i.time);
            let stale = state.plan.as_ref().is_none_or(|(at, exact, _)| now - at > 1.0 || *exact != state.exact);
            let plan = if !stale {
                state.plan.as_ref().map(|p| p.2.clone()).unwrap_or_default()
            } else if loaded {
                drums.sync_app(app);
                match app.plan_drum_vst_render(mode(state.exact)) {
                    Ok(plan) => format!("{} → {} ({}).", plural(plan.assignments.len(), "mapped hit", "mapped hits"), plural(plan.jobs.len(), "WAV file", "WAV files"), if state.exact { "exact per-volume" } else { "tiered velocity" }),
                    Err(error) => error,
                }
            } else {
                "Load a VST3 drum instrument to render WAVs.".into()
            };
            if stale {
                state.plan = Some((now, state.exact, plan.clone()));
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            }
            ui.label(RichText::new(plan).small().color(p.secondary));
            if !state.render.is_empty() {
                ui.label(RichText::new(&state.render).small());
            }
        });
        let mut close_now = false;
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::primary_button(ui, "Render drums to WAVs…", loaded).clicked() {
                    render_now = true;
                }
                if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                    close_now = true;
                }
            });
        });
        if close_now {
            m.close();
        }
    });
    if render_now {
        drums.sync_app(app);
        state.render = match app.render_drum_vst_with_options(mode(state.exact), BounceAudioFormat::Wav16, false, true) {
            Ok((plan, outputs)) => {
                drums.sync_app(app);
                format!("Staged {} and switched {} onto lanes (written to the mapset when you Save).", plural(outputs.len(), "WAV file", "WAV files"), plural(plan.assignments.len(), "mapped hit", "mapped hits"))
            }
            Err(error) => error,
        };
    }
    if let Some(path) = load {
        // The plug-in loads on the UI thread, as the instrument slot's pick does.
        match app.load_drum_vst(path, None) {
            Ok(_) => {
                drums.sync_app(app);
                state.status.clear();
            }
            Err(error) => state.status = error.to_string(),
        }
    }
    if !open {
        state.open = false;
    }
}
