//! Bounce VST3 Drum Kit: check the files, render them, listen, then commit them to [Hitsounds].

use super::{Ask, Job, OSZ_LIMIT_BYTES, footer, format_choice, gauge, sample_bank, stale_note, target_dbfs, tell_bounce_error};
use dawsu_application::bounce_plan::{BounceAudioFormat, DrumConversionReview};
use dawsu_application::drum_view::DrumView;
use dawsu_application::{Application, VelocityExportMode};
use eframe::egui;
use serde_json::Value;

/// The settings a kit preview was rendered with: exact velocity, format, auto-trim, normalize and
/// the most files per MIDI note.
type KitSettings = (bool, &'static str, bool, bool, [u8; 128]);

/// The "files for this drum" choices; 0 follows Velocity mode.
const FILE_LIMITS: [u8; 9] = [0, 1, 2, 3, 4, 5, 6, 8, 127];

fn file_limit_label(limit: u8) -> String {
    match limit {
        0 => "Auto".into(),
        1 => "1 file".into(),
        127 => "Exact strengths".into(),
        n => format!("Up to {n} files"),
    }
}

/// Bounce VST3 Drum Kit (opened from the drum instrument slot).
pub struct KitBounce {
    pub open: bool,
    pub(super) exact: bool,
    pub(super) format: &'static str,
    auto_trim: bool,
    normalize: bool,
    /// The most files each MIDI note gets; 0 follows Velocity mode.
    pub(super) files: [u8; 128],
    /// Commit as soon as the running render is done and has nothing to check.
    then_commit: bool,
    pub(super) samples: Vec<Value>,
    base: f64,
    pub(super) bounced: f64,
    /// A render asked for or running asynchronously on the backend's worker thread.
    pub(super) job: Option<(Job, bool)>,
    /// The settings `samples` were rendered with; Commit waits while they differ from the shown ones.
    pub(super) previewed: Option<KitSettings>,
    planned: Option<KitSettings>,
    /// Render preview was pressed on a finished preview: check the files again, then render.
    again: bool,
    checking: Option<std::sync::mpsc::Receiver<Result<DrumConversionReview, String>>>,
    pub(super) review: Option<DrumConversionReview>,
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
            files: [0; 128],
            then_commit: false,
            samples: Vec::new(),
            base: 0.0,
            bounced: 0.0,
            job: None,
            previewed: None,
            planned: None,
            again: false,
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
        self.then_commit = false;
        self.job = None;
        self.planned = None;
        self.again = false;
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

    /// Starts the render that Render preview asked for, once the files are checked.
    fn render_again(&mut self) {
        if !self.again || self.checking.is_some() {
            return;
        }
        self.again = false;
        let Some(review) = &self.review else { return };
        if review.rows().is_empty() {
            // The old preview has no hits any more, so the window says that instead.
            self.samples.clear();
            self.previewed = None;
        } else {
            self.job = Some((Job::Render, false));
        }
    }

    pub(super) fn settings(&self) -> KitSettings {
        (self.exact, self.format, self.auto_trim, self.normalize, self.files)
    }

    fn mode(&self) -> VelocityExportMode {
        VelocityExportMode::PerDrum { max_interval: if self.exact { 0 } else { 20 }, files: self.files }
    }

    /// The preview shows something to look at before the files are saved: a cut or silent sound, or
    /// a kit or .osz over its size limit.
    pub(super) fn needs_a_look(&self, osz_limit: f64) -> bool {
        self.samples.is_empty()
            || self.samples.iter().any(|s| s["truncated"] == true || s["silent"] == true)
            || self.bounced > OSZ_LIMIT_BYTES
            || self.base + self.bounced > osz_limit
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
    if state.job.is_none() && (state.again || state.previewed != Some(state.settings())) {
        state.poll_plan(app, drums, ctx);
        state.render_again();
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
                        if std::mem::take(&mut state.then_commit) {
                            if state.needs_a_look(app.bancho_osz_limit_bytes() as f64) {
                                crate::toasts::show(crate::toasts::Input {
                                    tone: "warning",
                                    title: "Check the sounds before saving".into(),
                                    body: "A sound is cut off or the files are too big. Nothing was saved yet.".into(),
                                    ..Default::default()
                                });
                            } else {
                                state.job = Some((Job::Commit, false));
                            }
                        }
                    }
                    Ok(dawsu_application::DrumVstBounceOutcome::Rendered { .. }) => {
                        let text = app.status().split(" Files: ").next().unwrap_or_default().to_owned();
                        drums.sync_app(app);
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
                        state.then_commit = false;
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
                crate::controls::enabled_ui(&mut cols[0], !busy, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Velocity mode");
                        crate::controls::combo("bounce-kit-mode")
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
                        let mut drum = None;
                        for row in rows {
                            ui.separator();
                            if drum != Some(&row["pitch"]) {
                                drum = Some(&row["pitch"]);
                                file_limit_row(ui, row, &mut state.files);
                            }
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
                if let Some(sample) = crate::controls::enabled_ui(ui, !busy && !stale, |ui| sample_bank(ui, &state.samples)).inner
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
            let can_commit = n > 0 && state.previewed == Some(state.settings());
            let can_render = state.planned == Some(state.settings()) && state.review.as_ref().is_some_and(|r| !r.rows().is_empty());
            let label = match (can_commit, n) {
                (false, _) => "Render and commit to [Hitsounds] →".into(),
                (true, 1) => "Commit 1 Sample to [Hitsounds] →".into(),
                (true, n) => format!("Commit {n} Samples to [Hitsounds] →"),
            };
            if !busy && !can_render && !can_commit {
                if crate::chrome::secondary_button(ui, "Check files again", state.checking.is_none()).clicked() {
                    state.planned = None;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close_now = crate::chrome::secondary_button(ui, "Close", true).clicked();
                });
                return;
            }
            match footer(ui, app, busy, &mut state.cancelling, &label, can_commit || can_render, None) {
                Some(Ask::Render) if !can_render => {
                    state.again = true;
                    state.planned = None;
                }
                Some(Ask::Render) => state.job = Some((Job::Render, false)),
                Some(Ask::Commit) => {
                    state.again = false;
                    state.then_commit = !can_commit;
                    state.job = Some((if can_commit { Job::Commit } else { Job::Render }, false));
                }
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
        state.again = false;
    }
}

/// One drum's own number of files in the list to render.
fn file_limit_row(ui: &mut egui::Ui, row: &Value, files: &mut [u8; 128]) {
    let Some(limit) = row["pitch"].as_u64().and_then(|pitch| files.get_mut(pitch as usize)) else { return };
    let name = row["instrument"].as_str().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(name);
        let id = ("bounce-kit-files", row["filename"].as_str().unwrap_or_default());
        let combo = crate::controls::combo(id).selected_text(file_limit_label(*limit)).show_ui(ui, |ui| {
            for choice in FILE_LIMITS {
                ui.selectable_value(limit, choice, file_limit_label(choice));
            }
        });
        let hint = "How many strengths of this drum get their own file. Auto follows Velocity mode.";
        combo.response.on_hover_text(hint).widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{name}: files")));
    });
}
