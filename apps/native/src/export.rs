//! The Export window (MAP.md W4-1, Tauri `ExportWindow` and `lib/export.js`): the difficulties to
//! write into, the copy and output options, a preview of what each difficulty gets, then Export.
//! Every step is the backend's own call (`request_export_preview`, `export_status`, `run_export`,
//! `listen_export_target`), the ones the Tauri export commands make.

use dawsu_application::{AdditionOnlyNormal, Application, ExportOptions, ExportWriteMode, MixFormat, SingleSampleFormat, TickPolicy, desktop_services::ExportCache};
use dawsu_foundation::{Hitsound, SampleSet};
use dawsu_hitsounding::copy::{CopyCollisionPolicy, CopyOptions, FallbackSound, SliderEndMuteOptions};
use eframe::egui::{self, RichText};
use std::path::PathBuf;

/// The window's choices, as `defaultChoices` in `lib/export.js` sets them.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    pub left_out: Vec<String>,
    pub match_within: f64,
    pub copy_volumes: bool,
    pub later_wins: bool,
    pub base: bool,
    pub slider_audio: bool,
    pub mix_format: MixFormat,
    pub slider_end_mute: SliderEndMuteOptions,
    /// The hitsound an object no source hit matched takes (`fallbackSound`), off when none.
    pub fallback_sound: Option<FallbackSound>,
    pub auto_fix_staged_mixes: bool,
    pub write_mode: ExportWriteMode,
    pub hitsound_only_dir: Option<PathBuf>,
    pub single_format: SingleSampleFormat,
    pub addition_only_normal: AdditionOnlyNormal,
    pub tick_policy: TickPolicy,
    pub allow_schema_growth: bool,
    pub auto_cleanup_stale: bool,
    pub take_over_samples: bool,
    pub apply_volume_envelope: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Choices {
            left_out: Vec::new(),
            match_within: 5.0,
            copy_volumes: true,
            later_wins: false,
            base: false,
            slider_audio: false,
            mix_format: MixFormat::Wav16,
            slider_end_mute: SliderEndMuteOptions::default(),
            fallback_sound: None,
            auto_fix_staged_mixes: false,
            write_mode: ExportWriteMode::Direct,
            hitsound_only_dir: None,
            single_format: SingleSampleFormat::Source,
            addition_only_normal: AdditionOnlyNormal::Difficulty,
            tick_policy: TickPolicy::Ignore,
            allow_schema_growth: true,
            auto_cleanup_stale: true,
            take_over_samples: false,
            apply_volume_envelope: true,
        }
    }
}

/// `clampFallbackVolume`: a fallback sound plays at 5 to 100 %.
pub fn clamp_fallback_volume(volume: i32) -> i32 {
    volume.clamp(5, 100)
}

/// `divisorPresets`: the Beat snap choices for slider-end muting, by the divisors they mute on.
pub const DIVISOR_PRESETS: [(&str, &[u32]); 6] = [
    ("Any beat", &[]),
    ("Off-beat (not 1/1)", &[2, 4, 3, 8, 6, 16, 12]),
    ("1/2 beats", &[2]),
    ("1/4 beats", &[4]),
    ("1/3 beats", &[3]),
    ("1/2 & 1/4", &[2, 4]),
];

/// `divisorPresetFrom`: the preset a divisor list is, Any beat for any other list.
pub fn divisor_preset(divisors: &[u32]) -> &'static str {
    DIVISOR_PRESETS.iter().find(|(_, d)| *d == divisors).map_or(DIVISOR_PRESETS[0].0, |(name, _)| name)
}

/// `matchWithinValid`: Match within is a number from 0 to 1000 ms.
pub fn match_within_valid(ms: f64) -> bool {
    ms.is_finite() && (0.0..=1000.0).contains(&ms)
}

