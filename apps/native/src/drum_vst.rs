//! VST3 Settings & State (MAP.md W3-1 left it for W4-4; Tauri `lanes.js` `openDrumVstModal`):
//! the drum VST3 instrument's picker, live or sample playback, its window, its state to a file or
//! to the map's session, Unload, and the render plan with Render drums to WAVs.

use crate::drums::LANE_SAMPLES;
use dawsu_application::bounce_plan::{BounceAudioFormat, DrumBounceName, drum_bounce_layer_summary};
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
    /// `status` is an error (drawn in the error color, UX review M6).
    status_error: bool,
    render: String,
    render_error: bool,
    /// The render plan's line (time, Exact, text, is an error), read again each second (not each
    /// frame) and when Exact changes.
    plan: Option<(f64, bool, String, bool)>,
    /// Load and Browse… load through the same worker path as the other drum instrument pickers.
    load: crate::drums::DrumVstLoad,
}

impl DrumVstWindow {
    pub fn show(&mut self) {
        // A load still running when the window was closed is kept, so its result is taken in.
        let load = std::mem::take(&mut self.load);
        *self = DrumVstWindow { open: true, load, ..DrumVstWindow::default() };
    }
}

/// Shows a success or an error on the status line, each in its own color.
fn set_status(state: &mut DrumVstWindow, result: Result<String, String>) {
    (state.status, state.status_error) = match result {
        Ok(text) => (text, false),
        Err(error) => (error, true),
    };
}

