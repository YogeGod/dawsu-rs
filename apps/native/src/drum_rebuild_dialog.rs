//! Interactive "Rebuild from instrument" checklist modal for `dawsu-native`.
//!
//! Lets the user inspect the live-detected (or fallback preset) kit pieces and MIDI notes,
//! toggle whole kit pieces or individual articulations, split a note into sounds by velocity
//! ([`crate::drum_velocity_bar`]), filter chokes / misc. snare hits,
//! edit the preset name, and choose whether to save/upsert into `DrumMapLibrary`.

use crate::drums::format_midi_note_label;
use dawsu_application::{
    Application,
    drum_view::{DrumView, RebuildChanges, RebuildKitItem, RebuildKitPreview, RebuildKitSource, RebuildMode, VelocityZone},
};
use dawsu_hitsounding::{colors::drum_kind_color, drums::DrumKind};
use eframe::egui::{self, CornerRadius, RichText, Stroke};
use std::collections::HashSet;

#[derive(Default)]
pub struct RebuildDialogState {
    active: Option<ActiveRebuildDialog>,
}

struct ActiveRebuildDialog {
    generation: u64,
    instrument: Option<String>,
    preset_state: Option<String>,
    notes: Vec<(u8, String)>,
    preview: RebuildKitPreview,
    preset_name: String,
    save_to_library: bool,
    remember: bool,
    expanded_groups: HashSet<usize>,
    mode: RebuildMode,
    changes: RebuildChanges,
    selection: Vec<usize>,
    confirmed: bool,
    history: u64,
    list: KitList,
}

/// Which sounds of the kit the checklist shows. It never changes what is ticked.
#[derive(Default)]
struct KitList {
    search: String,
    show: KitShow,
    /// MIDI notes with hits in the open difficulty.
    used: HashSet<u8>,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum KitShow {
    #[default]
    All,
    Core,
    Used,
}

/// The pieces a basic kit has, as words in a kit piece's name.
const CORE_KIT: [&str; 6] = ["kick", "snare", "hat", "tom", "crash", "ride"];

impl KitList {
    /// The search box and the three filter buttons.
    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            crate::list_filter::field(ui, None, &mut self.search, "Search kit sounds", 190.0);
            let choices = [
                (KitShow::All, "All sounds", "Show the whole kit"),
                (KitShow::Core, "Core kit", "Show kicks, snares, hats, toms, crashes and rides"),
                (KitShow::Used, "Used in map", "Show the drums that have hits in this difficulty"),
            ];
            crate::controls::pick_value(ui, crate::controls::Pick::ROW, &mut self.show, &choices);
        });
    }

    fn searching(&self) -> bool {
        !self.search.trim().is_empty()
    }

    fn shows(&self, piece: &str, item: &RebuildKitItem) -> bool {
        let piece = piece.to_lowercase();
        let search = self.search.trim().to_lowercase();
        let found = search.is_empty() || piece.contains(&search) || item.display_name.to_lowercase().contains(&search);
        let found = found || item.zones.zones().iter().any(|zone| zone.name.to_lowercase().contains(&search));
        found
            && match self.show {
                KitShow::All => true,
                KitShow::Core => CORE_KIT.iter().any(|word| piece.contains(word)),
                KitShow::Used => self.used.contains(&item.midi_note),
            }
    }
}

/// The shades of a sound's parts, as their hits have them on the folded lane.
fn part_colors(group: &str, item: &RebuildKitItem) -> Vec<egui::Color32> {
    let kinds = [item.display_name.as_str(), group].map(DrumKind::from_name);
    let kind = kinds.into_iter().find(|kind| *kind != DrumKind::Other).unwrap_or(DrumKind::Other);
    let shade = |zone: &VelocityZone| crate::timeline::drum_rows::shade(drum_kind_color(kind), 0, Some(zone.velocity));
    item.zones.zones().iter().map(|zone| crate::colour::colour32(&shade(zone), 255)).collect()
}