/// `copyOptions`: the old Copy dialog's defaults with Match within, Copy volumes, Later wins and the
/// slider-end mute from the window.
pub fn copy_options(choices: &Choices) -> CopyOptions {
    CopyOptions {
        leniency: choices.match_within,
        collision_policy: if choices.later_wins { CopyCollisionPolicy::LaterWins } else { CopyCollisionPolicy::Merge },
        copy_volumes: choices.copy_volumes,
        slider_end_mute: if choices.slider_end_mute.enabled { choices.slider_end_mute.clone() } else { SliderEndMuteOptions::default() },
        fallback_sound: choices.fallback_sound.map(|f| FallbackSound { volume: clamp_fallback_volume(f.volume), ..f }),
        ..CopyOptions::default()
    }
}

/// `previewRequest`: what Preview asks the backend to plan.
pub fn options(choices: &Choices, targets: &[PathBuf]) -> ExportOptions {
    let included = targets.iter().filter(|t| !t.file_name().is_some_and(|n| choices.left_out.iter().any(|l| *l == n.to_string_lossy()))).cloned().collect();
    ExportOptions {
        targets: included,
        copy: copy_options(choices),
        base: choices.base,
        slider_audio: choices.slider_audio,
        auto_fix_staged_mixes: choices.auto_fix_staged_mixes,
        mix_format: choices.mix_format,
        write_mode: choices.write_mode,
        hitsound_only_dir: if choices.write_mode == ExportWriteMode::HitsoundOnly { choices.hitsound_only_dir.clone() } else { None },
        single_format: choices.single_format,
        addition_only_normal: choices.addition_only_normal,
        tick_policy: choices.tick_policy,
        allow_schema_growth: choices.allow_schema_growth,
        auto_cleanup_stale: choices.auto_cleanup_stale,
        take_over_samples: choices.take_over_samples,
        apply_volume_envelope: choices.apply_volume_envelope,
    }
}

/// The window's state: open, its choices for the map they were read for, the preview it asked for.
#[derive(Default)]
pub struct Export {
    pub open: bool,
    choices: Choices,
    for_map: Option<PathBuf>,
    /// The preview this window asked for, and the choices it was asked with.
    sent: Option<(u64, Choices)>,
    cache: ExportCache,
    listening: bool,
    /// The unused-files dry run: running (its answer comes on the channel), or its files.
    dry_run: Option<std::sync::mpsc::Receiver<Result<Vec<dawsu_application::UnusedSampleCandidate>, String>>>,
    dry_run_files: Option<Result<Vec<dawsu_application::UnusedSampleCandidate>, String>>,
    /// The section each file's Compare .osu shows ("" for all).
    diff_section: std::collections::HashMap<PathBuf, String>,
}

