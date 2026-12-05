//! The bounce dialogs (MAP.md W4-4, Tauri `Vst3BounceModal.svelte`, `KeysoundBounceModal.svelte`,
//! `BounceSampleBank.svelte`, `OszBudgetGauge.svelte` and `lib/bounce.js`): render the drum VST3
//! kit, or the keysound tracks, to samples, see each sample and the .osz size against osu!'s
//! 10 MB ranking ceiling, then commit them to the [Hitsounds] difficulty.
//!
//! The renders run on the UI thread, as the native app's VST3 loads do: the dialog shows
//! "Rendering…" for a frame, then waits for the render (Tauri's Cancel render has nothing to stop
//! here).

use dawsu_application::bounce_plan::BounceAudioFormat;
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

/// The .osz size estimate and its bar (`OszBudgetGauge`).
fn gauge(ui: &mut egui::Ui, base: f64, bounced: f64) {
    let p = &crate::theme::palette();
    let total = base + bounced;
    let tone = budget_tone(total, OSZ_LIMIT_BYTES);
    let (label, colour) = match tone {
        "over" => ("Over 10.0 MB ranking ceiling", p.error),
        "caution" => ("Near 10.0 MB ceiling", p.warning),
        _ => ("Ranking safe", p.play),
    };
    ui.horizontal(|ui| {
        ui.label(format!(".osz size estimate: {} / {}", format_megabytes(total), format_megabytes(OSZ_LIMIT_BYTES)));
        ui.label(RichText::new(label).small().color(colour));
    });
    ui.add(egui::ProgressBar::new(((total / OSZ_LIMIT_BYTES).min(1.0)) as f32).fill(colour).desired_height(6.0));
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
                    let peak = sample["peakDbfs"].as_f64().map_or_else(|| "—".into(), |d| format!("{} dBFS", crate::colour::fixed(d, 1)));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} ms · {peak}", sample["durationMs"].as_u64().unwrap_or(0))).small().color(p.secondary));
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
}

impl Default for KitBounce {
    fn default() -> Self {
        KitBounce { open: false, exact: false, format: "ogg_vorbis", auto_trim: true, normalize: true, samples: Vec::new(), base: 0.0, bounced: 0.0, job: None }
    }
}

impl KitBounce {
    /// Opens the dialog and renders its preview, as Tauri's `openBounce` does.
    pub fn show(&mut self) {
        self.open = true;
        self.job = Some((Job::Render, false));
    }

    fn mode(&self) -> VelocityExportMode {
        if self.exact { VelocityExportMode::ExactPerVolume } else { VelocityExportMode::Tiered { max_interval: 20 } }
    }
    fn audio_format(&self) -> BounceAudioFormat {
        if self.format == "wav16" { BounceAudioFormat::Wav16 } else { BounceAudioFormat::OggVorbis }
    }
}

