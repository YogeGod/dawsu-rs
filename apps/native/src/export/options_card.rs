//! The Export window's source and options card (Tauri `ExportOptionsForm`): matching options,
//! mix format and destination, slider-end muting, the fallback sound and the advanced output
//! options.

use super::{Choices, DIVISOR_PRESETS, divisor_preset, truncated_pill, write_feedback::write_mode_label};
use dawsu_application::{AdditionOnlyNormal, ExportWriteMode, MixFormat, SingleSampleFormat, TickPolicy};
use dawsu_foundation::{Hitsound, SampleSet};
use dawsu_hitsounding::copy::FallbackSound;
use eframe::egui::{self, Color32, RichText, Stroke, vec2};

fn mix_format_label(format: MixFormat) -> &'static str {
    match format {
        MixFormat::Wav16 => "16-bit WAV",
        MixFormat::Wav32f => "32-bit float WAV",
        MixFormat::OggVorbis => "OGG Vorbis",
    }
}

fn single_format_label(format: SingleSampleFormat) -> &'static str {
    match format {
        SingleSampleFormat::Source => "Keep as they are",
        SingleSampleFormat::MatchMixFormat => "Match the mix format",
    }
}

fn addition_only_label(policy: AdditionOnlyNormal) -> &'static str {
    match policy {
        AdditionOnlyNormal::Difficulty => "The difficulty's",
        AdditionOnlyNormal::AdditionsSet => "The additions' set",
        AdditionOnlyNormal::SkinNormal => "Skin normal",
        AdditionOnlyNormal::SkinSoft => "Skin soft",
        AdditionOnlyNormal::SkinDrum => "Skin drum",
        AdditionOnlyNormal::Silent => "Silent",
    }
}

fn tick_policy_label(policy: TickPolicy) -> &'static str {
    match policy {
        TickPolicy::Ignore => "Ignore unmatched ticks",
        TickPolicy::Render => "Render them as slider ticks",
    }
}

/// Read-only metadata passed to [`draw_options_card`] alongside mutable [`Choices`].
#[derive(Clone, Copy)]
pub(super) struct OptionsCardInputs<'a> {
    pub source_name: &'a str,
    pub lanes: usize,
    /// The lanes the timeline shows (the status bar's count); `lanes` also counts hidden ones.
    pub shown_lanes: usize,
    pub moments: usize,
    pub mute_candidates: Option<usize>,
    pub col_w: f32,
    pub folder: &'a str,
    /// The Silent hitnormals switch beside Save.
    pub silent_hitnormals: bool,
}

/// The source's counts, one word each (build 3 finding 54): "10 moments · 17 lanes (4 shown)".
pub(super) fn source_counts(moments: usize, lanes: usize, shown_lanes: usize) -> String {
    format!("{moments} {} · {lanes} {} ({shown_lanes} shown)", if moments == 1 { "moment" } else { "moments" }, if lanes == 1 { "lane" } else { "lanes" })
}