fn name_of(path: &std::path::Path) -> String {
    path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

pub fn window(ctx: &egui::Context, app: &mut Application, export: &mut Export) {
    if !export.open {
        return;
    }
    let p = &crate::theme::palette();
    // The choices the difficulty keeps (`export_choices`), read when another map is shown.
    let path = app.document().map(|d| d.path.clone());
    if export.for_map != path {
        export.for_map = path.clone();
        export.sent = None;
        let saved = app.document().and_then(|d| d.export_choices()).cloned();
        export.choices = saved.map_or_else(Choices::default, |c| Choices {
            left_out: c.left_out,
            match_within: c.match_within,
            copy_volumes: c.copy_volumes,
            later_wins: c.later_wins,
            base: c.base,
            slider_audio: c.slider_audio,
            mix_format: c.mix_format,
            slider_end_mute: c.slider_end_mute,
            fallback_sound: c.fallback_sound,
            auto_fix_staged_mixes: c.auto_fix_staged_mixes,
            write_mode: c.write_mode,
            single_format: c.single_format,
            addition_only_normal: c.addition_only_normal,
            tick_policy: c.tick_policy,
            allow_schema_growth: c.allow_schema_growth,
            auto_cleanup_stale: c.auto_cleanup_stale,
            take_over_samples: c.take_over_samples,
            apply_volume_envelope: c.apply_volume_envelope,
            ..Choices::default()
        });
    }
    let targets = export.cache.refresh_targets(app).to_vec();
    let version_name = app.document().and_then(|d| d.file.value("Metadata", "Version"));
    let title = dawsu_application::desktop_services::export_title_from_parts(app.document().map(|d| d.title.as_str()), version_name.as_deref());
    let mut open = export.open;
    let mut ask_preview = false;
    let mut ask_export = None;
    let mut listen = None;
    let mut start_dry_run = false;
    if let Some(rx) = &export.dry_run {
        match rx.try_recv() {
            Ok(result) => {
                export.dry_run_files = Some(result);
                export.dry_run = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => export.dry_run = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
        }
    }
    let mut spec = crate::chrome::ModalSpec::new("export-window", &title, 960.0);
    spec.max_height = 660.0;
    spec.radius = 12;
    spec.backdrop_alpha = 148;
    spec.fill = Some(p.canvas);
    let mut footer_info: Option<(bool, bool, usize, Option<u64>, bool)> = None;
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            let Some(document) = app.document() else {
                ui.label("Open a difficulty to export it.");
                return;
            };
            let version = document.composer.history.version();
            let source = document.path.clone();
            let c = &mut export.choices;
            let status = app.export_status();
            let mine = export.sent.as_ref().is_some_and(|(id, sent)| status.preview.is_some_and(|p| p.id == *id) && sent == c);
            let preview = status.preview.filter(|_| mine);
            let stale = preview.is_some_and(|p| status.stale || p.plan.version != version || p.plan.source != source);
            let count = options(c, &targets).targets.len() + usize::from(c.base);
            let can_export = preview.is_some() && !stale && count > 0 && !app.is_busy() && !status.writing && match_within_valid(c.match_within);
            let previewing = status.running || status.waiting;
            let can_preview = !previewing && count > 0 && match_within_valid(c.match_within);
            footer_info = Some((can_preview, can_export, count, preview.map(|p| p.id), previewing));

            egui::ScrollArea::vertical().id_salt("export-body").max_height(520.0).auto_shrink(false).show(ui, |ui| {
                ui.columns(2, |cols| {
                    let ui = &mut cols[0];
                    egui::Frame::new().fill(p.panel).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(8).inner_margin(12).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Write into").size(13.0).family(crate::theme::semi_family()));
                        if targets.is_empty() {
                            ui.label(RichText::new("No other difficulty in this mapset.").color(p.muted));
                        }
                        for target in &targets {
                            let name = name_of(target);
                            let mut on = !c.left_out.contains(&name);
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut on, &name).changed() {
                                    if on { c.left_out.retain(|l| *l != name) } else { c.left_out.push(name.clone()) }
                                }
                                if ui.small_button("▶").on_hover_text("Listen to this difficulty as Export would write it").clicked() {
                                    listen = Some(target.clone());
                                }
                            });
                        }
                        ui.checkbox(&mut c.base, "Also write the base [Hitsounds] difficulty");
                        ui.add_enabled(c.base, egui::Checkbox::new(&mut c.slider_audio, "with slider slide, whistle and tick audio"));
                        ui.separator();
                        ui.label(RichText::new("Matching").size(13.0).family(crate::theme::semi_family()));
                        ui.horizontal(|ui| {
                            ui.label("Match within");
                            ui.add(egui::DragValue::new(&mut c.match_within).range(0.0..=1000.0).speed(0.5).suffix(" ms"));
                        });
                        ui.checkbox(&mut c.copy_volumes, "Copy volumes");
                        ui.checkbox(&mut c.later_wins, "Later moment wins (instead of merging nearby hits)");
                        ui.checkbox(&mut c.slider_end_mute.enabled, "Mute slider ends");
                        if c.slider_end_mute.enabled {
                            ui.horizontal(|ui| {
                                ui.label("at least");
                                ui.add(egui::DragValue::new(&mut c.slider_end_mute.min_beats).range(0.0..=64.0).speed(0.05).suffix(" beats"));
                            });
                            egui::ComboBox::from_label("Beat snap").selected_text(divisor_preset(&c.slider_end_mute.divisors)).show_ui(ui, |ui| {
                                for (name, divisors) in DIVISOR_PRESETS {
                                    if ui.selectable_label(divisor_preset(&c.slider_end_mute.divisors) == name, name).clicked() {
                                        c.slider_end_mute.divisors = divisors.to_vec();
                                    }
                                }
                            });
                            ui.checkbox(&mut c.slider_end_mute.mute_spinner_ends, "and spinner ends");
                            ui.checkbox(&mut c.slider_end_mute.only_unhit, "only ends with no hitsound");
                            ui.label(RichText::new("5% volume · keeps hitsounded ends").small().color(p.muted));
                        }
                        // Tauri's Fallback sound: a hitnormal for target objects no source hit matched.
                        ui.horizontal(|ui| {
                            let sets = [(None, "Off"), (Some(SampleSet::Normal), "Normal"), (Some(SampleSet::Soft), "Soft"), (Some(SampleSet::Drum), "Drum")];
                            let now = c.fallback_sound.as_ref().map(|f| f.set);
                            let shown = sets.iter().find(|(s, _)| *s == now).map_or("Off", |(_, n)| *n);
                            egui::ComboBox::from_label("Fallback sound").selected_text(shown).show_ui(ui, |ui| {
                                for (set, name) in sets {
                                    if ui.selectable_label(set == now, name).clicked() {
                                        let volume = c.fallback_sound.as_ref().map_or(80, |f| f.volume);
                                        c.fallback_sound = set.map(|set| FallbackSound { set, sound: Hitsound::Normal, volume });
                                    }
                                }
                            }).response.on_hover_text("Optional hitsound for target objects that did not match any source hit");
                            if let Some(fallback) = c.fallback_sound.as_mut() {
                                ui.add(egui::DragValue::new(&mut fallback.volume).range(5..=100).suffix(" %"));
                            }
                        });
                    });

                    let ui = &mut cols[1];
                    egui::Frame::new().fill(p.panel).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(8).inner_margin(12).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Output").size(13.0).family(crate::theme::semi_family()));
                        egui::ComboBox::from_label("Mix format").selected_text(format!("{:?}", c.mix_format)).show_ui(ui, |ui| {
                            for (format, label) in [(MixFormat::Wav16, "WAV 16-bit"), (MixFormat::Wav32f, "WAV 32-bit float"), (MixFormat::OggVorbis, "OGG Vorbis")] {
                                ui.selectable_value(&mut c.mix_format, format, label);
                            }
                        });
                        egui::ComboBox::from_label("Single samples").selected_text(format!("{:?}", c.single_format)).show_ui(ui, |ui| {
                            ui.selectable_value(&mut c.single_format, SingleSampleFormat::Source, "Keep as they are");
                            ui.selectable_value(&mut c.single_format, SingleSampleFormat::MatchMixFormat, "Match the mix format");
                        });
                        egui::ComboBox::from_label("Addition-only hitnormal").selected_text(format!("{:?}", c.addition_only_normal)).show_ui(ui, |ui| {
                            for (policy, label) in [(AdditionOnlyNormal::Difficulty, "The difficulty's"), (AdditionOnlyNormal::AdditionsSet, "The additions' set"), (AdditionOnlyNormal::SkinNormal, "Skin normal"), (AdditionOnlyNormal::SkinSoft, "Skin soft"), (AdditionOnlyNormal::SkinDrum, "Skin drum"), (AdditionOnlyNormal::Silent, "Silent")] {
                                ui.selectable_value(&mut c.addition_only_normal, policy, label);
                            }
                        });
                        egui::ComboBox::from_label("Slider ticks").selected_text(format!("{:?}", c.tick_policy)).show_ui(ui, |ui| {
                            ui.selectable_value(&mut c.tick_policy, TickPolicy::Ignore, "Ignore unmatched ticks");
                            ui.selectable_value(&mut c.tick_policy, TickPolicy::Render, "Render them as slider ticks");
                        });
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut c.write_mode, ExportWriteMode::Direct, "Into the mapset");
                            ui.radio_value(&mut c.write_mode, ExportWriteMode::HitsoundOnly, "Hitsound-only folder");
                        });
                        if c.write_mode == ExportWriteMode::HitsoundOnly {
                            ui.horizontal(|ui| {
                                ui.label(c.hitsound_only_dir.as_ref().map_or("A folder beside the mapset".into(), |d| d.display().to_string()));
                                if ui.small_button("Choose…").clicked()
                                    && let Some(folder) = rfd::FileDialog::new().set_title("Hitsound-only folder").pick_folder()
                                {
                                    c.hitsound_only_dir = Some(folder);
                                }
                            });
                        }
                        ui.checkbox(&mut c.allow_schema_growth, "New mixes may take new custom indexes");
                        ui.checkbox(&mut c.auto_cleanup_stale, "Archive stale dawsu! mixes");
                        ui.checkbox(&mut c.take_over_samples, "Also archive the mapper's unused samples (backed up)");
                        ui.checkbox(&mut c.apply_volume_envelope, "Apply the volume envelope");
                        ui.checkbox(&mut c.auto_fix_staged_mixes, "Fix new mixes for ranking (silence, length, size)");
                    });
                });
                ui.add_space(10.0);
                if let Some((done, total)) = status.progress.filter(|_| previewing) {
                    ui.label(RichText::new(format!("Previewing {done}/{total}…")).color(p.accent));
                }
                if let Some(error) = status.error.or(status.write_error) {
                    ui.label(RichText::new(error).color(p.error));
                }
                if status.writing {
                    ui.label("Writing…");
                } else if let Some(written) = status.written {
                    ui.label(RichText::new(format!("Wrote {written} {}. Backups are in {}.", if written == 1 { "file" } else { "files" }, app.backups_folder().display())).color(p.accent));
                }
                if stale {
                    ui.label(RichText::new("The map or the options changed since this preview. Preview again.").color(p.warning));
                }
                if let Some(preview) = preview {
                    egui::Frame::new().fill(p.panel).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(8).inner_margin(12).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(&preview.plan.label).family(crate::theme::semi_family()));
                        for counts in &preview.plan.targets {
                            let planned = preview.plan.files.iter().find(|f| f.path == counts.path);
                            let diff = planned.map(|f| f.diff_summary());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(name_of(&counts.path)).strong());
                                ui.label(format!("{} matched · {} unmatched · {} changed · {} collisions · {} muted", counts.matched, counts.unmatched, counts.changed, counts.collisions, counts.muted));
                                if diff.is_some_and(|d| d.byte_identical) {
                                    ui.label(RichText::new("unchanged").color(p.muted));
                                } else if let Some(d) = diff {
                                    ui.label(RichText::new(format!("+{} −{} lines", d.added, d.removed)).color(p.secondary));
                                }
                            });
                            if let Some(d) = diff.filter(|d| !d.is_empty()) {
                                compare(ui, &counts.path, d, &mut export.diff_section);
                            }
                        }
                        for line in preview.plan.sample_warning_lines() {
                            ui.label(RichText::new(line).small().color(p.warning));
                        }
                        for line in preview.plan.volume_clarity_lines() {
                            ui.label(RichText::new(line).small());
                        }
                        for line in &preview.plan.details {
                            ui.label(RichText::new(line).small().color(p.secondary));
                        }
                    });
                }
                for problem in status.problems {
                    ui.label(RichText::new(format!("{} · {}", name_of(&problem.target), problem.message)).small().color(p.warning));
                }
                // Tauri's Unused files dry-run: the dawsu! sample files Export would archive.
                let found = export.dry_run_files.as_ref().and_then(|f| f.as_ref().ok()).map(Vec::len);
                let head = match found { Some(n) => format!("Unused files dry-run ({n} removable)"), None => "Unused files dry-run".into() };
                let collapsing = egui::CollapsingHeader::new(head).id_salt("export-dry-run").show(ui, |ui| {
                    let busy = export.dry_run.is_some();
                    if crate::chrome::secondary_button(ui, if busy { "Checking…" } else { "Refresh dry-run" }, !busy).clicked() {
                        start_dry_run = true;
                    }
                    match &export.dry_run_files {
                        Some(Ok(files)) if files.is_empty() => {
                            ui.label(RichText::new("No unused dawsu! sample files found.").color(p.secondary));
                        }
                        Some(Ok(files)) => {
                            for file in files {
                                ui.horizontal(|ui| {
                                    ui.label(&file.name);
                                    ui.label(RichText::new(format!("{} KB · {}", (file.size_bytes / 1024).max(1), file.reason)).small().color(p.muted));
                                });
                            }
                        }
                        Some(Err(error)) => {
                            ui.label(RichText::new(error).color(p.error));
                        }
                        None => {}
                    }
                });
                if collapsing.header_response.clicked() && export.dry_run_files.is_none() && export.dry_run.is_none() {
                    start_dry_run = true;
                }
            });
        });
        let mut close_now = false;
        m.footer(|ui| {
            if export.listening && crate::chrome::secondary_button(ui, "Stop listening", true).clicked() {
                listen = Some(PathBuf::new());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if let Some((can_preview, can_export, count, preview_id, _)) = footer_info {
                    let label = format!("Export {count} {}", if count == 1 { "difficulty" } else { "difficulties" });
                    if crate::chrome::primary_button(ui, &label, can_export)
                        .on_disabled_hover_text("Preview first; Export writes what the preview shows")
                        .clicked()
                    {
                        ask_export = preview_id;
                    }
                    if crate::chrome::secondary_button(ui, "Preview", can_preview).clicked() {
                        ask_preview = true;
                    }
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
    export.open = open;
    if start_dry_run {
        match app.plan_sweep_snapshot() {
            Some(snapshot) => {
                let (tx, rx) = std::sync::mpsc::channel();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(dawsu_application::run_plan_sweep(snapshot));
                    ctx.request_repaint();
                });
                export.dry_run = Some(rx);
            }
            None => export.dry_run_files = Some(Ok(Vec::new())),
        }
    }
    if ask_preview {
        let options = options(&export.choices, &targets);
        match app.request_export_preview(options) {
            Ok(id) => export.sent = Some((id, export.choices.clone())),
            Err(error) => app.set_error(Some(error)),
        }
    }
    if let Some(id) = ask_export
        && let Err(error) = app.run_export(id)
    {
        app.set_error(Some(error));
    }
    match listen {
        Some(target) if target.as_os_str().is_empty() => {
            app.stop_export_listen();
            export.listening = false;
        }
        Some(target) => match app.listen_export_target(&target) {
            Ok(()) => export.listening = true,
            Err(error) => app.set_error(Some(error)),
        },
        None => {}
    }
    if !export.open && export.listening {
        app.stop_export_listen();
        export.listening = false;
    }
    let _ = path;
}

/// Tauri's `OsuDiffDrawer`: Compare .osu with the added and removed line counts, a chip per section
/// when there are several, and the lines (number, + or −, text) in their sections.
fn compare(ui: &mut egui::Ui, path: &std::path::Path, diff: &dawsu_application::output::OsuDiffSummary, sections: &mut std::collections::HashMap<PathBuf, String>) {
    let p = crate::theme::palette();
    let (add, remove) = (egui::Color32::from_rgb(0x4c, 0xd9, 0x64), egui::Color32::from_rgb(0xff, 0x6b, 0x6b));
    egui::CollapsingHeader::new(format!("Compare .osu (+{} / −{} lines)", diff.added, diff.removed)).id_salt(("export-diff", path)).show(ui, |ui| {
        let active = sections.entry(path.to_path_buf()).or_default();
        if !diff.sections.iter().any(|s| s.section == *active) {
            active.clear();
        }
        if diff.sections.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(active.is_empty(), "All").clicked() {
                    active.clear();
                }
                for s in &diff.sections {
                    if ui.selectable_label(*active == s.section, format!("{} +{}/−{}", s.section, s.added, s.removed)).clicked() {
                        *active = s.section.clone();
                    }
                }
            });
        }
        let mut last: Option<&str> = None;
        for entry in diff.entries.iter().filter(|e| active.is_empty() || e.section.as_deref().unwrap_or("Header") == active.as_str()) {
            if entry.section.as_deref() != last {
                last = entry.section.as_deref();
                if let Some(section) = last {
                    ui.label(RichText::new(section).small().strong().color(p.secondary));
                }
            }
            let added = entry.kind == dawsu_application::output::OsuDiffKind::Added;
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{:>5}", entry.line)).monospace().small().color(p.muted));
                ui.label(RichText::new(if added { "+" } else { "−" }).monospace().small().color(if added { add } else { remove }));
                ui.label(RichText::new(&entry.text).monospace().small().color(if added { add } else { remove }));
            });
        }
        // `filterDiffGroups`: the lines the backend left out, for the section shown.
        let truncated = if active.is_empty() { diff.truncated } else { diff.sections.iter().find(|s| s.section == *active).map_or(0, |s| s.truncated) };
        if truncated > 0 {
            ui.label(RichText::new(format!("… {truncated} more changed {}", if truncated == 1 { "line" } else { "lines" })).small().color(p.muted));
        }

    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `divisorPresetFrom` and `divisorsFromPreset`: a list reads as its preset, any other as Any beat;
    /// `clampFallbackVolume` keeps a fallback between 5 and 100 %, and copy options carry it.
    #[test]
    fn divisor_presets_and_the_fallback_sound_follow_the_js() {
        assert_eq!((divisor_preset(&[]), divisor_preset(&[2, 4]), divisor_preset(&[4, 2]), divisor_preset(&[2, 4, 3, 8, 6, 16, 12])), ("Any beat", "1/2 & 1/4", "Any beat", "Off-beat (not 1/1)"));
        assert_eq!((clamp_fallback_volume(0), clamp_fallback_volume(80), clamp_fallback_volume(120)), (5, 80, 100));
        let fallback = FallbackSound { set: SampleSet::Soft, sound: Hitsound::Normal, volume: 2 };
        let copy = copy_options(&Choices { fallback_sound: Some(fallback), ..Choices::default() });
        assert_eq!(copy.fallback_sound.map(|f| (f.set, f.volume)), Some((SampleSet::Soft, 5)));
        assert_eq!(copy_options(&Choices::default()).fallback_sound, None);
    }

    /// The window's defaults are `defaultChoices` (lib/export.js), and Preview asks with the old Copy
    /// dialog's options plus the window's (`copyOptions`, `previewRequest`).
    #[test]
    fn preview_asks_with_the_js_options() {
        let c = Choices::default();
        assert_eq!((c.match_within, c.copy_volumes, c.later_wins, c.base, c.mix_format, c.write_mode, c.single_format, c.addition_only_normal, c.tick_policy), (5.0, true, false, false, MixFormat::Wav16, ExportWriteMode::Direct, SingleSampleFormat::Source, AdditionOnlyNormal::Difficulty, TickPolicy::Ignore));
        assert!(c.allow_schema_growth && c.auto_cleanup_stale && !c.take_over_samples && c.apply_volume_envelope && !c.auto_fix_staged_mixes);
        let copy = copy_options(&Choices { match_within: 12.0, later_wins: true, copy_volumes: false, ..Choices::default() });
        assert_eq!((copy.leniency, copy.collision_policy, copy.copy_volumes, copy.start_index, copy.copy_body_hitsounds), (12.0, CopyCollisionPolicy::LaterWins, false, 100, true));
        let targets = [PathBuf::from("a/Song [Easy].osu"), PathBuf::from("a/Song [Hard].osu")];
        let asked = options(&Choices { left_out: vec!["Song [Easy].osu".into()], write_mode: ExportWriteMode::Direct, hitsound_only_dir: Some(PathBuf::from("x")), ..Choices::default() }, &targets);
        assert_eq!(asked.targets, [PathBuf::from("a/Song [Hard].osu")]);
        assert_eq!(asked.hitsound_only_dir, None, "a folder only counts in hitsound-only mode");
        assert!(match_within_valid(0.0) && match_within_valid(1000.0) && !match_within_valid(-1.0) && !match_within_valid(f64::NAN));
    }
}
