//! The bounce dialogs (MAP.md W4-4, Tauri `Vst3BounceModal.svelte`, `KeysoundBounceModal.svelte`,
//! `BounceSampleBank.svelte`, `OszBudgetGauge.svelte` and `lib/bounce.js`): render the drum VST3
//! kit, or the keysound tracks, to samples, see each sample and the .osz size against osu!'s
//! 10 MB ranking ceiling, then commit them: the drum kit to the [Hitsounds] difficulty, the
//! keysounds to the [Keysounds] difficulty.
//!
//! The renders run on the application's bounce worker: the dialog shows "Rendering…" with a
//! Cancel button until the answer comes back. A preview stands for the settings it was rendered
//! with: changing one disables Commit until "Render preview" runs again.

use dawsu_application::bounce_plan::{BounceAudioFormat, DrumConversionReview};
use dawsu_application::drum_view::DrumView;
use dawsu_application::{Application, VelocityExportMode};
use eframe::egui::{self, RichText};
use serde_json::{Value, json};

/// osu!'s ranking ceiling for a mapset's .osz.
pub const OSZ_LIMIT_BYTES: f64 = 10.0 * 1024.0 * 1024.0;

/// `formatMegabytes`: binary megabytes, two places.
pub fn format_megabytes(bytes: f64) -> String {
    format!("{} MB", crate::colour::fixed(bytes.max(0.0) / (1024.0 * 1024.0), 2))
}

/// `budgetTone`: `over` past the limit, `caution` from 85 % of it, else `safe`.
pub fn budget_tone(total: f64, limit: f64) -> &'static str {
    let ratio = total / limit.max(1.0);
    if ratio > 1.0 {
        "over"
    } else if ratio >= 0.85 {
        "caution"
    } else {
        "safe"
    }
}

/// `dedupPercent`: how many of the notes the unique samples saved, in whole percent.
pub fn dedup_percent(source_notes: f64, unique: f64) -> i64 {
    let (total, unique) = (source_notes.max(0.0), unique.max(0.0));
    if total == 0.0 {
        return 0;
    }
    ((((total - unique) / total) * 100.0 + 0.5).floor()).max(0.0) as i64
}

/// The .osz size estimate and its bar (`OszBudgetGauge`), scaled to Bancho's length-based limit
/// (`5 MB + 10 MB/min`, cap `100 MB`) with an optional secondary 10 MB target for bounced drum kits.
fn gauge(ui: &mut egui::Ui, base: f64, bounced: f64, bancho_limit_bytes: u64, show_drum_target: bool) {
    let total_bytes = (base + bounced).max(0.0).round() as u64;
    let secondary = show_drum_target.then(|| {
        let drum_tone = match budget_tone(bounced, OSZ_LIMIT_BYTES) {
            "over" => "over 10 MB target",
            "caution" => "near 10 MB target",
            _ => "within 10 MB target",
        };
        format!("Drum kit: {} / {} ({drum_tone})", format_megabytes(bounced), format_megabytes(OSZ_LIMIT_BYTES))
    });
    crate::budget_bar::show_bancho_budget_bar(ui, ".osz size estimate (uncompressed)", Some(total_bytes), bancho_limit_bytes, secondary.as_deref());
}

/// The rendered samples, each with ▶ to audition it (`BounceSampleBank`). Returns the one to play.
fn sample_bank<'a>(ui: &mut egui::Ui, samples: &'a [Value]) -> Option<&'a Value> {
    let p = &crate::theme::palette();
    let mut play = None;
    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
        for sample in samples {
            ui.horizontal(|ui| {
                let name = sample["filename"].as_str().unwrap_or("");
                if ui.small_button("▶").on_hover_text(format!("Audition {name}")).clicked() {
                    play = Some(sample);
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(name).strong());
                    if sample["reused"] == true {
                        ui.small("Reusing identical audio");
                    }
                    let peak = sample["peakDbfs"].as_f64().map_or_else(|| "—".into(), |d| format!("{} dBFS", crate::colour::fixed(d, 1)));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} ms · {peak}", sample["durationMs"].as_u64().unwrap_or(0))).small().color(p.secondary));
                        if sample["truncated"] == true {
                            ui.colored_label(p.warning, "Tail cut at render limit");
                        }
                        if sample["silent"].as_bool() == Some(true) {
                            ui.label(RichText::new("Silent render").small().color(p.warning));
                        }
                    });
                });
                if let Some(uses) = sample["usageCount"].as_u64() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{uses}×")).color(p.secondary));
                    });
                }
            });
        }
    });
    play
}

fn format_choice(ui: &mut egui::Ui, id: &str, format: &mut &'static str, enabled: bool) {
    ui.add_enabled_ui(enabled, |ui| {
        ui.horizontal(|ui| {
            ui.label("Format");
            let shown = if *format == "wav16" { "16-bit WAV (.wav · -1.0 dBFS)" } else { "Ogg Vorbis (.ogg · -1.5 dBFS)" };
            egui::ComboBox::from_id_salt(id).selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(format, "ogg_vorbis", "Ogg Vorbis (.ogg · -1.5 dBFS)");
                ui.selectable_value(format, "wav16", "16-bit WAV (.wav · -1.0 dBFS)");
            });
        });
    });
}

fn target_dbfs(format: &str) -> &'static str {
    if format == "wav16" { "-1.0 dBFS" } else { "-1.5 dBFS" }
}

