//! Playback › Separate drums (AI)…: the optional on-demand HT-Demucs drum separation on the CPU, its
//! model and download state, the job's progress, and the cached stem.

use dawsu_application::Application;
use dawsu_application::stem_separation::{StemSeparationJobState as Job, StemSeparationStatus as Status};
use eframe::egui::{self, RichText};

/// The pinned HT-Demucs model's size (`DEFAULT_MODEL_SIZE` in the backend).
const MODEL_SIZE_BYTES: f64 = 165_612_636.0;

/// `formatBytes`: decimal units (1 MB = 1,000,000 bytes), as the download pages count.
pub fn format_bytes(bytes: f64) -> String {
    if !bytes.is_finite() || bytes <= 0.0 {
        return "0 B".into();
    }
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let (mut value, mut unit) = (bytes, 0);
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    // `toFixed` rounds the value's exact digits (1.15, stored as 1.1499…, gives 1.1).
    let digits = if unit == 0 || value >= 100.0 { 0 } else { 1 };
    format!("{} {}", crate::colour::fixed(value, digits), UNITS[unit])
}

pub fn is_job_running(job: Option<&Job>) -> bool {
    matches!(job, Some(Job::DownloadingRuntime { .. } | Job::DownloadingModel { .. } | Job::Separating { .. }))
}

/// `progressPercent`: a download's share, a separation's finished chunks (only done shows 100).
pub fn progress_percent(job: Option<&Job>) -> Option<u32> {
    match job? {
        Job::DownloadingRuntime { downloaded_bytes, total_bytes } | Job::DownloadingModel { downloaded_bytes, total_bytes } => {
            let total = total_bytes.filter(|t| *t > 0)? as f64;
            Some((*downloaded_bytes as f64 / total * 100.0).round().clamp(0.0, 100.0) as u32)
        }
        // Chunk N is the one running now, so N - 1 are finished.
        Job::Separating { chunk, total_chunks } if *total_chunks > 0 => {
            Some(((*chunk as f64 - 1.0) / *total_chunks as f64 * 100.0).round().clamp(0.0, 99.0) as u32)
        }
        Job::Done { .. } => Some(100),
        _ => None,
    }
}

/// `formatJobStatus`: the job's line under the summary ("" while idle).
pub fn format_job_status(job: Option<&Job>, matches_open_song: bool) -> String {
    let Some(job) = job else { return String::new() };
    let pct = progress_percent(Some(job));
    match job {
        Job::Idle => String::new(),
        Job::DownloadingRuntime { downloaded_bytes, total_bytes } => match pct {
            Some(p) => {
                format!("Downloading ONNX Runtime… {p}% ({} / {})", format_bytes(*downloaded_bytes as f64), format_bytes(total_bytes.unwrap_or(0) as f64))
            }
            None => "Downloading ONNX Runtime…".into(),
        },
        Job::DownloadingModel { downloaded_bytes, total_bytes } => match pct {
            Some(p) => format!("Downloading model… {p}% ({} / {})", format_bytes(*downloaded_bytes as f64), format_bytes(total_bytes.unwrap_or(0) as f64)),
            None if *downloaded_bytes > 0 => format!("Downloading model… {}", format_bytes(*downloaded_bytes as f64)),
            None => "Downloading model…".into(),
        },
        Job::Separating { chunk, total_chunks } if *total_chunks > 0 && *chunk > 0 => format!("Separating chunk {chunk} of {total_chunks}…"),
        Job::Separating { .. } => "Preparing audio for separation…".into(),
        Job::Done { .. } if matches_open_song => "Drums ready. Press T to flip between Song and Drums.".into(),
        Job::Done { .. } => "Drum stem cached for another song. Open that song's map to use it.".into(),
        Job::Cancelled => "Separation cancelled.".into(),
        Job::Failed { message } if !message.is_empty() => format!("Separation failed: {message}"),
        Job::Failed { .. } => "Separation failed.".into(),
    }
}

pub fn format_model_status(status: &Status) -> String {
    if !status.model_ready {
        return format!("Not downloaded yet ({})", format_bytes(MODEL_SIZE_BYTES));
    }
    match status.model_size_bytes.filter(|b| *b > 0) {
        Some(bytes) => format!("Ready on this computer ({})", format_bytes(bytes as f64)),
        None => "Ready on this computer".into(),
    }
}

pub fn first_use_copy(status: &Status) -> String {
    if status.download_bytes_needed > 0 { format!("Downloads about {} once", format_bytes(status.download_bytes_needed as f64)) } else { String::new() }
}

