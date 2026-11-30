//! The Export window (MAP.md W4-1, Tauri `ExportWindow` and `lib/export.js`): the difficulties to
//! write into, the copy and output options, a preview of what each difficulty gets, then Export.
//! Every step is the backend's own call (`request_export_preview`, `export_status`, `run_export`,
//! `listen_export_target`), the ones the Tauri export commands make.

use dawsu_application::{AdditionOnlyNormal, Application, ExportOptions, ExportWriteMode, MixFormat, SingleSampleFormat, TickPolicy, desktop_services::ExportCache};
use dawsu_hitsounding::copy::{CopyCollisionPolicy, CopyOptions, SliderEndMuteOptions};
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
    egui::Window::new(title).id(egui::Id::unique("export-window")).open(&mut open).default_width(720.0).default_height(560.0).show(ctx, |ui| {
        let Some(document) = app.document() else {
            ui.label("Open a difficulty to export it.");
            return;
        };
        let version = document.composer.history.version();
        let source = document.path.clone();
        let c = &mut export.choices;
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            ui.label(RichText::new("Write into").strong());
            if targets.is_empty() {
                ui.label(RichText::new("No other difficulty in this mapset.").weak());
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
            ui.label(RichText::new("Matching").strong());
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
                ui.checkbox(&mut c.slider_end_mute.mute_spinner_ends, "and spinner ends");
                ui.checkbox(&mut c.slider_end_mute.only_unhit, "only ends with no hitsound");
            }

            let ui = &mut cols[1];
            ui.label(RichText::new("Output").strong());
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
        ui.separator();

        // The preview: this window's own, of the map as it is now (`exportState`).
        let status = app.export_status();
        let mine = export.sent.as_ref().is_some_and(|(id, sent)| status.preview.is_some_and(|p| p.id == *id) && sent == c);
        let preview = status.preview.filter(|_| mine);
        let stale = preview.is_some_and(|p| status.stale || p.plan.version != version || p.plan.source != source);
        let count = options(c, &targets).targets.len() + usize::from(c.base);
        let can_export = preview.is_some() && !stale && count > 0 && !app.is_busy() && !status.writing && match_within_valid(c.match_within);
        ui.horizontal(|ui| {
            let previewing = status.running || status.waiting;
            if ui.add_enabled(!previewing && count > 0 && match_within_valid(c.match_within), egui::Button::new("Preview")).clicked() {
                ask_preview = true;
            }
            if let Some((done, total)) = status.progress.filter(|_| previewing) {
                ui.label(format!("Previewing {done}/{total}…"));
            }
            let label = format!("Export {count} {}", if count == 1 { "difficulty" } else { "difficulties" });
            if ui.add_enabled(can_export, egui::Button::new(RichText::new(label).strong())).on_disabled_hover_text("Preview first; Export writes what the preview shows").clicked() {
                ask_export = preview.map(|p| p.id);
            }
            if export.listening && ui.button("Stop listening").clicked() {
                listen = Some(PathBuf::new());
            }
        });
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
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                ui.label(RichText::new(&preview.plan.label).strong());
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
    });
    export.open = open;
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

#[cfg(test)]
mod tests {
    use super::*;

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