#[derive(Clone, Copy, PartialEq)]
enum Job {
    Render,
    Commit,
}

/// What the footer of a bounce dialog asked for this frame.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Render,
    Commit,
    Close,
}

/// The footer both bounce dialogs share: while a render runs, its progress and Cancel; else
/// Render preview, Commit (off unless `can_commit`) and Close.
fn footer(
    ui: &mut egui::Ui,
    app: &Application,
    busy: bool,
    cancelling: &mut bool,
    commit_label: &str,
    can_commit: bool,
    commit_hover: Option<&str>,
) -> Option<Ask> {
    let mut ask = None;
    if busy {
        ui.spinner();
        ui.label(if *cancelling { "Cancelling…" } else { "Rendering…" });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Escape cancels too: the dialog does not close while a render runs, so Escape
            // stops the render instead of doing nothing.
            let escape = !*cancelling && ui.input(|i| i.key_pressed(egui::Key::Escape));
            if crate::chrome::secondary_button(ui, "Cancel", !*cancelling).clicked() || escape {
                app.cancel_bounce();
                *cancelling = true;
            }
        });
        return None;
    }
    if crate::chrome::secondary_button(ui, "Render preview", true).clicked() {
        ask = Some(Ask::Render);
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let commit = crate::chrome::primary_button(ui, commit_label, can_commit);
        let commit = match commit_hover {
            Some(hover) => commit.on_hover_text(hover).on_disabled_hover_text(hover),
            None => commit,
        };
        if commit.clicked() {
            ask = Some(Ask::Commit);
        }
        if crate::chrome::secondary_button(ui, "Close", true).clicked() {
            ask = Some(Ask::Close);
        }
    });
    ask
}

/// The warning under the settings when the preview no longer matches them.
fn stale_note(ui: &mut egui::Ui) {
    ui.label(RichText::new("Settings changed: render the preview again before you commit.").small().color(crate::theme::palette().warning));
}

/// A bounce error, or a quiet note when the user cancelled it (Q-REV-1: toasts for answers).
fn tell_bounce_error(title: &str, error: String, cancelled: bool) {
    if cancelled {
        crate::toasts::show(crate::toasts::Input { tone: "info", title: "Bounce cancelled".into(), body: "Nothing was written.".into(), ..Default::default() });
    } else {
        crate::toasts::show(crate::toasts::Input { tone: "error", title: title.into(), body: error, ..Default::default() });
    }
}

/// The settings a kit preview was rendered with: exact velocity, format, auto-trim, normalize.
type KitSettings = (bool, &'static str, bool, bool);

/// Bounce VST3 Drum Kit (opened from the drum instrument slot).
pub struct KitBounce {
    pub open: bool,
    exact: bool,
    format: &'static str,
    auto_trim: bool,
    normalize: bool,
    samples: Vec<Value>,
    base: f64,
    bounced: f64,
    /// A render asked for or running asynchronously on the backend's worker thread.
    job: Option<(Job, bool)>,
    /// The settings `samples` were rendered with; Commit waits while they differ from the shown ones.
    previewed: Option<KitSettings>,
    planned: Option<KitSettings>,
    checking: Option<std::sync::mpsc::Receiver<Result<DrumConversionReview, String>>>,
    review: Option<DrumConversionReview>,
    /// Cancel was pressed on the running render.
    cancelling: bool,
}

impl Default for KitBounce {
    fn default() -> Self {
        KitBounce {
            open: false,
            exact: false,
            format: "ogg_vorbis",
            auto_trim: true,
            normalize: true,
            samples: Vec::new(),
            base: 0.0,
            bounced: 0.0,
            job: None,
            previewed: None,
            planned: None,
            checking: None,
            review: None,
            cancelling: false,
        }
    }
}

impl KitBounce {
    /// Check destinations first. Rendering starts only on explicit request.
    pub fn show(&mut self) {
        self.open = true;
        self.cancelling = false;
        self.job = None;
        self.planned = None;
        self.checking = None;
        self.review = None;
        self.samples.clear();
        self.previewed = None;
        self.base = 0.;
        self.bounced = 0.;
    }

    fn poll_plan(&mut self, app: &mut Application, drums: &mut DrumView, ctx: &egui::Context) {
        if self.planned != Some(self.settings()) {
            drums.sync_app(app);
            self.review = None;
            self.planned = Some(self.settings());
            self.checking = match app.review_drum_conversion(self.mode(), self.audio_format(), self.normalize, self.auto_trim) {
                Ok(rx) => Some(rx),
                Err(message) => {
                    tell_bounce_error("Check drum files", message, false);
                    None
                }
            };
        }
        let Some(rx) = &self.checking else { return };
        match rx.try_recv() {
            Ok(Ok(review)) => self.review = Some(review),
            Ok(Err(message)) => tell_bounce_error("Check drum files", message, false),
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(40));
                return;
            }
            Err(_) => tell_bounce_error("Check drum files", "The folder check stopped.".into(), false),
        }
        self.checking = None;
    }

    fn settings(&self) -> KitSettings {
        (self.exact, self.format, self.auto_trim, self.normalize)
    }

    fn mode(&self) -> VelocityExportMode {
        if self.exact { VelocityExportMode::ExactPerVolume } else { VelocityExportMode::Tiered { max_interval: 20 } }
    }
    fn audio_format(&self) -> BounceAudioFormat {
        if self.format == "wav16" { BounceAudioFormat::Wav16 } else { BounceAudioFormat::OggVorbis }
    }
}