/// `dialogButtons`: no cache separates; cached but not loaded loads it (or separates again);
/// loaded separates again. Each is its label and whether it runs again over the cache.
pub fn dialog_buttons(status: &Status) -> ((&'static str, bool), Option<(&'static str, bool)>) {
    let again = ("Separate again", true);
    if status.cached_stem_path.is_none() {
        (("Separate drums", false), None)
    } else if status.active_stem_loaded {
        (again, None)
    } else {
        (("Load cached drums", false), Some(again))
    }
}

/// The Separate drums (AI) window's state.
#[derive(Default)]
pub struct StemWindow {
    pub open: bool,
    status: Option<Status>,
    error: String,
    notice: String,
    confirm_remove: bool,
    /// When the status was read last (seconds of `ctx` time).
    polled: f64,
}

impl StemWindow {
    /// Opens the window with the status read fresh.
    pub fn show(&mut self) {
        *self = Self { open: true, ..Self::default() };
    }
}

fn running(state: &StemWindow) -> bool {
    is_job_running(state.status.as_ref().map(|s| &s.job))
}

/// Reads the status again; a job that ends says so (or its error) in the window.
fn poll(app: &mut Application, state: &mut StemWindow) {
    let was = state.status.as_ref().map(|s| s.job.clone());
    let next = app.stem_separation_status();
    if matches!(next.job, Job::Done { .. }) && is_job_running(was.as_ref()) {
        state.notice = if next.job_matches_open_song {
            "Drum stem loaded. Press T anytime to flip between Song and Drums.".into()
        } else {
            "Drum stem cached for another song. Open that song's map to use it.".into()
        };
    } else if let (Job::Failed { message }, true) = (&next.job, is_job_running(was.as_ref())) {
        state.error = if message.is_empty() { "Stem separation failed.".into() } else { message.clone() };
    }
    state.status = Some(next);
}