fn mode(exact: bool) -> VelocityExportMode {
    if exact { VelocityExportMode::ExactPerVolume } else { VelocityExportMode::Tiered { max_interval: 20 } }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// One-line status for the installed VST3 folder scan.
/// The render plan's note on names already used: the mapset file is kept and the layer takes
/// the next free custom index.
fn passed_over_text(names: &[DrumBounceName]) -> String {
    names.iter().filter_map(|n| n.skipped.first().map(|first| format!(" {first} is already used, so this layer goes to {}.", n.filename))).collect()
}

/// The bounce summary's velocity layer to file list.
fn layers_text(plan: &dawsu_application::Vst3DrumExportPlan) -> String {
    let layers = drum_bounce_layer_summary(plan);
    if layers.is_empty() { String::new() } else { format!(" Files: {layers}.") }
}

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
    state.status_error = false;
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
            state.status_error = false;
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
    // Taken in even while the window is closed, so a load started here always reaches the rows.
    let polled = state.load.poll(app, drums);
    if !state.open {
        // The window closed while the load ran: its error still reaches the user.
        if let Some(Err(error)) = polled {
            crate::toasts::show(crate::toasts::Input { tone: "error", title: "Drum instrument (VST3)".into(), body: error, ..Default::default() });
        }
        return;
    }
    if state.installed.is_none() && state.scan_rx.is_none() {
        start_installed_scan(state, app.drum_vst_search_dirs().to_vec());
    }
    if poll_installed_scan(state) {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    match polled {
        Some(Ok(())) => state.status.clear(),
        Some(Err(error)) => set_status(state, Err(error)),
        None => {}
    }
    let loading = state.load.is_running();
    if loading {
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
                _ if loading => "Loading VST3…".to_string(),
                None => format!("{LANE_SAMPLES} play: no VST3 drum instrument loaded."),
                Some((name, _, true, lanes)) => format!("Live · {lanes} mapped lanes · {}", if name.is_empty() { "VST3" } else { name }),
                Some((name, ..)) => format!("{LANE_SAMPLES} play (loaded, switched off: {})", if name.is_empty() { "VST3" } else { name }),
            };
            ui.label(RichText::new(line).small().color(p.secondary));
            if !state.status.is_empty() {
                ui.label(RichText::new(&state.status).small().color(if state.status_error { p.error } else { p.secondary }));
            }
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
                        let query = if installed.is_empty() {
                            String::new()
                        } else {
                            crate::list_filter::chip(ui, "drum-vst-pick-filter", "Type to filter plug-ins…")
                        };
                        let matches = crate::list_filter::filter_indices(&installed, &query, |(label, _)| label.clone());
                        if !installed.is_empty() && matches.is_empty() {
                            crate::list_filter::empty_notice(ui, &query);
                        }
                        for idx in matches {
                            let (label, path) = &installed[idx];
                            if ui.selectable_label(current.as_ref() == Some(path), label).clicked() {
                                state.picked = Some(path.clone());
                            }
                        }
                    });
                });
                if crate::chrome::primary_button(ui, "Load", state.picked.is_some() && !scanning && !loading).clicked() {
                    load = state.picked.clone();
                }
                if crate::chrome::secondary_button(ui, "Browse…", !loading).clicked()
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
                    set_status(state, Err(error));
                }
                if crate::chrome::secondary_button(ui, "Save state…", loaded).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_title("Save Drum VST3 state")
                        .set_file_name("drums-state.bin")
                        .add_filter("VST3 state", &["bin", "vststate"])
                        .save_file()
                {
                    let saved = app
                        .save_drum_vst_session_state()
                        .map_err(|e| e.to_string())
                        .and_then(|b64| dawsu_foundation::safe_write::write_new(&path, b64.as_bytes()).map_err(|e| e.to_string()));
                    set_status(state, saved.map(|()| format!("Saved state to {}", dawsu_foundation::display_path(&path))));
                }
                if crate::chrome::secondary_button(ui, "Load state…", loaded).clicked()
                    && let Some(path) = rfd::FileDialog::new().set_title("Load Drum VST3 state").add_filter("VST3 state", &["bin", "vststate"]).pick_file()
                {
                    let loaded = std::fs::read_to_string(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|raw| app.restore_drum_vst_state_b64(raw.trim()).map_err(|e| e.to_string()));
                    set_status(state, loaded.map(|()| format!("Loaded state from {}", dawsu_foundation::display_path(&path))));
                }
                if crate::chrome::secondary_button(ui, "Save to session", loaded).clicked() {
                    let saved = app.save_drum_vst_session_state().map_err(|e| e.to_string());
                    set_status(state, saved.map(|_| "Instrument preset saved to this map's session.".into()));
                }
                if crate::chrome::danger_button(ui, "Unload", false, loaded).clicked() {
                    app.unload_drum_vst();
                    drums.sync_app(app);
                }
            });
            ui.separator();
            crate::chrome::switch_row(ui, &mut state.exact, "Exact per-volume WAVs (off = Tiered)", true);
            let now = ui.input(|i| i.time);
            let stale = state.plan.as_ref().is_none_or(|(at, exact, ..)| now - at > 1.0 || *exact != state.exact);
            let (plan, plan_error) = if !stale {
                state.plan.as_ref().map(|p| (p.2.clone(), p.3)).unwrap_or_default()
            } else if loaded {
                drums.sync_app(app);
                match app.plan_drum_vst_render_with_osu_names(mode(state.exact)) {
                    Ok((plan, names)) => (
                        format!(
                            "{} → {} ({}).{}",
                            plural(plan.assignments.len(), "mapped hit", "mapped hits"),
                            plural(plan.jobs.len(), "WAV file", "WAV files"),
                            if state.exact { "exact per-volume" } else { "tiered velocity" },
                            passed_over_text(&names)
                        ),
                        false,
                    ),
                    Err(error) => (error, true),
                }
            } else {
                ("Load a VST3 drum instrument to render WAVs.".into(), false)
            };
            if stale {
                state.plan = Some((now, state.exact, plan.clone(), plan_error));
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            }
            ui.label(RichText::new(plan).small().color(if plan_error { p.error } else { p.secondary }));
            if !state.render.is_empty() {
                let text = RichText::new(&state.render).small();
                ui.label(if state.render_error { text.color(p.error) } else { text });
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
        (state.render, state.render_error) = match app.render_drum_vst_with_options(mode(state.exact), BounceAudioFormat::Wav16, false, true) {
            Ok((plan, outputs)) => {
                drums.sync_app(app);
                (
                    format!(
                        "Staged {} and switched {} onto lanes (written to the mapset when you Save).{}",
                        plural(outputs.len(), "WAV file", "WAV files"),
                        plural(plan.assignments.len(), "mapped hit", "mapped hits"),
                        layers_text(&plan)
                    ),
                    false,
                )
            }
            Err(error) => (error, true),
        };
    }
    if let Some(path) = load {
        // Loads on the worker, as the instrument slot's pick does; `poll` above takes it in.
        state.load.start(app, path, None, None);
        state.status.clear();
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

    /// UX review M6 and Q-REV-4: Load runs on the worker (the UI stays live), and a load that fails
    /// is shown as an error, not in the muted color of a success line.
    #[test]
    fn kittest_a_failed_load_is_shown_as_an_error() {
        use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
        use egui_kittest::kittest::Queryable;

        let scratch = Scratch::new("kittest-drum-vst-load-error");
        let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Vst Error (Tests) [Test].osu");
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, map_path);
        settle_jobs(&mut harness, "before opening VST3 Settings & State");
        harness.state_mut().drum_vst.show();
        harness.run_steps(3);
        assert!(
            harness.query_by_label_contains("Lane samples play: no VST3 drum instrument loaded.").is_some(),
            "the window names the off state as the other pickers do"
        );
        // Load waits for the VST3 folder scan the window starts.
        for _ in 0..500 {
            harness.run_steps(1);
            if harness.state().drum_vst.scan_rx.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        harness.state_mut().drum_vst.picked = Some(scratch.path("Missing Drums.vst3"));
        harness.run_steps(1);
        // The long scratch path widens the picker, so Load sits past the window's edge here: press
        // it the way a screen reader does.
        harness.query_all_by_label("Load").last().expect("the window's Load").click_accesskit();
        harness.run_steps(1);
        assert!(harness.state().drum_vst.load.is_running() || harness.state().drum_vst.status_error, "Load starts the load");
        for _ in 0..500 {
            harness.run_steps(1);
            if !harness.state().drum_vst.load.is_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let state = &harness.state().drum_vst;
        assert!(!state.load.is_running(), "the load finishes");
        assert!(!state.status.is_empty(), "the failure is reported");
        assert!(state.status_error, "the failure is drawn as an error: {}", state.status);
        assert!(harness.state().app.drum_vst().is_none());
    }
}