fn kit_error_title(job: Job) -> &'static str {
    if job == Job::Render { "Render preview" } else { "Commit to [Hitsounds]" }
}

pub fn kit_window(ctx: &egui::Context, app: &mut Application, drums: &mut DrumView, state: &mut KitBounce) {
    if !state.open {
        return;
    }
    if state.job.is_none() && state.previewed != Some(state.settings()) {
        state.poll_plan(app, drums, ctx);
    }
    match state.job {
        Some((job, false)) => {
            drums.sync_app(app);
            let start = match job {
                Job::Render => state.review.take().ok_or_else(|| "Check the file list again.".to_owned()).and_then(|review| app.preview_reviewed_drums(review)),
                Job::Commit => app.spawn_drum_vst_bounce(state.mode(), state.audio_format(), state.normalize, state.auto_trim, false),
            };
            match start {
                Ok(()) => {
                    state.job = Some((job, true));
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                Err(error) => {
                    state.show();
                    tell_bounce_error(kit_error_title(job), error, false);
                }
            }
        }
        Some((job, true)) => {
            if let Some(outcome) = app.take_drum_vst_bounce_result() {
                state.job = None;
                let cancelled = std::mem::take(&mut state.cancelling);
                match outcome {
                    Ok(dawsu_application::DrumVstBounceOutcome::Preview(res)) => {
                        state.samples = res["samples"].as_array().cloned().unwrap_or_default();
                        state.base = res["baseBytes"].as_f64().unwrap_or(0.0);
                        state.bounced = res["bouncedBytes"].as_f64().unwrap_or(0.0);
                        state.previewed = Some(state.settings());
                    }
                    Ok(dawsu_application::DrumVstBounceOutcome::Rendered { .. }) => {
                        let text = app.status().split(" Files: ").next().unwrap_or_default().to_owned();
                        drums.sync_app(app);
                        // A toast as for the keysounds Commit (Q-REV-1), and the status line keeps it.
                        crate::toasts::show(crate::toasts::Input {
                            tone: "success",
                            title: "Drum kit committed".into(),
                            body: text.clone(),
                            ..Default::default()
                        });
                        app.set_status_after_plugin_render(text);
                        state.open = false;
                        return;
                    }
                    Err(error) => {
                        // A cancelled render keeps the preview it would have replaced.
                        if job == Job::Commit || !cancelled {
                            state.show();
                        }
                        tell_bounce_error(kit_error_title(job), error, cancelled);
                    }
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        None => {}
    }
    let busy = state.job.is_some();
    let stale = !state.samples.is_empty() && state.previewed != Some(state.settings());
    let mut open = true;
    let mut spec = crate::chrome::ModalSpec::new("bounce-kit", "Bounce VST3 Drum Kit", 620.0);
    spec.close_on_escape = !busy;
    spec.close_on_backdrop = !busy;
    spec.show_close = !busy;
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            ui.columns(2, |cols| {
                cols[0].add_enabled_ui(!busy, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Velocity mode");
                        egui::ComboBox::from_id_salt("bounce-kit-mode")
                            .selected_text(if state.exact { "Exact strengths" } else { "Group nearby strengths" })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut state.exact, false, "Group nearby strengths");
                                ui.selectable_value(&mut state.exact, true, "Exact strengths");
                            });
                    });
                });
                format_choice(&mut cols[1], "bounce-kit-format", &mut state.format, !busy);
            });
            crate::chrome::switch_row(ui, &mut state.auto_trim, "Auto-trim (-60 dBFS)", !busy);
            let norm_label = format!("Uniform kit peak normalize ({})", target_dbfs(state.format));
            crate::chrome::switch_row(ui, &mut state.normalize, &norm_label, !busy);
            if stale {
                stale_note(ui);
            }
            if state.checking.is_some() {
                ui.label("Checking sample names and other difficulties…");
            } else if let Some(review) = &state.review
                && state.planned == Some(state.settings())
                && state.previewed != Some(state.settings())
            {
                let rows = review.rows();
                if rows.is_empty() {
                    ui.label("No hits on mapped drum rows. Use Make hitsound pack to export the full kit.");
                } else {
                    ui.strong(format!("{} · {} files · other difficulties unchanged", app.drum_vst_plugin_name().unwrap_or("Drums"), rows.len()));
                    ui.small(format!("Up to {:.2} MB total as untrimmed stereo WAV. Preview calculates the final size.", review.max_wav_bytes() as f64 / 1e6));
                    egui::ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                        for row in rows {
                            ui.separator();
                            ui.strong(format!("{} → {}", row["instrument"].as_str().unwrap_or_default(), row["filename"].as_str().unwrap_or_default()));
                            ui.small(format!(
                                "{} · MIDI {} · strength {}–{} → {} · {} hits",
                                row["slot"].as_str().unwrap_or_default(),
                                row["pitch"],
                                row["low"],
                                row["high"],
                                row["velocity"],
                                row["usageCount"]
                            ));
                            if let Some(siblings) = row["siblings"].as_array().filter(|v| !v.is_empty()) {
                                ui.small(format!("Slots reserved by {}", siblings.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")));
                            }
                            if let Some(skipped) = row["skipped"].as_array().filter(|v| !v.is_empty()) {
                                ui.small(format!("Already in use: {}", skipped.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")));
                            }
                        }
                    });
                }
            } else {
                gauge(ui, state.base, state.bounced, app.bancho_osz_limit_bytes(), true);
                if let Some(sample) = ui.add_enabled_ui(!busy && !stale, |ui| sample_bank(ui, &state.samples)).inner
                    && let Some(name) = sample["filename"].as_str()
                    && let Err(error) = app.audition_drum_take(name)
                {
                    app.set_error(Some(error));
                }
            }
        });
        let mut close_now = false;
        m.footer(|ui| {
            let n = state.samples.len();
            let label = format!("Commit {n} {} to [Hitsounds] →", if n == 1 { "Sample" } else { "Samples" });
            let can_commit = n > 0 && state.previewed == Some(state.settings());
            let can_render = state.planned == Some(state.settings()) && state.review.as_ref().is_some_and(|r| !r.rows().is_empty());
            if !busy && !can_render && !can_commit {
                if crate::chrome::secondary_button(ui, "Check files again", state.checking.is_none()).clicked() {
                    state.planned = None;
                }
                if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                    close_now = true;
                }
                return;
            }
            match footer(ui, app, busy, &mut state.cancelling, &label, can_commit, None) {
                Some(Ask::Render) if !can_render => {
                    state.previewed = None;
                    state.planned = None;
                }
                Some(Ask::Render) => state.job = Some((Job::Render, false)),
                Some(Ask::Commit) => state.job = Some((Job::Commit, false)),
                Some(Ask::Close) => close_now = true,
                None => {}
            }
        });
        if close_now {
            m.close();
        }
    });
    if !open && !busy {
        state.open = false;
    }
}