pub fn kit_window(ctx: &egui::Context, app: &mut Application, drums: &mut DrumView, state: &mut KitBounce) {
    if !state.open {
        return;
    }
    match state.job {
        Some((job, false)) => {
            drums.sync_app(app);
            match app.spawn_drum_vst_bounce(state.mode(), state.audio_format(), state.normalize, state.auto_trim, job == Job::Render) {
                Ok(()) => {
                    state.job = Some((job, true));
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                Err(error) => {
                    state.job = None;
                    if job == Job::Render {
                        state.samples.clear();
                        app.set_error(Some(format!("Bounce Preview: {error}")));
                    } else {
                        app.set_error(Some(format!("Bounce VST3 Kit: {error}")));
                    }
                }
            }
        }
        Some((job, true)) => {
            if let Some(outcome) = app.take_drum_vst_bounce_result() {
                state.job = None;
                match outcome {
                    Ok(dawsu_application::DrumVstBounceOutcome::Preview(res)) => {
                        state.samples = res["samples"].as_array().cloned().unwrap_or_default();
                        state.base = res["baseBytes"].as_f64().unwrap_or(0.0);
                        state.bounced = res["bouncedBytes"].as_f64().unwrap_or(0.0);
                    }
                    Ok(dawsu_application::DrumVstBounceOutcome::Rendered { plan, outputs }) => {
                        drums.sync_app(app);
                        app.set_status_after_plugin_render(format!("Bounced VST3 drums: staged {} samples across {} hits.", outputs.len(), plan.assignments.len()));
                        state.open = false;
                        return;
                    }
                    Err(error) => {
                        if job == Job::Render {
                            state.samples.clear();
                            app.set_error(Some(format!("Bounce Preview: {error}")));
                        } else {
                            app.set_error(Some(format!("Bounce VST3 Kit: {error}")));
                        }
                    }
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        None => {}
    }
    let busy = state.job.is_some();
    let mut open = true;
    let mut spec = crate::chrome::ModalSpec::new("bounce-kit", "Bounce VST3 Drum Kit", 620.0);
    spec.radius = 12;
    spec.backdrop_alpha = 166;
    spec.close_on_escape = !busy;
    spec.close_on_backdrop = !busy;
    spec.show_close = !busy;
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            ui.columns(2, |cols| {
                cols[0].add_enabled_ui(!busy, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Velocity mode");
                        egui::ComboBox::from_id_salt("bounce-kit-mode").selected_text(if state.exact { "Exact per volume" } else { "Smart 3-Tier (Ghost / Mid / Hard)" }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut state.exact, false, "Smart 3-Tier (Ghost / Mid / Hard)");
                            ui.selectable_value(&mut state.exact, true, "Exact per volume");
                        });
                    });
                });
                format_choice(&mut cols[1], "bounce-kit-format", &mut state.format, !busy);
            });
            crate::chrome::switch_row(ui, &mut state.auto_trim, "Auto-trim (-60 dBFS)", !busy);
            let norm_label = format!("Uniform kit peak normalize ({})", target_dbfs(state.format));
            crate::chrome::switch_row(ui, &mut state.normalize, &norm_label, !busy);
            gauge(ui, state.base, state.bounced);
            if let Some(sample) = sample_bank(ui, &state.samples)
                && let Some(vst) = app.drum_vst()
            {
                let note = sample["pitch"].as_u64().unwrap_or(36).min(127) as u8;
                vst.preview(note, sample["velocity"].as_u64().unwrap_or(100).clamp(1, 127) as u8);
            }
        });
        let mut close_now = false;
        m.footer(|ui| {
            if busy {
                ui.spinner();
                ui.label("Rendering…");
            } else {
                if crate::chrome::secondary_button(ui, "Render preview", true).clicked() {
                    state.job = Some((Job::Render, false));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let n = state.samples.len();
                    let label = format!("Commit {n} {} to [Hitsounds] →", if n == 1 { "Sample" } else { "Samples" });
                    if crate::chrome::primary_button(ui, &label, n > 0).clicked() {
                        state.job = Some((Job::Commit, false));
                    }
                    if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                        close_now = true;
                    }
                });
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

/// Bounce & Deduplicate Keysounds (from Generate's ▾ in the Keysounds Inspector).
pub struct KeyBounce {
    pub open: bool,
    velocity_buckets: u32,
    duration_ms: u32,
    flatten: bool,
    format: &'static str,
    preview: Option<Value>,
    job: Option<(Job, bool)>,
}

impl Default for KeyBounce {
    fn default() -> Self {
        KeyBounce { open: false, velocity_buckets: 4, duration_ms: 50, flatten: true, format: "ogg_vorbis", preview: None, job: None }
    }
}

impl KeyBounce {
    /// Opens the dialog and renders its preview, as Tauri's `openBounceModal` does.
    pub fn show(&mut self) {
        self.open = true;
        self.job = Some((Job::Render, false));
    }
    fn options(&self, kind: &str) -> Value {
        json!({ "kind": kind, "velocityBuckets": self.velocity_buckets, "durationBucketMs": self.duration_ms, "flattenChords": self.flatten, "format": self.format })
    }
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

pub fn keys_window(ctx: &egui::Context, app: &mut Application, roll: &mut crate::roll::Roll, state: &mut KeyBounce) {
    if !state.open {
        return;
    }
    match state.job {
        Some((job, false)) => {
            let kind = if job == Job::Render { "preview_bounce" } else { "generate_keysounds" };
            match app.spawn_keysounds_bounce(state.options(kind), job == Job::Render) {
                Ok(()) => {
                    state.job = Some((job, true));
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                Err(error) => {
                    state.job = None;
                    crate::toasts::show(crate::toasts::Input { tone: "error", title: (if job == Job::Render { "Bounce preview" } else { "Generate [Keysounds]" }).into(), body: error, ..Default::default() });
                }
            }
        }
        Some((job, true)) => {
            if let Some(outcome) = app.take_keysounds_bounce_result() {
                state.job = None;
                match outcome {
                    Ok(answer) => {
                        if job == Job::Render {
                            state.preview = answer.get("bouncePreview").cloned();
                        } else {
                            tell_generated(app, &answer["generated"]);
                            state.open = false;
                        }
                        roll.take_answer(answer);
                        if !state.open {
                            return;
                        }
                    }
                    Err(error) => crate::toasts::show(crate::toasts::Input { tone: "error", title: (if job == Job::Render { "Bounce preview" } else { "Generate [Keysounds]" }).into(), body: error, ..Default::default() }),
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        None => {}
    }
    let busy = state.job.is_some();
    let empty = Vec::new();
    let preview = state.preview.clone().unwrap_or_default();
    let samples = preview["samples"].as_array().unwrap_or(&empty);
    let source = preview["sourceNotes"].as_f64().unwrap_or(0.0);
    let mut audition = Vec::new();
    let mut open = true;
    let mut spec = crate::chrome::ModalSpec::new("bounce-keys", "Bounce & Deduplicate Keysounds", 620.0);
    spec.radius = 12;
    spec.backdrop_alpha = 166;
    spec.close_on_escape = !busy;
    spec.close_on_backdrop = !busy;
    spec.show_close = !busy;
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            ui.label(format!("{} MIDI notes → {} unique samples ({}% deduplicated)", source as i64, samples.len(), dedup_percent(source, samples.len() as f64)));
            ui.columns(2, |cols| {
                cols[0].add_enabled_ui(!busy, |ui| {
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
            let flat_label = format!("Flatten chords (uniform gain {})", target_dbfs(state.format));
            crate::chrome::switch_row(ui, &mut state.flatten, &flat_label, !busy);
            gauge(ui, preview["baseBytes"].as_f64().unwrap_or(0.0), preview["bouncedBytes"].as_f64().unwrap_or(0.0));
            if let Some(sample) = sample_bank(ui, samples) {
                let pitches: Vec<u8> = sample["pitches"].as_array().map(|a| a.iter().filter_map(Value::as_u64).map(|p| p.min(127) as u8).collect()).unwrap_or_else(|| vec![60]);
                audition = pitches;
            }
        });
        let mut close_now = false;
        m.footer(|ui| {
            if busy {
                ui.spinner();
                ui.label("Rendering…");
            } else {
                if crate::chrome::secondary_button(ui, "Render preview", true).clicked() {
                    state.job = Some((Job::Render, false));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = format!("Commit {} Keysounds to [Hitsounds] →", samples.len());
                    if crate::chrome::primary_button(ui, &label, !samples.is_empty()).clicked() {
                        state.job = Some((Job::Commit, false));
                    }
                    if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                        close_now = true;
                    }
                });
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
        vec![
            json!({ "filename": "ks-a.wav", "durationMs": 100, "usageCount": 3 }),
            json!({ "filename": "ks-b.wav", "durationMs": 120, "usageCount": 1 }),
        ]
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

    /// Puts a rendered preview into the Keysounds dialog, as a finished Render preview does.
    fn put_keys_preview(native: &mut Native) {
        let state = &mut native.key_bounce;
        state.open = true;
        state.job = None;
        state.preview = Some(json!({ "sourceNotes": 4, "baseBytes": 1000, "bouncedBytes": 2000, "samples": two_samples() }));
    }

    #[test]
    fn kittest_keys_commit_names_keysounds_and_warns_it_is_replaced() {
        let scratch = Scratch::new("bounce-keys-target");
        let mut harness = harness_with_keysounds_diff(&scratch);
        put_keys_preview(harness.state_mut());
        harness.run_steps(2);
        let label = "Commit 2 Keysounds to [Keysounds] →";
        assert!(!disabled(&harness, label), "a fresh preview can be committed to [Keysounds]");
        assert!(harness.query_by_label_contains("to [Hitsounds]").is_none(), "the keys commit writes [Keysounds], not [Hitsounds]");
        assert!(
            harness.query_by_label_contains("dawsu! - Journey (Tests) [Keysounds].osu already exists").is_some(),
            "the dialog warns that Commit replaces the [Keysounds] file"
        );
    }

    #[test]
    fn kittest_keys_changed_setting_disables_commit_until_a_new_preview() {
        let scratch = Scratch::new("bounce-keys-stale");
        let mut harness = harness_with_keysounds_diff(&scratch);
        put_keys_preview(harness.state_mut());
        harness.run_steps(2);
        harness.state_mut().key_bounce.velocity_buckets = 8;
        harness.run_steps(2);
        assert!(disabled(&harness, "Commit 2 Keysounds to [Keysounds] →"), "the preview was rendered with other settings");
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
        }
        harness.run_steps(2);
        harness.state_mut().kit_bounce.format = "wav16";
        harness.run_steps(2);
        assert!(disabled(&harness, "Commit 2 Samples to [Hitsounds] →"), "the preview was rendered as Ogg Vorbis");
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
        harness.run_steps(2);
        harness.get_by_label("Cancel").click();
        harness.run_steps(2);
        assert!(harness.state().app.bounce_cancel.is_cancelled(), "Cancel stops the running bounce");
        assert!(harness.query_by_label_contains("Cancelling").is_some());
    }
}