/// Draws the window while it is open. A job keeps being read every 400 ms while the window shows
/// it, and every 2 s after it closes mid-job; when that job ends the window opens again with the
/// result.
pub fn window(ctx: &egui::Context, app: &mut Application, state: &mut StemWindow) {
    let now = ctx.input(|i| i.time);
    if !state.open {
        if running(state) && now - state.polled >= 2.0 {
            state.polled = now;
            poll(app, state);
            state.open = !running(state);
        }
        if running(state) {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
        if !state.open {
            return;
        }
    }
    if state.status.is_none() || (running(state) && now - state.polled >= 0.4) {
        state.polled = now;
        poll(app, state);
    }
    if running(state) {
        ctx.request_repaint_after(std::time::Duration::from_millis(400));
    }
    let p = &crate::theme::palette();
    let status = state.status.clone().unwrap_or_default();
    let is_running = is_job_running(Some(&status.job));
    let has_doc = app.document().is_some();
    let ((primary, primary_again), secondary) = dialog_buttons(&status);
    let mut start = None;
    let mut open = true;
    let mut spec = crate::chrome::ModalSpec::new("stem-separation", "Separate drums (AI)", 500.0);
    spec.max_height = 540.0;
    spec.body_margin = egui::Margin::symmetric(20, 18);
    spec.close_on_escape = !state.confirm_remove;
    spec.close_on_backdrop = !state.confirm_remove;
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let first = first_use_copy(&status);
            ui.label(
                RichText::new(format!(
                    "Optional: splits the song into a drums-only track locally on your CPU so you can flip between Song and Drums with T.{}",
                    if first.is_empty() { String::new() } else { format!(" {first}.") }
                ))
                .size(12.5)
                .color(p.secondary),
            );
            egui::Frame::new()
                .fill(p.canvas)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(crate::theme::RADIUS_PANEL)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::Grid::new("stem-summary").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                        ui.label(RichText::new("Model").color(p.muted));
                        ui.label(format_model_status(&status));
                        ui.end_row();
                        if let Some(song) = &status.song_name {
                            ui.label(RichText::new("Song").color(p.muted));
                            ui.label(song);
                            ui.end_row();
                        }
                        if status.cached_stem_path.is_some() {
                            ui.label(RichText::new("Cached drums").color(p.muted));
                            ui.label("Saved in app cache (mapset folder untouched)");
                            ui.end_row();
                        }
                    });
                });
            let line = format_job_status(Some(&status.job), status.job_matches_open_song);
            if is_running || !line.is_empty() {
                egui::Frame::new()
                    .fill(p.canvas)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(crate::theme::RADIUS_PANEL)
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(&line).size(12.0));
                        if is_running {
                            let (bar, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), egui::Sense::hover());
                            ui.painter().rect_filled(bar, crate::theme::RADIUS_SMALL, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 20));
                            let frac = progress_percent(Some(&status.job)).map_or(0.35, |v| v as f32 / 100.0);
                            let fill_r = egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * frac.clamp(0.0, 1.0), bar.height()));
                            ui.painter().rect_filled(fill_r, crate::theme::RADIUS_SMALL, p.accent);
                        }
                    });
            }
            ui.horizontal(|ui| {
                let can = has_doc && status.song_loaded;
                if crate::chrome::primary_button(ui, if is_running { "Separating…" } else { primary }, can && !is_running).clicked() {
                    start = Some(primary_again);
                }
                if let Some((label, again)) = secondary.filter(|_| !is_running)
                    && crate::chrome::secondary_button(ui, label, can).clicked()
                {
                    start = Some(again);
                }
                if is_running && crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                    state.error.clear();
                    state.status = Some(app.stem_separation_cancel());
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                // A stem belongs to the open difficulty's song: with none, loading it does nothing.
                let load = crate::chrome::secondary_button(ui, "Load your own stem file…", has_doc && !is_running);
                // Greyed out, it says why (a disabled secondary button still senses hover).
                let load = match (has_doc, is_running) {
                    (false, _) => load.on_hover_text("Open a difficulty first: a stem goes with its song."),
                    (true, true) => load.on_hover_text("Wait until the separation finishes or cancel it."),
                    (true, false) => load,
                };
                if load.clicked()
                    && let Some(file) = rfd::FileDialog::new().set_title("Pick a drum stem").add_filter("Audio", &["wav", "ogg", "mp3", "flac"]).pick_file()
                {
                    app.load_drum_stem(file);
                    state.open = false;
                }
                if status.model_ready && crate::chrome::danger_button(ui, "Remove downloaded model", false, !is_running).clicked() {
                    state.confirm_remove = true;
                }
            });
            if !state.error.is_empty() {
                ui.label(RichText::new(&state.error).color(p.error));
            } else if !state.notice.is_empty() {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgba_unmultiplied(79, 168, 255, 31))
                    .corner_radius(crate::theme::RADIUS_PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(&state.notice).size(12.0).color(p.text));
                    });
            }
        });
        let mut close_now = false;
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                    close_now = true;
                }
            });
        });
        if close_now {
            m.close();
        }
    });
    if !open {
        state.open = false;
    }
    if let Some(force_rerun) = start {
        state.error.clear();
        state.notice.clear();
        match app.stem_separation_start(force_rerun) {
            Ok(next) => {
                if matches!(next.job, Job::Done { .. }) {
                    state.notice = "Drum stem loaded from cache. Press T to flip between Song and Drums.".into();
                }
                state.polled = now;
                state.status = Some(next);
            }
            Err(error) => state.error = error,
        }
    }
    if state.confirm_remove {
        let mut answer = None;
        let mut confirm_open = true;
        let spec = crate::chrome::ModalSpec::new("stem-remove", "Remove the downloaded model?", 440.0);
        crate::chrome::modal_frame(ctx, spec, &mut confirm_open, |m| {
            m.body(|ui| {
                ui.label(format!(
                    "The HT-Demucs model ({}) is deleted from this computer. Separating drums again downloads it again.",
                    format_bytes(MODEL_SIZE_BYTES)
                ));
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::danger_button(ui, "Remove", true, true).clicked() {
                        answer = Some(true);
                    }
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        answer = Some(false);
                    }
                });
            });
        });
        if !confirm_open && answer.is_none() {
            answer = Some(false);
        }
        if let Some(yes) = answer {
            state.confirm_remove = false;
            if yes {
                match app.stem_separation_delete_cache() {
                    Ok(next) => {
                        state.error.clear();
                        state.notice = "Removed the downloaded HT-Demucs model from this computer.".into();
                        state.status = Some(next);
                    }
                    Err(error) => state.error = error,
                }
            }
        }
    }
}