/// Destination mode inside `Bounce & Deduplicate Keysounds`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportDestination {
    #[default]
    Hitsounds,
    KeysoundsDiff,
}

/// Bounce & Deduplicate Keysounds (from Export's ▾ in the Keysounds Inspector).
pub struct KeyBounce {
    pub open: bool,
    pub destination: ExportDestination,
    velocity_buckets: u32,
    duration_ms: u32,
    flatten: bool,
    format: &'static str,
    preview: Option<Value>,
    job: Option<(Job, bool)>,
    /// The settings `preview` was rendered with; Commit waits while they differ from the shown ones.
    previewed: Option<KeySettings>,
    /// Cancel was pressed on the running render.
    cancelling: bool,
    /// The `[Keysounds]` file the last finished preview named, shown while a new render runs or
    /// after one fails (the backend names it only in a finished preview).
    last_target: Option<(String, Target)>,
}

/// What Commit finds at the `[Keysounds]` file.
#[derive(Clone, Copy, PartialEq)]
enum Target {
    /// No such file yet.
    New,
    /// A file Commit replaces (the application backs it up first).
    Replaces,
    /// The open difficulty itself, which Commit refuses to overwrite.
    IsOpen,
}

/// The settings a keysound preview was rendered with: destination, velocity buckets, duration step,
/// flatten, format.
type KeySettings = (ExportDestination, u32, u32, bool, &'static str);

impl Default for KeyBounce {
    fn default() -> Self {
        KeyBounce {
            open: false,
            destination: ExportDestination::Hitsounds,
            velocity_buckets: 4,
            duration_ms: 50,
            flatten: true,
            format: "ogg_vorbis",
            preview: None,
            job: None,
            previewed: None,
            cancelling: false,
            last_target: None,
        }
    }
}

/// The `[Keysounds]` file Commit writes and what is there now, as the preview render reports it
/// (`targetFile`: the application names the file, so the dialog never repeats the naming rule).
fn keysounds_target(preview: &Value) -> Option<(String, Target)> {
    let file = &preview["targetFile"];
    let name = file["name"].as_str()?.to_string();
    let target = if file["isOpen"].as_bool() == Some(true) {
        Target::IsOpen
    } else if file["exists"].as_bool() == Some(true) {
        Target::Replaces
    } else {
        Target::New
    };
    Some((name, target))
}

impl KeyBounce {
    /// Opens the dialog and renders its preview, as Tauri's `openBounceModal` does.
    pub fn show(&mut self) {
        self.open = true;
        self.cancelling = false;
        self.job = Some((Job::Render, false));
    }
    fn settings(&self) -> KeySettings {
        (self.destination, self.velocity_buckets, self.duration_ms, self.flatten, self.format)
    }
    fn options(&self, kind: &str) -> Value {
        json!({ "kind": kind, "velocityBuckets": self.velocity_buckets, "durationBucketMs": self.duration_ms, "flattenChords": self.flatten, "format": self.format })
    }
}

/// Toast + status summary after exporting Keysounds directly to the Hitsounds tab.
pub fn tell_exported_hitsounds(app: &mut Application, exported: &Value) {
    let files = exported["fileCount"].as_u64().unwrap_or(0);
    let hits = exported["hitCount"].as_u64().unwrap_or(0);
    let body = format!(
        "Added {files} singular {} ({hits} {}) to the Hitsounds tab.",
        if files == 1 { "file" } else { "files" },
        if hits == 1 { "hit" } else { "hits" }
    );
    crate::toasts::show(crate::toasts::Input { tone: "success", title: "Exported to Hitsounds".into(), body: body.clone(), ..Default::default() });
    app.set_status(body);
}

/// `generateToast`'s words, for the status line.
/// Generate's answer told as Tauri does (`generateToast` in lib/midi.js), and kept in the status.
pub fn tell_generated(app: &mut Application, generated: &Value) {
    let (Some(text), Some(file)) = (generated_text(generated), generated["fileName"].as_str()) else { return };
    let synced = generated["syncedCount"].as_u64().unwrap_or(0);
    let unsynced = generated["unsyncedCount"].as_u64().unwrap_or(0);
    let notes = if synced == 1 { "1 synced note".to_string() } else { format!("{synced} synced notes") };
    let body = format!("Wrote {file} with {notes}{}", if unsynced > 0 { format!(" ({unsynced} not on an object).") } else { ".".into() });
    crate::toasts::show(crate::toasts::Input { tone: "success", title: "[Keysounds] generated".into(), body, ..Default::default() });
    app.set_status(text);
}

pub fn generated_text(generated: &Value) -> Option<String> {
    let file = generated["fileName"].as_str()?;
    let synced = generated["syncedCount"].as_u64().unwrap_or(0);
    let unsynced = generated["unsyncedCount"].as_u64().unwrap_or(0);
    let notes = if synced == 1 { "1 synced note".to_string() } else { format!("{synced} synced notes") };
    Some(format!("[Keysounds] generated: wrote {file} with {notes}{}", if unsynced > 0 { format!(" ({unsynced} not on an object).") } else { ".".into() }))
}

fn keys_error_title(job: Job, destination: ExportDestination) -> &'static str {
    if job == Job::Render {
        "Render preview"
    } else if destination == ExportDestination::Hitsounds {
        "Export to Hitsounds"
    } else {
        "Commit to [Keysounds]"
    }
}

