//! Playback › Separate drums (AI)… (MAP.md W4-2, Tauri `StemSeparationModal.svelte` and
//! `lib/stemSeparation.js`): the optional on-demand HT-Demucs drum separation on the CPU, its
//! model and download state, the job's progress, and the cached stem.

use dawsu_application::stem_separation::{StemSeparationJobState as Job, StemSeparationStartOptions, StemSeparationStatus as Status};
use dawsu_application::Application;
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
    // `toFixed` rounds a tie up (1.25 gives 1.3); Rust's formatting rounds it to even.
    if unit == 0 || value >= 100.0 {
        format!("{:.0} {}", value.round(), UNITS[unit])
    } else {
        format!("{:.1} {}", (value * 10.0).round() / 10.0, UNITS[unit])
    }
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
        Job::Separating { chunk, total_chunks } if *total_chunks > 0 => Some(((*chunk as f64 - 1.0) / *total_chunks as f64 * 100.0).round().clamp(0.0, 99.0) as u32),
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
            Some(p) => format!("Downloading ONNX Runtime… {p}% ({} / {})", format_bytes(*downloaded_bytes as f64), format_bytes(total_bytes.unwrap_or(0) as f64)),
            None => "Downloading ONNX Runtime…".into(),
        },
        Job::DownloadingModel { downloaded_bytes, total_bytes } => match pct {
            Some(p) => format!("Downloading model… {p}% ({} / {})", format_bytes(*downloaded_bytes as f64), format_bytes(total_bytes.unwrap_or(0) as f64)),
            None if *downloaded_bytes > 0 => format!("Downloading model… {}", format_bytes(*downloaded_bytes as f64)),
            None => "Downloading model…".into(),
        },
        Job::Separating { chunk, total_chunks } if *total_chunks > 0 && *chunk > 0 => format!("Separating chunk {chunk} of {total_chunks}…"),
        Job::Separating { .. } => "Preparing audio for separation…".into(),
        Job::Done { .. } if matches_open_song => "Drums ready — press T to flip between Song and Drums.".into(),
        Job::Done { .. } => "Drum stem cached for another song — open that song's map to use it.".into(),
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
/// result (Tauri raises a toast; the native app has none).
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
    let p = &crate::theme::DARK;
    let status = state.status.clone().unwrap_or_default();
    let is_running = is_job_running(Some(&status.job));
    let has_doc = app.document().is_some();
    let ((primary, primary_again), secondary) = dialog_buttons(&status);
    let mut start = None;
    let mut open = true;
    egui::Window::new("Separate drums (AI)").id(egui::Id::unique("stem-separation")).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).open(&mut open).collapsible(false).default_width(460.0).show(ctx, |ui| {
        let first = first_use_copy(&status);
        ui.label(format!(
            "Optional: splits the song into a drums-only track locally on your CPU so you can flip between Song and Drums with T.{}",
            if first.is_empty() { String::new() } else { format!(" {first}.") }
        ));
        ui.add_space(6.0);
        egui::Grid::new("stem-summary").num_columns(2).show(ui, |ui| {
            ui.label(RichText::new("Model").color(p.secondary));
            ui.label(format_model_status(&status));
            ui.end_row();
            if let Some(song) = &status.song_name {
                ui.label(RichText::new("Song").color(p.secondary));
                ui.label(song);
                ui.end_row();
            }
            if status.cached_stem_path.is_some() {
                ui.label(RichText::new("Cached drums").color(p.secondary));
                ui.label("Saved in app cache (mapset folder untouched)");
                ui.end_row();
            }
        });
        let line = format_job_status(Some(&status.job), status.job_matches_open_song);
        if is_running || !line.is_empty() {
            ui.add_space(6.0);
            ui.label(&line);
            if is_running {
                match progress_percent(Some(&status.job)) {
                    Some(pct) => ui.add(egui::ProgressBar::new(pct as f32 / 100.0)),
                    None => ui.add(egui::ProgressBar::new(0.0).animate(true)),
                };
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let can = has_doc && status.song_loaded;
            if ui.add_enabled(can && !is_running, egui::Button::new(RichText::new(if is_running { "Separating…" } else { primary }).strong())).clicked() {
                start = Some(primary_again);
            }
            if let Some((label, again)) = secondary.filter(|_| !is_running)
                && ui.add_enabled(can, egui::Button::new(label)).clicked()
            {
                start = Some(again);
            }
            if is_running && ui.button("Cancel").clicked() {
                state.error.clear();
                state.status = Some(app.stem_separation_cancel());
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.add_enabled(!is_running, egui::Button::new("Load your own stem file…")).clicked()
                && let Some(file) = rfd::FileDialog::new().set_title("Pick a drum stem").add_filter("Audio", &["wav", "ogg", "mp3", "flac"]).pick_file()
            {
                app.load_drum_stem(file);
                state.open = false;
            }
            if status.model_ready && ui.add_enabled(!is_running, egui::Button::new(RichText::new("Remove downloaded model").color(p.error))).clicked() {
                state.confirm_remove = true;
            }
        });
        if !state.error.is_empty() {
            ui.label(RichText::new(&state.error).color(p.error));
        } else if !state.notice.is_empty() {
            ui.label(RichText::new(&state.notice).color(p.secondary));
        }
        ui.add_space(4.0);
        if ui.button("Close").clicked() {
            state.open = false;
        }
    });
    if !open {
        state.open = false;
    }
    if let Some(force_rerun) = start {
        state.error.clear();
        state.notice.clear();
        match app.stem_separation_start(StemSeparationStartOptions { force_rerun, custom_model_path: None }) {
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
        egui::Modal::new(egui::Id::unique("stem-remove")).show(ctx, |ui| {
            ui.heading("Remove the downloaded model?");
            ui.label(format!("The HT-Demucs model ({}) is deleted from this computer. Separating drums again downloads it again.", format_bytes(MODEL_SIZE_BYTES)));
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
                if ui.button(RichText::new("Remove").color(p.error)).clicked() {
                    answer = Some(true);
                }
            });
        });
        if let Some(yes) = answer {
            state.confirm_remove = false;
            if yes {
                match app.stem_separation_delete_cache() {
                    Ok(next) => {
                        state.notice = "Removed the downloaded HT-Demucs model from this computer.".into();
                        state.status = Some(next);
                    }
                    Err(error) => state.error = error,
                }
            }
        }
    }
}

/// True while the window takes the keyboard (the remove question is open).
pub fn modal(state: &StemWindow) -> bool {
    state.confirm_remove
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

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
