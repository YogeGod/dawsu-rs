//! VST3 Settings & State (MAP.md W3-1 left it for W4-4; Tauri `lanes.js` `openDrumVstModal`):
//! the drum VST3 instrument's picker, live or sample playback, its window, its state to a file or
//! to the map's session, Unload, and the render plan with Render drums to WAVs.

use dawsu_application::bounce_plan::BounceAudioFormat;
use dawsu_application::drum_view::DrumView;
use dawsu_application::{Application, VelocityExportMode};
use eframe::egui::{self, RichText};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Default)]
pub struct DrumVstWindow {
    pub open: bool,
    /// The installed plug-ins (label, path), scanned off the UI thread when the window opens and on Refresh.
    installed: Option<Vec<(String, PathBuf)>>,
    scan_rx: Option<Receiver<Vec<(String, PathBuf)>>>,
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

/// One-line status for the installed VST3 folder scan.
pub fn format_installed_status(count: usize) -> String {
    if count == 0 {
        "No VST3 plug-ins found in the system VST3 folder. Use Browse… to pick one.".into()
    } else {
        format!("Found {} in your VST3 folder.", plural(count, "installed VST3 plug-in", "installed VST3 plug-ins"))
    }
}

fn start_installed_scan(state: &mut DrumVstWindow, dirs: Vec<PathBuf>) {
    if state.scan_rx.is_some() {
        return;
    }
    state.status = "Scanning VST3 folder…".into();
    let (tx, rx) = mpsc::channel();
    state.scan_rx = Some(rx);
    std::thread::spawn(move || {
        let list: Vec<(String, PathBuf)> = dawsu_application::vst3::list_installed_vst3_in(&dirs).into_iter().map(|p| (p.label, p.path)).collect();
        let _ = tx.send(list);
    });
}

/// Polls the background VST3 directory scan. Returns `true` while a scan is still running.
fn poll_installed_scan(state: &mut DrumVstWindow) -> bool {
    let Some(rx) = state.scan_rx.as_ref() else {
        return false;
    };
    match rx.try_recv() {
        Ok(list) => {
            state.status = format_installed_status(list.len());
            state.installed = Some(list);
            state.scan_rx = None;
            false
        }
        Err(TryRecvError::Empty) => true,
        Err(TryRecvError::Disconnected) => {
            state.installed = Some(Vec::new());
            state.status = format_installed_status(0);
            state.scan_rx = None;
            false
        }
    }
}

pub fn window(ctx: &egui::Context, app: &mut Application, drums: &mut DrumView, state: &mut DrumVstWindow) {
    if !state.open {
        return;
    }
    if state.installed.is_none() && state.scan_rx.is_none() {
        start_installed_scan(state, app.drum_vst_search_dirs().to_vec());
    }
    if poll_installed_scan(state) {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    let scanning = state.scan_rx.is_some();
    let live = app.drum_vst().map(|v| (v.plugin_name.clone(), v.plugin_path.clone(), v.is_enabled(), v.routed_notes().len()));
    let loaded = live.is_some();
    let p = &crate::theme::palette();
    let mut load = None;
    let mut refresh = false;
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
                    || {
                        if scanning {
                            "Scanning VST3 folder…".to_string()
                        } else if installed.is_empty() {
                            "No .vst3 plug-ins found in VST3 folder".to_string()
                        } else {
                            "Choose VST3 drum instrument…".to_string()
                        }
                    },
                    |path| installed.iter().find(|i| &i.1 == path).map_or_else(|| dawsu_foundation::display_path(path), |i| i.0.clone()),
                );
                ui.add_enabled_ui(!scanning, |ui| {
                    egui::ComboBox::from_id_salt("drum-vst-pick").selected_text(shown).width(260.0).show_ui(ui, |ui| {
                        for (label, path) in &installed {
                            if ui.selectable_label(current.as_ref() == Some(path), label).clicked() {
                                state.picked = Some(path.clone());
                            }
                        }
                    });
                });
                if crate::chrome::primary_button(ui, "Load", state.picked.is_some() && !scanning).clicked() {
                    load = state.picked.clone();
                }
                if crate::chrome::secondary_button(ui, "Browse…", true).clicked()
                    && let Some(path) = rfd::FileDialog::new().set_title("Choose a VST3 instrument").add_filter("VST3 plug-in", &["vst3"]).pick_file()
                {
                    load = Some(path);
                }
                if crate::chrome::secondary_button(ui, if scanning { "Scanning…" } else { "Refresh" }, !scanning).clicked() {
                    refresh = true;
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
                    state.status = match app.save_drum_vst_session_state().map_err(|e| e.to_string()).and_then(|b64| dawsu_foundation::safe_write::write_new(&path, b64.as_bytes()).map_err(|e| e.to_string())) {
                        Ok(()) => format!("Saved state to {}", dawsu_foundation::display_path(&path)),
                        Err(error) => error,
                    };
                }
                if crate::chrome::secondary_button(ui, "Load state…", loaded).clicked()
                    && let Some(path) = rfd::FileDialog::new().set_title("Load Drum VST3 state").add_filter("VST3 state", &["bin", "vststate"]).pick_file()
                {
                    state.status = match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|raw| app.restore_drum_vst_state_b64(raw.trim()).map_err(|e| e.to_string())) {
                        Ok(()) => format!("Loaded state from {}", dawsu_foundation::display_path(&path)),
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
    if refresh {
        state.installed = None;
        start_installed_scan(state, app.drum_vst_search_dirs().to_vec());
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn installed_status_formats_counts() {
        assert_eq!(format_installed_status(0), "No VST3 plug-ins found in the system VST3 folder. Use Browse… to pick one.");
        assert_eq!(format_installed_status(1), "Found 1 installed VST3 plug-in in your VST3 folder.");
        assert_eq!(format_installed_status(3), "Found 3 installed VST3 plug-ins in your VST3 folder.");
    }

    #[test]
    fn installed_scan_runs_on_background_thread_and_populates_state() {
        let scratch = Scratch::new("native-drum-vst-scan");
        let dir = scratch.path("vst3");
        std::fs::create_dir_all(dir.join("DemoDrums.vst3")).unwrap();
        let mut state = DrumVstWindow::default();
        start_installed_scan(&mut state, vec![dir]);
        assert!(state.scan_rx.is_some());
        assert_eq!(state.status, "Scanning VST3 folder…");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while poll_installed_scan(&mut state) {
            assert!(std::time::Instant::now() < deadline, "background scan should finish");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(state.scan_rx.is_none());
        let list = state.installed.as_ref().expect("scan completed");
        assert_eq!(list.len(), 1);
        assert!(list[0].0.contains("DemoDrums"));
        assert_eq!(state.status, "Found 1 installed VST3 plug-in in your VST3 folder.");
    }
}