pub fn keys_window(ctx: &egui::Context, app: &mut Application, roll: &mut crate::roll::Roll, state: &mut KeyBounce) {
    if !state.open {
        return;
    }
    match state.job {
        Some((job, false)) => {
            let kind = match (job, state.destination) {
                (Job::Render, ExportDestination::Hitsounds) => "preview_singular_bounce",
                (Job::Commit, ExportDestination::Hitsounds) => "export_keysounds_to_hitsounds",
                (Job::Render, ExportDestination::KeysoundsDiff) => "preview_bounce",
                (Job::Commit, ExportDestination::KeysoundsDiff) => "generate_keysounds",
            };
            match app.spawn_keysounds_bounce(state.options(kind), job == Job::Render) {
                Ok(()) => {
                    state.job = Some((job, true));
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                Err(error) => {
                    state.job = None;
                    if job == Job::Render {
                        state.preview = None;
                        state.previewed = None;
                    }
                    tell_bounce_error(keys_error_title(job, state.destination), error, false);
                }
            }
        }
        Some((job, true)) => {
            if let Some(outcome) = app.take_keysounds_bounce_result() {
                state.job = None;
                let cancelled = std::mem::take(&mut state.cancelling);
                match outcome {
                    Ok(answer) => {
                        if job == Job::Render {
                            state.preview = answer.get("bouncePreview").cloned();
                            state.previewed = Some(state.settings());
                            if let Some(target) = state.preview.as_ref().and_then(keysounds_target) {
                                state.last_target = Some(target);
                            }
                        } else {
                            if answer["exportedHitsounds"].is_object() {
                                tell_exported_hitsounds(app, &answer["exportedHitsounds"]);
                            } else {
                                tell_generated(app, &answer["generated"]);
                            }
                            state.open = false;
                        }
                        roll.take_answer(answer);
                        if !state.open {
                            return;
                        }
                    }
                    Err(error) => {
                        // A cancelled render keeps the preview it would have replaced.
                        if job == Job::Render && !cancelled {
                            state.preview = None;
                            state.previewed = None;
                        }
                        tell_bounce_error(keys_error_title(job, state.destination), error, cancelled);
                    }
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        None => {}
    }
    let busy = state.job.is_some();
    let stale = state.preview.is_some() && state.previewed != Some(state.settings());
    let empty = Vec::new();
    let preview = state.preview.clone().unwrap_or_default();
    let samples = preview["samples"].as_array().unwrap_or(&empty);
    let source = preview["sourceNotes"].as_f64().unwrap_or(0.0);
    let target = keysounds_target(&preview).or_else(|| state.last_target.clone());
    let mut audition = Vec::new();
    let mut open = true;
    let is_hitsounds = state.destination == ExportDestination::Hitsounds;
    let modal_title = if is_hitsounds { "Export Keysounds to Hitsounds" } else { "Bounce & Deduplicate Keysounds" };
    let mut spec = crate::chrome::ModalSpec::new("bounce-keys", modal_title, 620.0);
    spec.close_on_escape = !busy;
    spec.close_on_backdrop = !busy;
    spec.show_close = !busy;
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Destination");
                    ui.selectable_value(&mut state.destination, ExportDestination::Hitsounds, "Hitsounds tab (singular files)");
                    ui.selectable_value(&mut state.destination, ExportDestination::KeysoundsDiff, "[Keysounds] difficulty");
                });
            });
            ui.add_space(4.0);
            let counts = if is_hitsounds {
                format!("{} placed notes → {} singular audio files staged into Hitsounds", source as i64, samples.len())
            } else {
                format!("{} MIDI notes → {} unique samples ({}% deduplicated)", source as i64, samples.len(), dedup_percent(source, samples.len() as f64))
            };
            // After a setting changes these numbers are the old preview's: say so and dim them.
            if stale {
                ui.label(RichText::new(format!("{counts} (last preview)")).color(crate::theme::palette().muted));
            } else {
                ui.label(counts);
            }
            ui.columns(2, |cols| {
                cols[0].add_enabled_ui(!busy && !is_hitsounds, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Velocity buckets");
                        ui.add(egui::DragValue::new(&mut state.velocity_buckets).range(1..=16));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Duration step (ms)");
                        ui.add(egui::DragValue::new(&mut state.duration_ms).range(25..=500).speed(25.0));
                    });
                });
                format_choice(&mut cols[1], "bounce-keys-format", &mut state.format, !busy);
            });
            let flat_label = if is_hitsounds {
                format!("Normalize singular files ({})", target_dbfs(state.format))
            } else {
                format!("Flatten chords (uniform gain {})", target_dbfs(state.format))
            };
            crate::chrome::switch_row(ui, &mut state.flatten, &flat_label, !busy);
            if stale {
                stale_note(ui);
            }
            // The file Commit writes, named in every state (or Hitsounds staging note).
            let warning = crate::theme::palette().warning;
            let note = if is_hitsounds {
                Some((
                    "Stages each placed note as a singular sample lane + hit in Hitsounds (writes on Ctrl+S Save).".to_string(),
                    crate::theme::palette().muted,
                ))
            } else {
                match &target {
                    Some((name, Target::New)) => Some((format!("Writes {name} (a new file)."), crate::theme::palette().muted)),
                    Some((name, Target::Replaces)) => Some((format!("{name} already exists: Commit replaces it (the old file is backed up)."), warning)),
                    Some((name, Target::IsOpen)) => Some((format!("{name} is the open difficulty: open another difficulty to commit."), warning)),
                    None => None,
                }
            };
            if let Some((text, colour)) = note {
                ui.label(RichText::new(text).small().color(colour));
            }
            gauge(ui, preview["baseBytes"].as_f64().unwrap_or(0.0), preview["bouncedBytes"].as_f64().unwrap_or(0.0), app.bancho_osz_limit_bytes(), false);
            if let Some(sample) = sample_bank(ui, samples) {
                let pitches: Vec<u8> =
                    sample["pitches"].as_array().map(|a| a.iter().filter_map(Value::as_u64).map(|p| p.min(127) as u8).collect()).unwrap_or_else(|| vec![60]);
                audition = pitches;
            }
        });
        let mut close_now = false;
        m.footer(|ui| {
            let n = samples.len();
            let (label, is_open, hover) = if is_hitsounds {
                let lbl = format!("Export {n} {} to Hitsounds →", if n == 1 { "sample" } else { "samples" });
                (lbl, false, Some("Stages singular audio files directly into the Hitsounds tab".to_string()))
            } else {
                let lbl = format!("Commit {n} {} to [Keysounds] →", if n == 1 { "Keysound" } else { "Keysounds" });
                let open_conflict = matches!(target, Some((_, Target::IsOpen)));
                let tip = target.as_ref().map(|(name, target)| match target {
                    Target::New => format!("Writes {name}"),
                    Target::Replaces => format!("Replaces {name}"),
                    Target::IsOpen => format!("Commit is blocked: {name} is the open difficulty. Open another difficulty to commit."),
                });
                (lbl, open_conflict, tip)
            };
            let can_commit = n > 0 && state.previewed == Some(state.settings()) && !is_open;
            match footer(ui, app, busy, &mut state.cancelling, &label, can_commit, hover.as_deref()) {
                Some(Ask::Render) => state.job = Some((Job::Render, false)),
                Some(Ask::Commit) => state.job = Some((Job::Commit, false)),
                Some(Ask::Close) => close_now = true,
                None => {}
            }
        });
        if close_now {
            m.close();
        }
    });
    for pitch in audition {
        roll.run(app, crate::roll::Ask::Preview(pitch, 100));
    }
    if !open && !busy {
        state.open = false;
    }
}