/// The ticked sound `item`, opened: its velocity bar and the button that splits it.
fn velocity_row(ui: &mut egui::Ui, app: &Application, group: &str, item: &mut RebuildKitItem) {
    let vst = app.drum_vst().filter(|v| v.is_enabled());
    let note = item.midi_note;
    let play = |velocity: u8| {
        if let Some(vst) = vst {
            vst.preview(note, velocity);
        }
    };
    ui.horizontal(|ui| {
        ui.add_space(36.0);
        ui.push_id(("velocities", item.id, note), |ui| {
            let colors = part_colors(group, item);
            crate::drum_velocity_bar::show(ui, &mut item.zones, &colors, vst.is_some().then_some(&play as &dyn Fn(u8)));
        });
    });
}

fn split_button(ui: &mut egui::Ui, group: &str, item: &mut RebuildKitItem) {
    let can = item.included && item.zones.can_split();
    let split = crate::controls::add_enabled(ui, can, egui::Button::new(RichText::new("+ Split").size(11.0)).min_size(egui::vec2(0.0, 24.0)));
    split.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can, format!("Split {}", item.display_name)));
    let why = if item.included { "This note has no room for another sound" } else { "Tick this sound first" };
    if split.on_hover_text("Make another sound from part of the velocities").on_disabled_hover_text(why).clicked() {
        item.split(group);
    }
}

/// Plays one kit sound on the loaded instrument, then its MIDI note at the row's right end.
fn note_and_play(ui: &mut egui::Ui, app: &Application, item: &RebuildKitItem, muted: egui::Color32) {
    let vst = app.drum_vst().filter(|v| v.is_enabled());
    let play = crate::controls::add_enabled(ui, vst.is_some(), egui::Button::new(RichText::new("▶").size(10.5)).min_size(egui::vec2(28.0, 24.0)));
    play.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, vst.is_some(), format!("Play {}", item.display_name)));
    if play.on_disabled_hover_text("Turn the drum instrument on to hear this").clicked()
        && let Some(vst) = vst
    {
        vst.preview(item.midi_note, item.zones.zones()[item.zones.at(100)].velocity);
    }
    ui.label(RichText::new(format_midi_note_label(Some(item.midi_note))).size(11.5).color(muted));
}

impl RebuildDialogState {
    pub fn is_open(&self) -> bool {
        self.active.is_some()
    }

    pub fn close(&mut self) {
        self.active = None;
    }

    /// Queries live VST3 note names / Cradle state (or preset fallback) and opens the checklist modal.
    pub fn open(&mut self, app: &mut Application, drums: &mut DrumView) {
        let Some(map) = app.document().map(|d| d.path.clone()) else {
            return;
        };
        let plugin_name = app.drum_vst().map(|v| v.plugin_name.clone());
        match drums.preview_rebuild_from_instrument(app, &map, plugin_name.as_deref(), true) {
            Ok(preview) => {
                let preset_name = preview.suggested_preset_name.clone();
                self.active = Some(ActiveRebuildDialog {
                    generation: app.document_generation(),
                    instrument: app.drum_vst_attached_id().map(str::to_owned),
                    preset_state: app.cached_drum_vst_state_b64().map(str::to_owned),
                    notes: app.cached_drum_vst_note_names().to_vec(),
                    preview,
                    preset_name,
                    save_to_library: false,
                    remember: false,
                    expanded_groups: HashSet::new(),
                    mode: RebuildMode::Merge,
                    changes: Default::default(),
                    selection: Vec::new(),
                    confirmed: false,
                    history: app.document().unwrap().composer.history.version(),
                    list: KitList { used: drums.notes_with_hits(app), ..Default::default() },
                });
            }
            Err(error) => app.set_error(Some(format!("Rebuild Drum Map: {error}"))),
        }
    }
}