/// True while the modal dialog takes the keyboard.
pub fn modal(state: &StemWindow) -> bool {
    state.open || state.confirm_remove
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// With no difficulty open there is no song to put a stem under: "Load your own stem file…"
    /// is greyed out instead of opening a picker whose file is then dropped.
    #[test]
    fn load_your_own_stem_waits_for_a_map() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let scratch = dawsu_test_support::Scratch::new("native-stem-no-map");
        let app = Application::headless_with_projects(scratch.path("data"));
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(900.0, 700.0))
            .with_step_dt(1.0 / 60.0)
            .allow_missing_glyphs()
            .build_ui_state(|ui, (app, stems): &mut (Application, StemWindow)| window(ui.ctx(), app, stems), (app, StemWindow::default()));
        harness.state_mut().1.show();
        harness.run_steps(3);
        assert!(harness.get_by_label("Load your own stem file…").accesskit_node().is_disabled(), "no map: no song for the stem");
    }

    #[cfg(feature = "stem-separation")]
    #[test]
    fn removing_the_model_says_so_after_an_earlier_error() {
        use egui_kittest::kittest::Queryable;
        let scratch = dawsu_test_support::Scratch::new("native-stem-remove-model");
        let model = scratch.path("data").join("models").join("htdemucs_fp16weights.onnx");
        std::fs::create_dir_all(model.parent().unwrap()).unwrap();
        std::fs::write(&model, "pretend model").unwrap();
        let app = Application::headless_with_projects(scratch.path("data"));
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(900.0, 700.0))
            .with_step_dt(1.0 / 60.0)
            .allow_missing_glyphs()
            .build_ui_state(|ui, (app, stems): &mut (Application, StemWindow)| window(ui.ctx(), app, stems), (app, StemWindow::default()));
        let stems = &mut harness.state_mut().1;
        stems.show();
        stems.error = "Stem separation failed.".into();
        stems.confirm_remove = true;
        harness.run_steps(3);
        assert!(harness.query_by_label("Stem separation failed.").is_some());
        harness.get_by_label("Remove").click();
        harness.run_steps(3);
        assert!(!model.exists(), "the model is gone");
        let said = harness.query_by_label("Removed the downloaded HT-Demucs model from this computer.").is_some();
        assert!(said, "the old error hides that the model was removed");
    }

    /// A recorded status: the case's fields over the default status (`null` is the default).
    fn status_of(case: &Value) -> Status {
        let mut base = serde_json::to_value(Status::default()).unwrap();
        if let (Some(base), Some(case)) = (base.as_object_mut(), case.as_object()) {
            for (k, v) in case {
                base.insert(k.clone(), v.clone());
            }
        }
        serde_json::from_value(base).unwrap()
    }

    #[test]
    fn the_stem_separation_helpers_equal_the_recorded_js() {
        let c: Value = serde_json::from_str(include_str!("cases/stems.json")).unwrap();
        for x in c["bytes"].as_array().unwrap() {
            assert_eq!(format_bytes(x[0].as_f64().unwrap_or(f64::NAN)), x[1].as_str().unwrap(), "{x}");
        }
        let mut checked = 0;
        for x in c["jobs"].as_array().unwrap() {
            // `failed` with no message is the backend's empty message; an unknown state has no Rust form.
            let mut raw = x[0].clone();
            if raw["state"] == "failed" && raw.get("message").is_none() {
                raw["message"] = "".into();
            }
            // The recorded `done` has no path; the helpers do not read it.
            if raw["state"] == "done" {
                raw["stemPath"] = "x.wav".into();
            }
            let job: Option<Job> = match serde_json::from_value(raw) {
                Ok(job) => job,
                Err(_) if x[0]["state"] == "weird" => continue,
                Err(error) => panic!("{x}: {error}"),
            };
            assert_eq!(is_job_running(job.as_ref()), x[1].as_bool().unwrap(), "{x}");
            assert_eq!(progress_percent(job.as_ref()).map(u64::from), x[2].as_u64(), "{x}");
            assert_eq!(format_job_status(job.as_ref(), true), x[3].as_str().unwrap(), "{x}");
            assert_eq!(format_job_status(job.as_ref(), false), x[4].as_str().unwrap(), "{x}");
            checked += 1;
        }
        assert_eq!(checked, 14);
        for x in c["statuses"].as_array().unwrap() {
            let status = status_of(&x[0]);
            assert_eq!(format_model_status(&status), x[1].as_str().unwrap(), "{x}");
            assert_eq!(first_use_copy(&status), x[2].as_str().unwrap(), "{x}");
            let ((label, again), second) = dialog_buttons(&status);
            assert_eq!((label, again), (x[3]["primary"]["label"].as_str().unwrap(), x[3]["primary"]["forceRerun"].as_bool().unwrap()), "{x}");
            assert_eq!(second.map(|s| s.0), x[3]["secondary"]["label"].as_str(), "{x}");
        }
    }
}