/// True while a bounce dialog is open (the timeline's keys wait).
pub fn modal(kit: &KitBounce, keys: &KeyBounce) -> bool {
    kit.open || keys.open
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bounce_helpers_equal_the_recorded_js() {
        let c: Value = serde_json::from_str(include_str!("cases/bounce.json")).unwrap();
        let f = |v: &Value| v.as_f64().unwrap();
        for x in c["mb"].as_array().unwrap() {
            assert_eq!(format_megabytes(f(&x[0])), x[1].as_str().unwrap(), "{x}");
        }
        for x in c["tone"].as_array().unwrap() {
            assert_eq!(budget_tone(f(&x[0]), OSZ_LIMIT_BYTES), x[1].as_str().unwrap(), "{x}");
            assert_eq!(budget_tone(f(&x[0]), 1000.0), x[2].as_str().unwrap(), "{x}");
        }
        for x in c["dedup"].as_array().unwrap() {
            assert_eq!(dedup_percent(f(&x[0]), f(&x[1])) as f64, f(&x[2]), "{x}");
        }
        let toast = generated_text(&json!({ "fileName": "a [Keysounds].osu", "syncedCount": 1, "unsyncedCount": 2 }));
        assert_eq!(toast.as_deref(), Some("[Keysounds] generated: wrote a [Keysounds].osu with 1 synced note (2 not on an object)."));
    }

    use crate::Native;
    use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map};
    use dawsu_test_support::Scratch;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    fn two_samples() -> Vec<Value> {
        vec![json!({ "filename": "ks-a.wav", "durationMs": 100, "usageCount": 3 }), json!({ "filename": "ks-b.wav", "durationMs": 120, "usageCount": 1 })]
    }

    /// A map open with a `[Keysounds]` difficulty already in its folder.
    fn harness_with_keysounds_diff(scratch: &Scratch) -> Harness<'static, Native> {
        let (source, target) = copy_synthetic_multi_diff(scratch);
        let keysounds = source.with_file_name("dawsu! - Journey (Tests) [Keysounds].osu");
        std::fs::copy(&target, &keysounds).expect("copy a [Keysounds] difficulty");
        let mut harness = build_harness(scratch);
        open_copied_map(&mut harness, source);
        harness
    }

    fn disabled(harness: &Harness<'_, Native>, label: &str) -> bool {
        harness.get_by_label(label).accesskit_node().is_disabled()
    }

    /// Renders the Keysounds dialog's preview for real (so its `targetFile` is the application's),
    /// then puts two samples into it, as a finished Render preview of four notes has.
    fn put_keys_preview(harness: &mut Harness<'static, Native>) {
        harness.state_mut().key_bounce.destination = ExportDestination::KeysoundsDiff;
        harness.state_mut().key_bounce.show();
        crate::smoke_tests::step_until(harness, std::time::Duration::from_secs(20), |n| n.key_bounce.job.is_none());
        let state = &mut harness.state_mut().key_bounce;
        let target = state.preview.as_ref().expect("the preview render came back")["targetFile"].clone();
        state.preview = Some(json!({ "sourceNotes": 4, "baseBytes": 1000, "bouncedBytes": 2000, "samples": two_samples(), "targetFile": target }));
        state.previewed = Some(state.settings());
    }

    #[test]
    fn kittest_keys_commit_names_keysounds_and_warns_it_is_replaced() {
        let scratch = Scratch::new("bounce-keys-target");
        let mut harness = harness_with_keysounds_diff(&scratch);
        put_keys_preview(&mut harness);
        harness.run_steps(2);
        let label = "Commit 2 Keysounds to [Keysounds] →";
        assert!(!disabled(&harness, label), "a fresh preview can be committed to [Keysounds]");
        assert!(harness.query_by_label_contains("to [Hitsounds]").is_none(), "the keys commit writes [Keysounds], not [Hitsounds]");
        assert!(
            harness.query_by_label_contains("dawsu! - Journey (Tests) [Keysounds].osu already exists").is_some(),
            "the dialog warns that Commit replaces the [Keysounds] file"
        );
    }

    /// The `[Keysounds]` difficulty itself open: Commit would overwrite the open file.
    fn harness_on_keysounds_diff(scratch: &Scratch) -> Harness<'static, Native> {
        let (source, target) = copy_synthetic_multi_diff(scratch);
        let keysounds = source.with_file_name("dawsu! - Journey (Tests) [Keysounds].osu");
        std::fs::copy(&target, &keysounds).expect("copy a [Keysounds] difficulty");
        let mut harness = build_harness(scratch);
        open_copied_map(&mut harness, keysounds);
        harness
    }

    #[test]
    fn kittest_keys_commit_on_the_open_keysounds_diff_is_off_and_its_error_names_the_button() {
        let scratch = Scratch::new("bounce-keys-open-target");
        let mut harness = harness_on_keysounds_diff(&scratch);
        put_keys_preview(&mut harness);
        harness.run_steps(2);
        assert!(disabled(&harness, "Commit 2 Keysounds to [Keysounds] →"), "Commit cannot overwrite the open difficulty");
        assert!(harness.query_by_label_contains("is the open difficulty").is_some(), "the dialog says why");
        // The application refuses it too; its toast is titled as the button.
        harness.state_mut().key_bounce.job = Some((Job::Commit, false));
        harness.run_steps(3);
        assert!(harness.query_by_label("Commit to [Keysounds]").is_some(), "the error toast names the Commit button");
        assert!(harness.query_by_label("Generate [Keysounds]").is_none());
    }

    #[test]
    fn kittest_keys_finished_preview_stands_for_its_settings() {
        let scratch = Scratch::new("bounce-keys-real-preview");
        let mut harness = harness_with_keysounds_diff(&scratch);
        harness.state_mut().key_bounce.destination = ExportDestination::KeysoundsDiff;
        harness.state_mut().key_bounce.show();
        crate::smoke_tests::step_until(&mut harness, std::time::Duration::from_secs(20), |n| n.key_bounce.job.is_none());
        let state = &harness.state().key_bounce;
        assert!(state.preview.is_some(), "the preview render came back");
        assert!(state.previewed == Some(state.settings()), "a finished preview records the settings it was rendered with");
        let target = &state.preview.as_ref().unwrap()["targetFile"];
        assert_eq!(target["name"], json!("dawsu! - Journey (Tests) [Keysounds].osu"), "the application names the file Commit writes");
        assert_eq!((target["exists"].as_bool(), target["isOpen"].as_bool()), (Some(true), Some(false)));
    }

    #[test]
    fn kittest_keys_dialog_names_a_new_keysounds_file() {
        let scratch = Scratch::new("bounce-keys-new-target");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, source);
        put_keys_preview(&mut harness);
        harness.run_steps(2);
        assert!(
            harness.query_by_label_contains("Writes dawsu! - Journey (Tests) [Keysounds].osu (a new file)").is_some(),
            "the dialog names the [Keysounds] file it writes when there is none yet"
        );
        assert!(harness.query_by_label_contains("already exists").is_none());
        assert!(!disabled(&harness, "Commit 2 Keysounds to [Keysounds] →"));
    }

    #[test]
    fn kittest_keys_changed_setting_disables_commit_until_a_new_preview() {
        let scratch = Scratch::new("bounce-keys-stale");
        let mut harness = harness_with_keysounds_diff(&scratch);
        put_keys_preview(&mut harness);
        harness.run_steps(2);
        let label = "Commit 2 Keysounds to [Keysounds] →";
        assert!(!disabled(&harness, label), "a fresh preview can be committed");
        harness.state_mut().key_bounce.velocity_buckets = 8;
        harness.run_steps(2);
        assert!(disabled(&harness, label), "the preview was rendered with other settings");
        assert!(harness.query_by_label_contains("render the preview again").is_some(), "the dialog says why Commit is off");
        assert!(harness.query_by_label_contains("(last preview)").is_some(), "the old counts say they are the last preview's");
        // Back to the rendered settings: the preview stands for them again.
        harness.state_mut().key_bounce.velocity_buckets = 4;
        harness.run_steps(2);
        assert!(!disabled(&harness, label));
        assert!(harness.query_by_label_contains("(last preview)").is_none());
    }

    #[test]
    fn kittest_kit_changed_setting_disables_commit_until_a_new_preview() {
        let scratch = Scratch::new("bounce-kit-stale");
        let mut harness = harness_with_keysounds_diff(&scratch);
        {
            let state = &mut harness.state_mut().kit_bounce;
            state.open = true;
            state.job = None;
            state.samples = two_samples();
            state.previewed = Some(state.settings());
        }
        harness.run_steps(2);
        let label = "Commit 2 Samples to [Hitsounds] →";
        assert!(!disabled(&harness, label), "a fresh preview can be committed");
        harness.state_mut().kit_bounce.format = "wav16";
        harness.run_steps(2);
        assert!(harness.query_by_label(label).is_none() || disabled(&harness, label), "the preview was rendered as Ogg Vorbis");
        assert!(harness.query_by_label_contains("render the preview again").is_some(), "the dialog says why Commit is off");
    }

    #[test]
    fn rejected_kit_commit_requires_a_new_preview() {
        let scratch = Scratch::new("bounce-kit-rejected");
        let mut harness = harness_with_keysounds_diff(&scratch);
        let state = &mut harness.state_mut().kit_bounce;
        state.show();
        state.samples = two_samples();
        state.previewed = Some(state.settings());
        state.job = Some((Job::Commit, false));
        harness.run_steps(3);
        assert!(harness.state().kit_bounce.previewed.is_none());
        assert!(harness.state().kit_bounce.samples.is_empty());
    }

    #[test]
    fn kittest_kit_bounce_error_is_a_toast() {
        let scratch = Scratch::new("bounce-kit-toast");
        let mut harness = harness_with_keysounds_diff(&scratch);
        // No Drum VST3 is loaded, so the preview render is refused.
        harness.state_mut().kit_bounce.show();
        harness.run_steps(3);
        assert_eq!(harness.state().app.error(), None, "bounce errors go to a toast, not the error line");
        assert!(harness.query_by_label_contains("Load a Drum VST3 instrument first.").is_some(), "the toast says why");
    }

    #[test]
    fn kittest_keys_render_can_be_cancelled() {
        let scratch = Scratch::new("bounce-keys-cancel");
        let mut harness = harness_with_keysounds_diff(&scratch);
        {
            let state = &mut harness.state_mut().key_bounce;
            state.open = true;
            // A render running on the worker: its answer has not come back yet.
            state.job = Some((Job::Render, true));
        }
        // A few frames so the dialog has settled where the pointer clicks.
        harness.run_steps(6);
        harness.get_by_label("Cancel").click();
        harness.run_steps(2);
        assert!(harness.state().key_bounce.cancelling, "Cancel was clicked");
        assert!(harness.state().app.is_bounce_cancelled(), "Cancel stops the running bounce");
        assert!(harness.query_by_label_contains("Cancelling").is_some());
    }

    #[test]
    fn kittest_escape_cancels_a_running_render() {
        let scratch = Scratch::new("bounce-keys-escape");
        let mut harness = harness_with_keysounds_diff(&scratch);
        {
            let state = &mut harness.state_mut().key_bounce;
            state.open = true;
            state.job = Some((Job::Render, true));
        }
        harness.run_steps(4);
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        assert!(harness.state().key_bounce.open, "the dialog stays open while the render stops");
        assert!(harness.state().key_bounce.cancelling, "Escape starts Cancel");
        assert!(harness.state().app.is_bounce_cancelled(), "Escape stops the running bounce");
    }
}