/// Renders the Rebuild Checklist Modal on top of any other drum modals when open.
pub fn show(ctx: &egui::Context, app: &mut Application, drums: &mut DrumView, state: &mut RebuildDialogState) {
    let Some(mut dialog) = state.active.take() else {
        return;
    };
    let mut open = true;
    let mut commit = false;
    let mut reset = false;
    let mut needs_confirmation = false;

    let screen = ctx.content_rect();
    let width = 560.0f32.min((screen.width() - 32.0).max(360.0));
    let max_height = 700.0f32.min((screen.height() - 36.0).max(360.0));
    let scroll_h = (max_height - 373.0).clamp(120.0, 360.0);

    let mut spec = crate::chrome::ModalSpec::new("drum-rebuild-dialog", "Rebuild from Instrument", width);
    spec.max_height = max_height;

    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            let p = crate::theme::palette();

            // Detected source banner.
            let (source_text, source_color) = match dialog.preview.source {
                RebuildKitSource::Confirmed => (format!("Confirmed mapping · {}", dialog.preview.source_label), p.accent_text()),
                RebuildKitSource::PluginNotes => (format!("Detected live from {} (VST3 note names)", dialog.preview.source_label), p.accent_text()),
                RebuildKitSource::CradleState => (format!("Detected live from {}", dialog.preview.source_label), p.accent_text()),
                RebuildKitSource::Preset => {
                    (format!("Using {} preset fallback (instrument reported no live mappings)", dialog.preview.source_label), p.warning)
                }
            };
            ui.label(RichText::new(source_text).size(12.0).color(source_color));

            // Preset name + Save to Drum Maps presets checkbox + live upsert hint.
            ui.horizontal(|ui| {
                ui.label(RichText::new("Preset name").size(12.0).color(p.secondary));
                ui.add(egui::TextEdit::singleline(&mut dialog.preset_name).desired_width((ui.available_width() - 4.0).max(160.0)));
            });
            ui.horizontal_wrapped(|ui| {
                crate::chrome::switch_row(ui, &mut dialog.save_to_library, "Save to Drum Maps presets", true);
                if dialog.preview.source == RebuildKitSource::Confirmed {
                    reset = ui.button("Forget mapping").clicked();
                } else if drums.can_remember_instrument(app) {
                    crate::chrome::switch_row(ui, &mut dialog.remember, "Remember for this preset", true);
                }
                if dialog.save_to_library {
                    if let Some(existing) = drums.existing_custom_preset_name(app, &dialog.preset_name) {
                        ui.label(RichText::new(format!("Updates existing custom preset \"{existing}\" in place.")).size(11.5).color(p.warning));
                    } else if !dialog.preset_name.trim().is_empty() {
                        ui.label(RichText::new("Saves as a new custom preset in Drum Map Setup.").size(11.5).color(p.muted));
                    }
                }
            });

            ui.separator();

            let choices = [
                (RebuildMode::Merge, "Merge", "Keep matching rows and custom assignments. Add new sounds."),
                (RebuildMode::Append, "Append", "Keep every current row and add selected new sounds."),
                (RebuildMode::Replace, "Replace", "Remove unmatched empty rows. Rows with hits stay in place."),
            ];
            if crate::controls::pick_value(ui, crate::controls::Pick::ROW, &mut dialog.mode, &choices) {
                dialog.confirmed = false;
            }
            // Quick selection buttons + choke / misc. snare toggles.
            ui.horizontal_wrapped(|ui| {
                if ui.button("All").clicked() {
                    dialog.preview.set_all(true);
                }
                if ui.button("None").clicked() {
                    dialog.preview.set_all(false);
                }
                if ui.button("Defaults").clicked() {
                    dialog.preview.reset_defaults();
                }
                ui.separator();
                let has_chokes = dialog.preview.has_chokes();
                let mut inc_chokes = dialog.preview.all_chokes_included();
                if crate::chrome::switch_row(ui, &mut inc_chokes, "Include chokes", has_chokes)
                    .on_disabled_hover_text("This kit has no cymbal choke notes")
                    .changed()
                {
                    dialog.preview.set_chokes(inc_chokes);
                }
                let has_misc = dialog.preview.has_misc_snare();
                let mut inc_misc = dialog.preview.all_misc_snare_included();
                if crate::chrome::switch_row(ui, &mut inc_misc, "Include misc. snare", has_misc)
                    .on_disabled_hover_text("This kit has no extra snare articulations")
                    .changed()
                {
                    dialog.preview.set_misc_snare(inc_misc);
                }
            });

            let selected_hits = dialog.preview.selected_count();
            let total_hits = dialog.preview.total_count();
            let selected_groups = dialog.preview.selected_group_count();
            let total_groups = dialog.preview.groups.len();
            ui.label(
                RichText::new(format!("{selected_hits} of {total_hits} hits selected across {selected_groups} of {total_groups} kit pieces"))
                    .size(11.5)
                    .color(p.muted),
            );

            dialog.list.controls(ui);
            let list = &dialog.list;
            // Scrollable checklist of kit-piece groups.
            egui::Frame::new()
                .fill(p.canvas)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL))
                .inner_margin(6)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("drum-rebuild-checklist").max_height(scroll_h).auto_shrink([false, false]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        let mut hidden = true;
                        for (g_idx, group) in dialog.preview.groups.iter_mut().enumerate() {
                            if !group.items.iter().any(|item| list.shows(&group.name, item)) {
                                continue;
                            }
                            hidden = false;
                            let total = group.items.len();
                            let selected = group.items.iter().filter(|i| i.included).count();
                            let partial = selected > 0 && selected < total;
                            let mut group_checked = selected > 0;
                            let expanded = (list.searching() && total > 1) || dialog.expanded_groups.contains(&g_idx);

                            ui.horizontal(|ui| {
                                if total > 1 || selected > 0 {
                                    let way = if expanded { crate::controls::Way::Down } else { crate::controls::Way::Right };
                                    let toggle_label = format!("{} {}", if expanded { "Collapse" } else { "Expand" }, group.name);
                                    let resp =
                                        ui.add(egui::Button::new(crate::controls::arrow(way, p.secondary)).frame(false).min_size(egui::vec2(24.0, 24.0)));
                                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &toggle_label));
                                    if resp.on_hover_text(toggle_label).clicked() {
                                        if expanded {
                                            dialog.expanded_groups.remove(&g_idx);
                                        } else {
                                            dialog.expanded_groups.insert(g_idx);
                                        }
                                    }
                                } else {
                                    ui.add_space(24.0 + ui.spacing().item_spacing.x);
                                }

                                let cb = ui.add(egui::Checkbox::new(&mut group_checked, RichText::new(&group.name).strong().size(12.0)).indeterminate(partial));
                                if cb.changed() {
                                    if selected > 0 {
                                        for item in &mut group.items {
                                            item.included = false;
                                        }
                                    } else {
                                        let has_default = group.items.iter().any(|i| i.default_included);
                                        for item in &mut group.items {
                                            item.included = !has_default || item.default_included;
                                        }
                                    }
                                }

                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let sounds = group.sound_count();
                                    if total == 1 && !expanded && sounds < 2 {
                                        note_and_play(ui, app, &group.items[0], p.muted);
                                    } else {
                                        let badge_color = if selected > 0 { p.accent_text_on(p.control) } else { p.muted };
                                        egui::Frame::new()
                                            .fill(p.control)
                                            .stroke(Stroke::new(1.0, p.border))
                                            .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                                            .inner_margin(egui::Margin::symmetric(6, 1))
                                            .show(ui, |ui| {
                                                let text = format!("{sounds} {}", if sounds == 1 { "sound" } else { "sounds" });
                                                let hint = format!("{selected} of {total} ticked. Each sound is an osu! sample of its own.");
                                                ui.label(RichText::new(text).size(11.0).color(badge_color)).on_hover_text(hint);
                                            });
                                    }
                                    if sounds > 1 {
                                        let tip = "Shows these sounds on one Drums lane. Click its arrow to see a lane for each.";
                                        let text = ui.add(egui::Label::new(RichText::new("One lane that unfolds").size(11.5)).sense(egui::Sense::click()));
                                        let one_lane = crate::chrome::switch(ui, group.one_lane);
                                        let label = format!("One lane that unfolds: {}", group.name);
                                        one_lane.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, group.one_lane, &label));
                                        if text.on_hover_text(tip).clicked() | one_lane.on_hover_text(tip).clicked() {
                                            group.one_lane = !group.one_lane;
                                        }
                                    }
                                });
                            });

                            if (total > 1 || selected > 0) && expanded {
                                let name = &group.name;
                                for item in group.items.iter_mut().filter(|item| list.shows(name, item)) {
                                    ui.horizontal(|ui| {
                                        ui.add_space(36.0);
                                        // A piece with one sound has its checkbox above.
                                        if total > 1 {
                                            ui.checkbox(&mut item.included, &item.display_name);
                                        }
                                        if item.is_choke {
                                            ui.label(RichText::new("choke").size(10.5).color(p.muted));
                                        } else if item.is_misc_snare {
                                            ui.label(RichText::new("misc").size(10.5).color(p.muted));
                                        } else if item.is_flex {
                                            ui.label(RichText::new("flex").size(10.5).color(p.muted));
                                        }
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            note_and_play(ui, app, item, p.muted);
                                            split_button(ui, name, item);
                                        });
                                    });
                                    if item.included {
                                        velocity_row(ui, app, name, item);
                                    }
                                }
                            }
                        }
                        if hidden {
                            ui.label(RichText::new("No kit sound matches.").color(p.muted));
                        }
                    });
                });
            // Moving an edge changes no counts, so the map is not read again for every pixel.
            let parts = |item: &RebuildKitItem| if item.included { item.zones.zones().len() } else { 0 };
            let selection: Vec<_> = dialog.preview.groups.iter().flat_map(|group| &group.items).map(parts).collect();
            if selection != dialog.selection {
                dialog.changes = drums.review_rebuild(app, &dialog.preview);
                dialog.selection = selection;
                dialog.confirmed = false;
            }
            let changes = &dialog.changes;
            let summary = format!(
                "{} new · {} matched · {} unmatched · {} ambiguous",
                changes.added.len(),
                changes.matched.len(),
                changes.missing.len() + changes.occupied.len(),
                changes.ambiguous.len()
            );
            ui.label(summary).on_hover_ui(|ui| {
                for (title, names) in [
                    ("New", &changes.added),
                    ("Matched", &changes.matched),
                    ("Unmatched", &changes.missing),
                    ("Kept with hits", &changes.occupied),
                    ("Shared MIDI notes", &changes.ambiguous),
                ] {
                    if !names.is_empty() {
                        ui.strong(title);
                        ui.label(names.join(", "));
                    }
                }
            });
            needs_confirmation = dialog.mode == RebuildMode::Replace
                || !changes.ambiguous.is_empty()
                || (dialog.preview.source == RebuildKitSource::Preset && dialog.preview.source_label == "General MIDI");
            if needs_confirmation {
                let text = if dialog.mode == RebuildMode::Replace {
                    "Remove unmatched empty rows and keep rows with hits"
                } else if !changes.ambiguous.is_empty() {
                    "I checked the rows that share a MIDI note"
                } else {
                    "Use General MIDI as a starting map"
                };
                crate::chrome::switch_row(ui, &mut dialog.confirmed, text, true);
            }
        });

        let selected_count = dialog.preview.selected_count();
        let mut close_now = false;
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::primary_button(ui, "Rebuild drum map", selected_count > 0 && (!needs_confirmation || dialog.confirmed)).clicked() {
                    commit = true;
                    close_now = true;
                }
                if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                    close_now = true;
                }
            });
        });
        if close_now {
            m.close();
        }
    });

    if commit || reset {
        if app.document_generation() != dialog.generation
            || app.document().is_none_or(|d| d.composer.history.version() != dialog.history)
            || app.drum_vst_attached_id() != dialog.instrument.as_deref()
            || app.cached_drum_vst_state_b64() != dialog.preset_state.as_deref()
            || app.cached_drum_vst_note_names() != dialog.notes
        {
            app.set_error(Some("The difficulty or instrument changed. Reopen Rebuild to review the current kit.".into()));
            return;
        }
        if reset {
            match drums.reset_instrument_mapping(app) {
                Ok(()) => state.open(app, drums),
                Err(error) => app.set_error(Some(error)),
            }
            return;
        }
        if let Some(map) = app.document().map(|d| d.path.clone()) {
            match drums.rebuild_with_mode(app, &map, &dialog.preview, &dialog.preset_name, dialog.save_to_library, Some(true), dialog.mode) {
                Ok(summary) => {
                    if dialog.remember
                        && let Err(error) = drums.remember_instrument_mapping(app)
                    {
                        app.set_error(Some(format!("Kit rebuilt. Could not remember mapping. {error}")));
                    }
                    crate::toasts::show(crate::toasts::Input {
                        tone: "success",
                        title: format!("Rebuilt {} drum map", summary.kit_name),
                        body: format!("{} kit pieces mapped to MIDI.", summary.row_count),
                        ..Default::default()
                    });
                }
                Err(error) => app.set_error(Some(format!("Rebuild Drum Map: {error}"))),
            }
        }
        return;
    }

    if open {
        state.active = Some(dialog);
    }
}