pub(super) fn draw_options_card(ui: &mut egui::Ui, c: &mut Choices, inputs: OptionsCardInputs<'_>) {
    let OptionsCardInputs { source_name, lanes, shown_lanes, moments, mute_candidates, col_w, folder, silent_hitnormals } = inputs;
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(90, 200, 250, 15))
        .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(90, 200, 250, 72)))
        .corner_radius(crate::theme::RADIUS_PANEL)
        .inner_margin(12)
        .show(ui, |ui| {
            let inner = (col_w - 24.0).max(160.0);
            ui.set_width(inner);
            ui.set_max_width(inner);
            ui.spacing_mut().item_spacing.y = 8.0;

            ui.horizontal_wrapped(|ui| {
                truncated_pill(ui, source_name, (inner - 260.0).max(120.0), p.selected, Stroke::NONE, p.text, source_name);
                ui.label(RichText::new("Source").size(12.0).color(p.muted));
                // The column sets no item gap, so keep "Source" and the counts apart here.
                ui.add_space(6.0);
                ui.label(RichText::new(source_counts(moments, lanes, shown_lanes)).size(11.5).color(p.muted));
            });

            // Matching options (flat inside horizontal_wrapped so nothing ever overruns the column).
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                ui.label(crate::hs_labels::MATCH_WITHIN);
                ui.add(egui::DragValue::new(&mut c.match_within).range(0.0..=1000.0).speed(0.5));
                ui.checkbox(&mut c.copy_volumes, crate::hs_labels::COPY_VOLUMES);
                ui.checkbox(&mut c.later_wins, crate::hs_labels::LATER_WINS)
                    .on_hover_text("Off: combine all source hits in the match window. On: the later moment replaces earlier ones.");
                ui.checkbox(&mut c.auto_fix_staged_mixes, "Auto-fix samples").on_hover_text(
                    "Mixes dawsu! makes always lose their leading silence, are padded to 25 ms and never clip. \
                         On: a hit with one sound gets the same fix instead of a copy of that sound's file.",
                );
            });

            // Format & destination row.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                egui::ComboBox::from_id_salt("export-mix-format").width(120.0).selected_text(mix_format_label(c.mix_format)).show_ui(ui, |ui| {
                    for format in [MixFormat::Wav16, MixFormat::Wav32f, MixFormat::OggVorbis] {
                        ui.selectable_value(&mut c.mix_format, format, mix_format_label(format));
                    }
                });
                egui::ComboBox::from_id_salt("export-write-mode").width(142.0).selected_text(write_mode_label(c.write_mode)).show_ui(ui, |ui| {
                    ui.selectable_value(&mut c.write_mode, ExportWriteMode::Direct, write_mode_label(ExportWriteMode::Direct));
                    ui.selectable_value(&mut c.write_mode, ExportWriteMode::HitsoundOnly, write_mode_label(ExportWriteMode::HitsoundOnly));
                });
                if c.write_mode == ExportWriteMode::HitsoundOnly {
                    let tip = c.hitsound_only_dir.as_ref().map_or_else(|| format!("Default: {folder}"), |d| crate::prompts::display_path(&d.to_string_lossy()));
                    let btn = if c.hitsound_only_dir.is_some() { "Change folder…" } else { "Choose folder…" };
                    if ui.small_button(btn).on_hover_text(tip).clicked()
                        && let Some(folder) = rfd::FileDialog::new().set_title("Hitsound-only folder").pick_folder()
                    {
                        c.hitsound_only_dir = Some(folder);
                    }
                }
            });

            // Slider-end mute & fallback sound row.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                ui.checkbox(&mut c.slider_end_mute.enabled, crate::hs_labels::EXPORT_MUTE_UNMATCHED)
                    .on_hover_text("Set unmatched slider ends to 5% volume. Ends with a matched hitsound are never muted.");
                if let Some(n) = mute_candidates {
                    let badge = match n {
                        0 => "0 unaccented tails".to_string(),
                        1 => "Affects 1 unaccented tail".to_string(),
                        n => format!("Affects {n} unaccented tails"),
                    };
                    let colour = if n > 0 && c.slider_end_mute.enabled { p.accent_text_on(p.panel) } else { p.muted };
                    ui.label(RichText::new(badge).size(11.0).color(colour));
                }
                ui.label(RichText::new("Fallback").color(p.secondary));
                let sets = [(None, "Off"), (Some(SampleSet::Normal), "Normal"), (Some(SampleSet::Soft), "Soft"), (Some(SampleSet::Drum), "Drum")];
                let now = c.fallback_sound.as_ref().map(|f| f.set);
                let shown = sets.iter().find(|(s, _)| *s == now).map_or("Off", |(_, n)| *n);
                egui::ComboBox::from_id_salt("export-fallback-set")
                    .width(78.0)
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for (set, name) in sets {
                            if ui.selectable_label(set == now, name).clicked() {
                                let volume = c.fallback_sound.as_ref().map_or(80, |f| f.volume);
                                c.fallback_sound = set.map(|set| FallbackSound { set, sound: Hitsound::Normal, volume });
                            }
                        }
                    })
                    .response
                    .on_hover_text("Optional hitsound for target objects that did not match any source hit");
                if let Some(fallback) = c.fallback_sound.as_mut() {
                    ui.add(egui::DragValue::new(&mut fallback.volume).range(5..=100).suffix(" %"));
                }
            });

            if c.slider_end_mute.enabled {
                egui::CollapsingHeader::new(RichText::new("Divisors & min length…").size(11.5).color(p.secondary))
                    .id_salt("export-mute-details")
                    .default_open(false)
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .fill(p.panel)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(crate::theme::RADIUS_PANEL)
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                let sub_w = (inner - 24.0).max(140.0);
                                ui.set_width(sub_w);
                                ui.set_max_width(sub_w);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                    ui.label("Min length");
                                    ui.add(egui::DragValue::new(&mut c.slider_end_mute.min_beats).range(0.0..=64.0).speed(0.05).suffix(" beats"));
                                    egui::ComboBox::from_id_salt("export-mute-snap")
                                        .width(136.0)
                                        .selected_text(divisor_preset(&c.slider_end_mute.divisors))
                                        .show_ui(ui, |ui| {
                                            for (name, divisors) in DIVISOR_PRESETS {
                                                if ui.selectable_label(divisor_preset(&c.slider_end_mute.divisors) == name, name).clicked() {
                                                    c.slider_end_mute.divisors = divisors.to_vec();
                                                }
                                            }
                                        });
                                    ui.checkbox(&mut c.slider_end_mute.mute_spinner_ends, "Spinner ends");
                                    ui.checkbox(&mut c.slider_end_mute.only_unhit, "Only unmatched ends");
                                    ui.label(RichText::new("5% volume · keeps hitsounded ends").small().color(p.muted));
                                });
                            });
                    });
            }

            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Hits without a hitnormal").small().color(p.secondary))
                    .on_hover_text("With Silent hitnormals on (the arrow beside Save), custom whistles, finishes and claps get a blank hitnormal. Skin-only hits keep the difficulty’s sound.");
                let shown = match c.addition_only_normal {
                    _ if silent_hitnormals => AdditionOnlyNormal::Silent,
                    AdditionOnlyNormal::Silent => AdditionOnlyNormal::Difficulty,
                    chosen => chosen,
                };
                ui.add_enabled_ui(!silent_hitnormals, |ui| {
                    egui::ComboBox::from_id_salt("export-addition-only").width(164.0).selected_text(addition_only_label(shown)).show_ui(ui, |ui| {
                        for policy in [
                            AdditionOnlyNormal::Difficulty,
                            AdditionOnlyNormal::AdditionsSet,
                            AdditionOnlyNormal::SkinNormal,
                            AdditionOnlyNormal::SkinSoft,
                            AdditionOnlyNormal::SkinDrum,
                        ] {
                            if ui.selectable_label(shown == policy, addition_only_label(policy)).clicked() {
                                c.addition_only_normal = policy;
                            }
                        }
                    });
                })
                .response
                .on_disabled_hover_text("Silent hitnormals is on. Switch it off with the arrow beside Save to choose another sound.");
            });

            egui::CollapsingHeader::new(RichText::new("Advanced output options").size(12.0).color(p.secondary)).id_salt("export-advanced-opts").show(
                ui,
                |ui| {
                    ui.set_max_width((inner - 12.0).max(140.0));
                    egui::Grid::new("export-adv-grid").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                        ui.label(RichText::new("Single samples").small().color(p.secondary));
                        egui::ComboBox::from_id_salt("export-single-fmt").width(164.0).selected_text(single_format_label(c.single_format)).show_ui(ui, |ui| {
                            ui.selectable_value(&mut c.single_format, SingleSampleFormat::Source, single_format_label(SingleSampleFormat::Source));
                            ui.selectable_value(
                                &mut c.single_format,
                                SingleSampleFormat::MatchMixFormat,
                                single_format_label(SingleSampleFormat::MatchMixFormat),
                            );
                        });
                        ui.end_row();
                        ui.label(RichText::new("Slider ticks").small().color(p.secondary));
                        egui::ComboBox::from_id_salt("export-tick-policy").width(164.0).selected_text(tick_policy_label(c.tick_policy)).show_ui(ui, |ui| {
                            ui.selectable_value(&mut c.tick_policy, TickPolicy::Ignore, tick_policy_label(TickPolicy::Ignore));
                            ui.selectable_value(&mut c.tick_policy, TickPolicy::Render, tick_policy_label(TickPolicy::Render));
                        });
                        ui.end_row();
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(12.0, 4.0);
                        ui.checkbox(&mut c.allow_schema_growth, "Allow new custom indexes");
                        ui.checkbox(&mut c.auto_cleanup_stale, "Archive stale dawsu! mixes");
                        ui.checkbox(&mut c.take_over_samples, "Archive unused mapper samples (backed up)");
                        ui.checkbox(&mut c.apply_volume_envelope, "Apply volume envelope");
                    });
                },
            );
        });
}
