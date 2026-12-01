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
    /// Render drums to WAVs, and a plug-in load, running on their own threads (`jobs.rs`).
    rendering: Option<crate::jobs::Pending<Result<String, String>>>,
    loading: Option<crate::jobs::Pending<Result<(), String>>>,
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

pub fn window(ctx: &egui::Context, app: &mut Application, drums: &mut DrumView, state: &mut DrumVstWindow, jobs: &crate::jobs::Jobs) {
    if let Some(answer) = state.rendering.as_ref().and_then(crate::jobs::Pending::poll) {
        state.rendering = None;
        state.render = answer.and_then(|a| a).unwrap_or_else(|error| error);
    }
    if let Some(answer) = state.loading.as_ref().and_then(crate::jobs::Pending::poll) {
        state.loading = None;
        match answer.and_then(|a| a) {
            Ok(()) => {
                drums.sync_app(app);
                state.status.clear();
            }
            Err(error) => state.status = error,
        }
    }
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
    egui::Window::new("Drum instrument (VST3)").id(egui::Id::unique("drum-vst")).open(&mut open).collapsible(false).default_width(560.0).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(ctx, |ui| {
        let line = match &live {
            None if state.status.is_empty() => "No VST3 drum instrument loaded.".to_string(),
            None => state.status.clone(),
            Some((name, _, true, lanes)) => format!("Live · {lanes} mapped lanes · {}", if name.is_empty() { "VST3" } else { name }),
            Some((name, ..)) => format!("Sample playback (loaded: {})", if name.is_empty() { "VST3" } else { name }),
        };
        ui.label(RichText::new(line).small().color(p.secondary));
        let mut enabled = live.as_ref().is_some_and(|l| l.2);
        if ui.add_enabled(loaded, egui::Checkbox::new(&mut enabled, "Play the drum rows through the VST3 instrument")).changed() {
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
            if ui.add_enabled(state.picked.is_some(), egui::Button::new("Load")).clicked() {
                load = state.picked.clone();
            }
            if ui.button("Browse…").clicked()
                && let Some(path) = rfd::FileDialog::new().set_title("Choose a VST3 instrument").add_filter("VST3 plug-in", &["vst3"]).pick_file()
            {
                load = Some(path);
            }
            if ui.button("Refresh").clicked() {
                state.installed = None;
            }
        });
        ui.add_enabled_ui(loaded, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Open instrument").clicked()
                    && let Err(error) = app.open_drum_vst_editor()
                {
                    state.status = error;
                }
                if ui.button("Save state…").clicked()
                    && let Some(path) = rfd::FileDialog::new().set_title("Save Drum VST3 state").set_file_name("drums-state.bin").add_filter("VST3 state", &["bin", "vststate"]).save_file()
                {
                    state.status = match app.save_drum_vst_session_state().map_err(|e| e.to_string()).and_then(|b64| std::fs::write(&path, b64.as_bytes()).map_err(|e| e.to_string())) {
                        Ok(()) => format!("Saved state to {}", path.display()),
                        Err(error) => error,
                    };
                }
                if ui.button("Load state…").clicked()
                    && let Some(path) = rfd::FileDialog::new().set_title("Load Drum VST3 state").add_filter("VST3 state", &["bin", "vststate"]).pick_file()
                {
                    state.status = match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|raw| app.restore_drum_vst_state_b64(raw.trim()).map_err(|e| e.to_string())) {
                        Ok(()) => format!("Loaded state from {}", path.display()),
                        Err(error) => error,
                    };
                }
                if ui.button("Save to session").clicked() {
                    state.status = match app.save_drum_vst_session_state() {
                        Ok(_) => "Instrument preset saved to this map's session.".into(),
                        Err(error) => error.to_string(),
                    };
                }
                if ui.button("Unload").clicked() {
                    app.unload_drum_vst();
                    drums.sync_app(app);
                }
            });
        });
        ui.separator();
        ui.checkbox(&mut state.exact, "Exact per-volume WAVs (off = Tiered)");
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
        if ui.add_enabled(loaded && state.rendering.is_none(), egui::Button::new("Render drums to WAVs…")).clicked() {
            drums.sync_app(app);
            // The render runs on its own thread, with Cancel on the busy screen (plan task 3).
            let exact = state.exact;
            state.rendering = Some(jobs.spawn("Rendering drums to WAVs…", Some(app.bounce_cancel.clone()), move |app| {
                app.render_drum_vst_with_options(mode(exact), BounceAudioFormat::Wav16, false, true)
                    .map(|(plan, outputs)| format!("Staged {} and switched {} onto lanes (written to the mapset when you Save).", plural(outputs.len(), "WAV file", "WAV files"), plural(plan.assignments.len(), "mapped hit", "mapped hits")))
            }));
        }
        if !state.render.is_empty() {
            ui.label(RichText::new(&state.render).small());
        }
    });
    if let Some(path) = load.filter(|_| state.loading.is_none()) {
        // The plug-in loads on its own thread; a load cannot be cancelled (plan task 4).
        let name = format!("Loading {}…", path.file_stem().map_or_else(|| "the plug-in".into(), |s| s.to_string_lossy().into_owned()));
        state.loading = Some(jobs.spawn(&name, None, move |app| app.load_drum_vst(path, None).map(|_| ()).map_err(|e| e.to_string())));
    }
    if !open {
        state.open = false;
    }
}
