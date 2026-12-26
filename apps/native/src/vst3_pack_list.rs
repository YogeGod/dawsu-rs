//! Left side of the hitsound pack maker: the kit's sounds with multi-selection and group edits.

use super::PackDialog;
use crate::drum_setup::drum_setup_slots::{lane_slot_stem, osu_slot_grid};
use dawsu_application::bounce_plan::vst3_pack::{GAIN_DB_MAX, GAIN_DB_MIN, PackRow, clamp_gain_db};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::drums::DrumKind;
use eframe::egui::{self, Color32, RichText, Sense, Stroke, pos2, vec2};

const SETS: [(SampleSet, &str); 3] = [(SampleSet::Normal, "Normal"), (SampleSet::Soft, "Soft"), (SampleSet::Drum, "Drum")];
const ROW_H: f32 = 32.0;
const PLAY_W: f32 = 30.0;
const CHECK_W: f32 = 28.0;
const ARROW_W: f32 = 18.0;
pub(super) const GHOST_VELOCITY: u8 = 40;
/// Below this list width the columns tighten, so names stay readable.
const ROOMY_W: f32 = 460.0;

/// A row's columns: checkbox, name, file, velocity, gain, play.
fn columns(rect: egui::Rect) -> [egui::Rect; 6] {
    let mut right = rect.right() - 6.0;
    let mut take = |w: f32| {
        let r = egui::Rect::from_min_max(pos2(right - w, rect.top() + 4.0), pos2(right, rect.bottom() - 4.0));
        right -= w + 6.0;
        r
    };
    let [gain_w, vel_w, file_w] = if rect.width() >= ROOMY_W { [62.0, 40.0, 146.0] } else { [54.0, 34.0, 120.0] };
    let (play, gain, vel, file) = (take(PLAY_W), take(gain_w), take(vel_w), take(file_w));
    let check = egui::Rect::from_min_max(pos2(rect.left() + 8.0, rect.top()), pos2(rect.left() + CHECK_W, rect.bottom()));
    let name = egui::Rect::from_min_max(pos2(check.right(), rect.top()), pos2(right, rect.bottom()));
    [check, name, file, vel, gain, play]
}

pub(super) fn selection_bar(ui: &mut egui::Ui, dialog: &mut PackDialog) {
    let p = crate::theme::palette();
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_space(8.0);
        let mut all = !dialog.rows.is_empty() && dialog.selected.len() == dialog.rows.len();
        if ui.checkbox(&mut all, "Select all").on_hover_text("Ctrl+A. Ctrl+click adds a sound, Shift+click selects a range.").changed() {
            dialog.select_all(all);
        }
        let count = dialog.selected.len();
        ui.label(RichText::new(format!("{count} selected")).color(if count > 1 { p.accent_text() } else { p.muted }));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(4.0);
            ui.menu_button("Selection…", |ui| {
                ui.set_min_width(190.0);
                ui.label(RichText::new("Sample set").size(11.0).color(p.muted));
                for (set, label) in SETS {
                    if ui.button(label).clicked() {
                        dialog.set_sample_set(set);
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("One file each").on_hover_text("Move sounds that share a file to free files, from index 2 up").clicked() {
                    dialog.separate_files();
                    ui.close();
                }
                if ui.button("Add take").on_hover_text("Copy each sound to a free file, for example for another velocity").clicked() {
                    dialog.add_take();
                    ui.close();
                }
                if ui.button("Skip").on_hover_text("Leave these sounds out of the pack").clicked() {
                    dialog.skip_selected();
                    ui.close();
                }
            });
        });
    });
}

/// The sounds. Returns the row whose play button was clicked.
pub(super) fn show(ui: &mut egui::Ui, dialog: &mut PackDialog, can_play: bool, rendering: Option<&str>) -> Option<usize> {
    let p = crate::theme::palette();
    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let cols = columns(head);
    for (rect, text) in cols[1..5].iter().zip(["Sound", "osu! file", "Vel", "Gain"]) {
        let indent = if text == "Sound" { ARROW_W } else { 0.0 };
        ui.painter().text(rect.left_center() + vec2(indent, 0.0), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(11.0), p.muted);
    }
    ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, p.border));

    let mut change = None;
    let height = ui.available_height() - 6.0;
    egui::ScrollArea::vertical().id_salt("vst3-pack-rows-scroll").max_height(height).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut drum = 0;
        for i in 0..dialog.rows.len() {
            drum += usize::from(!dialog.rows[i].extra && i > 0);
            let open = dialog.expanded.contains(&drum);
            if dialog.rows[i].extra && !open {
                continue;
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
            if ui.is_rect_visible(rect) {
                row(ui, dialog, i, rect, can_play, rendering, &mut change);
            }
            if dialog.scroll_to == Some(i) {
                ui.scroll_to_rect(rect, None);
                dialog.scroll_to = None;
            }
            if open && dialog.rows.get(i + 1).is_none_or(|next| !next.extra) {
                change = change.take().or(add_lane_row(ui, dialog, i));
            }
        }
    });
    match change {
        Some(Change::Add(drum, row)) => dialog.add_lane(row, drum),
        Some(Change::Remove(i)) => dialog.remove_lane(i),
        Some(Change::Play(i)) => return Some(i),
        None => {}
    }
    None
}

/// What a click asks for once the list is drawn.
enum Change {
    Play(usize),
    Add(usize, PackRow),
    Remove(usize),
}

/// The line under an open drum: a softer hit of it, or another articulation of the same drum.
fn add_lane_row(ui: &mut egui::Ui, dialog: &PackDialog, last: usize) -> Option<Change> {
    let base = dialog.drum_of(last);
    let drum = &dialog.rows[base];
    let mut change = None;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), ROW_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(ROW_H);
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_space(CHECK_W + 2.0 * ARROW_W);
        ui.label(RichText::new("Add").size(11.5).color(crate::theme::palette().muted));
        if ui.button("Ghost note").on_hover_text(format!("A softer {} in a file of its own", drum.name)).clicked() {
            change = Some(Change::Add(base, PackRow { name: format!("{} ghost", drum.name), velocity: GHOST_VELOCITY, ..drum.clone() }));
        }
        let others = dialog.articulations(base);
        if others.is_empty() {
            return;
        }
        ui.menu_button("Articulation…", |ui| {
            ui.set_min_width(180.0);
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (name, note) in others {
                    if ui.button(&name).on_hover_text(format!("MIDI note {note}")).clicked() {
                        change = Some(Change::Add(base, PackRow { name, note: Some(note), ..drum.clone() }));
                        ui.close();
                    }
                }
            });
        })
        .response
        .on_hover_text("Other ways to play this drum in the loaded kit");
    });
    change
}

fn row(ui: &mut egui::Ui, dialog: &mut PackDialog, i: usize, rect: egui::Rect, can_play: bool, rendering: Option<&str>, change: &mut Option<Change>) {
    let p = crate::theme::palette();
    let [check, mut name_rect, file_rect, vel_rect, gain_rect, play_rect] = columns(rect);
    let arrow = name_rect.with_max_x(name_rect.left() + ARROW_W);
    name_rect.min.x += if dialog.rows[i].extra { 2.0 * ARROW_W } else { ARROW_W };
    let selected = dialog.selected.contains(&i);
    let focused = dialog.selected_row == Some(i);
    let before = dialog.rows[i].clone();
    let file = dialog.file_of(i);
    let skipped = file.is_none();

    let back = ui.interact(rect, ui.scope_id().with(("pack-row", i)), Sense::click());
    let name_resp = ui.interact(name_rect, ui.scope_id().with(("pack-row-name", i)), Sense::click());
    name_resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &before.name));
    let fill = if selected {
        p.panel.lerp_to_gamma(p.accent, if focused { 0.24 } else { 0.14 })
    } else if back.hovered() || name_resp.hovered() {
        p.hover
    } else if i % 2 == 1 {
        p.alternate_row
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    if focused {
        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, p.accent);
    }
    if back.clicked() || name_resp.clicked() {
        dialog.click(i, ui.input(|input| input.modifiers));
    }

    let mut on = selected;
    let check = ui.put(check, egui::Checkbox::without_text(&mut on));
    check.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, selected, format!("Select {}", before.name)));
    if check.on_hover_text("Select for group edits").changed() {
        dialog.click(i, egui::Modifiers::COMMAND);
    }
    if before.extra {
        let at = egui::Rect::from_center_size(pos2(arrow.right() + ARROW_W / 2.0, rect.center().y), vec2(ARROW_W, 22.0));
        if small_icon(ui, at, "Close", format!("Remove {}", before.name)).on_hover_text("Remove this lane").clicked() {
            *change = Some(Change::Remove(i));
        }
    } else if before.note.is_some() {
        let open = dialog.expanded.contains(&dialog.ordinal(i));
        let (icon, verb) = if open { ("ChevronDown", "Hide") } else { ("ChevronRight", "Show") };
        if small_icon(ui, arrow, icon, format!("{verb} extra lanes of {}", before.name)).on_hover_text("Ghost notes and other articulations").clicked() {
            dialog.toggle_lanes(i);
        }
    }
    let edited = file.as_ref().is_some_and(|f| dialog.edits.contains_key(f));
    let ink = if skipped { p.disabled } else { p.text };
    let extras = dialog.rows[i + 1..].iter().take_while(|row| row.extra).count();
    let shown = if before.extra || extras == 0 { before.name.clone() } else { format!("{} (+{extras})", before.name) };
    let name = egui::Label::new(RichText::new(shown).size(12.5).color(ink)).truncate().selectable(false);
    let label_rect = name_rect.with_max_x(name_rect.right() - 12.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(label_rect).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| ui.add(name));
    if edited {
        let dot = pos2(name_rect.right() - 6.0, rect.center().y);
        ui.painter().circle_filled(dot, 3.0, p.accent);
        ui.interact(egui::Rect::from_center_size(dot, vec2(12.0, 12.0)), ui.scope_id().with(("pack-edited", i)), Sense::hover())
            .on_hover_text("Edited in the Sample Editor");
    }
    if before.note.is_none() {
        ui.painter().text(file_rect.left_center(), egui::Align2::LEFT_CENTER, "No note to play", egui::FontId::proportional(11.0), p.disabled);
        return;
    }

    let mut target = before.target.clone();
    ui.scope_builder(egui::UiBuilder::new().max_rect(file_rect), |ui| file_combo(ui, dialog, i, &mut target).labelled_by(name_resp.id));
    let group = if selected && dialog.selected.len() > 1 { " Changes every selected sound by the same amount." } else { "" };
    crate::controls::enabled_ui(ui, !skipped, |ui| {
        let row = &mut dialog.rows[i];
        ui.put(vel_rect, egui::DragValue::new(&mut row.velocity).range(1..=127))
            .labelled_by(name_resp.id)
            .on_hover_text(format!("The velocity this sound plays at.{group}"));
        ui.put(gain_rect, egui::DragValue::new(&mut row.gain_db).range(GAIN_DB_MIN..=GAIN_DB_MAX).speed(0.2).max_decimals(1).suffix(" dB"))
            .labelled_by(name_resp.id)
            .on_hover_text(format!("Volume before layering.{group}"));
    });
    dialog.finish_row_edit(i, &before, target);

    if file.is_some() && file.as_deref() == rendering {
        ui.put(play_rect, egui::Spinner::new().size(14.0));
        return;
    }
    let ready = !skipped && (can_play || file.as_deref().is_some_and(|f| dialog.preview_cache.has_any(f)));
    ui.scope_builder(egui::UiBuilder::new().max_rect(play_rect), |ui| {
        crate::controls::enabled_ui(ui, ready, |ui| {
            let resp = crate::chrome::icon_button(ui, "Play", vec2(PLAY_W - 4.0, 24.0), 13.0, Color32::TRANSPARENT, p.hover, false, p.text);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ready, format!("Play {}", before.name)));
            if resp.on_hover_text("Play with your edits (Space)").on_disabled_hover_text("Load a Drum VST3 instrument first").clicked() {
                *change = Some(Change::Play(i));
            }
        });
    });
}

fn small_icon(ui: &mut egui::Ui, rect: egui::Rect, icon: &str, label: String) -> egui::Response {
    let p = crate::theme::palette();
    let size = vec2(rect.width(), 22.0);
    let resp = ui
        .scope_builder(egui::UiBuilder::new().max_rect(egui::Rect::from_center_size(rect.center(), size)), |ui| {
            crate::chrome::icon_button(ui, icon, size, 12.0, Color32::TRANSPARENT, p.hover, false, p.secondary)
        })
        .inner;
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    resp
}

/// `drum-hitnormal2`: how the list names a pack file.
fn stem(file: &str) -> &str {
    file.trim_end_matches(".wav")
}

/// The osu! file, picked in the same slot grid as in Drum Map Setup.
fn file_combo(ui: &mut egui::Ui, dialog: &PackDialog, i: usize, target: &mut Option<SampleIdentity>) -> egui::Response {
    let file = dialog.file_of(i);
    let active = file.as_deref().map(stem);
    crate::controls::combo(("vst3-pack-sound", i))
        .selected_text(active.unwrap_or("Skip"))
        .width(ui.available_width())
        .truncate()
        .height(320.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            if ui.selectable_label(active.is_none(), "Skip").on_hover_text("Leave this sound out of the pack").clicked() {
                *target = None;
                ui.close();
            }
            ui.separator();
            let used = (0..dialog.rows.len()).filter(|&other| other != i).rev();
            let slot = |file: &str| lane_slot_stem(&format!("BeatmapFile|{file}"));
            let used = used.filter_map(|other| Some((slot(&dialog.file_of(other)?)?, dialog.rows[other].name.clone()))).collect();
            let active_slot = file.as_deref().and_then(slot);
            if let Some((set, sound, index)) = osu_slot_grid(ui, ("vst3-pack", i, active), active_slot.as_deref(), &used, 1, None) {
                *target = Some(SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) });
                ui.close();
            }
        })
        .response
}

impl PackDialog {
    /// A click on row `i`: alone, added with Ctrl, or a range with Shift.
    pub(super) fn click(&mut self, i: usize, modifiers: egui::Modifiers) {
        self.play_when_ready = false;
        if modifiers.shift {
            let from = self.selected_row.unwrap_or(i).min(self.rows.len().saturating_sub(1));
            if !modifiers.command {
                self.selected.clear();
            }
            // The first row stays in the editor, so the next Shift+click still starts there.
            let range: Vec<usize> = (from.min(i)..=from.max(i)).filter(|&row| self.is_visible(row)).collect();
            self.selected.extend(range);
            return;
        }
        if modifiers.command {
            if self.selected.len() > 1 && self.selected.remove(&i) {
                if self.selected_row == Some(i) {
                    self.selected_row = self.selected.first().copied();
                }
                return;
            }
        } else {
            self.selected.clear();
        }
        self.selected.insert(i);
        self.selected_row = Some(i);
    }

    pub(super) fn select_all(&mut self, on: bool) {
        if on {
            // Every selected lane shows, so no change to a hidden one goes unnoticed.
            self.show_lanes(0..self.rows.len());
        }
        self.selected = if on { (0..self.rows.len()).collect() } else { self.selected_row.into_iter().collect() };
    }

    pub(super) fn step_row(&mut self, down: bool) {
        let shown = |i: &usize| self.is_visible(*i);
        let next = match self.selected_row {
            None => 0,
            Some(i) if down => (i + 1..self.rows.len()).find(shown).unwrap_or(i),
            Some(i) => (0..i).rev().find(shown).unwrap_or(i),
        };
        if !self.rows.is_empty() {
            self.click(next, egui::Modifiers::NONE);
            self.scroll_to = Some(next);
        }
    }

    /// Applies what the row's controls changed. Velocity and gain move the other selected sounds
    /// by the same amount.
    pub(super) fn finish_row_edit(&mut self, i: usize, before: &PackRow, target: Option<SampleIdentity>) {
        let velocity = i32::from(self.rows[i].velocity) - i32::from(before.velocity);
        let gain = self.rows[i].gain_db - before.gain_db;
        if target != before.target {
            self.set_target(i, target);
        } else if velocity == 0 && gain == 0.0 {
            return;
        }
        if !self.selected.contains(&i) {
            self.click(i, egui::Modifiers::NONE);
        }
        // From the start of the drag, so a sound that hits its limit gets its balance back.
        let from = self.last.rows.get(i).unwrap_or(before).clone();
        let velocity_moved = i32::from(self.rows[i].velocity) - i32::from(from.velocity);
        let gain_moved = self.rows[i].gain_db - from.gain_db;
        for other in self.selected.iter().copied().filter(|&other| other != i).collect::<Vec<_>>() {
            let base = self.last.rows.get(other).unwrap_or(&self.rows[other]).clone();
            let row = &mut self.rows[other];
            if velocity != 0 {
                row.velocity = (i32::from(base.velocity) + velocity_moved).clamp(1, 127) as u8;
            }
            if gain != 0.0 {
                row.gain_db = clamp_gain_db(base.gain_db + gain_moved);
            }
        }
    }

    /// Moves row `i` to another file. Its edits come along unless the new file already has sounds.
    pub(super) fn set_target(&mut self, i: usize, target: Option<SampleIdentity>) {
        let old = self.file_of(i);
        let edit = old.as_ref().and_then(|file| self.edits.get(file).cloned());
        self.rows[i].target = target;
        if let Some(new) = self.file_of(i).filter(|new| old.as_ref() != Some(new))
            && !(0..self.rows.len()).any(|r| r != i && self.file_of(r).as_ref() == Some(&new))
            && let Some(edit) = edit
        {
            self.edits.insert(new, edit);
        }
        self.drop_unused_edits();
    }

    pub(super) fn set_sample_set(&mut self, set: SampleSet) {
        for i in self.selected.clone() {
            if let Some(SampleIdentity::Standard { sound, index, .. }) = self.rows[i].target.clone() {
                self.set_target(i, Some(SampleIdentity::Standard { set, sound, index }));
            }
        }
    }

    pub(super) fn skip_selected(&mut self) {
        for &i in &self.selected {
            self.rows[i].target = None;
        }
        self.drop_unused_edits();
    }

    /// The first free index for `target`'s sound, from `first` up.
    fn free_target(&self, target: &SampleIdentity, first: u32) -> Option<SampleIdentity> {
        let SampleIdentity::Standard { set, sound, .. } = target else { return None };
        (first..=99)
            .map(|n| SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(n) })
            .find(|candidate| !self.rows.iter().any(|row| row.target.as_ref() == Some(candidate)))
    }

    /// Gives every selected sound that shares a file a file of its own. An unselected sound keeps the
    /// file; without one, the first selected sound does.
    pub(super) fn separate_files(&mut self) {
        self.error = None;
        for i in self.selected.clone() {
            let Some(file) = self.file_of(i) else { continue };
            let keeps_it = |r: usize| r != i && (r < i || !self.selected.contains(&r)) && self.file_of(r).as_deref() == Some(file.as_str());
            if !(0..self.rows.len()).any(keeps_it) {
                continue;
            }
            let Some(free) = self.rows[i].target.as_ref().and_then(|t| self.free_target(t, 2)) else {
                self.error = Some("All 99 indices for this sound are in use.".into());
                return;
            };
            self.set_target(i, Some(free));
        }
    }

    /// The drum an extra lane belongs to; a drum itself otherwise.
    pub(super) fn drum_of(&self, i: usize) -> usize {
        (0..=i).rev().find(|&row| !self.rows[row].extra).unwrap_or(0)
    }

    /// The place of row `i`'s drum in the kit. Extra lanes do not move it.
    fn ordinal(&self, i: usize) -> usize {
        self.rows[1..=i].iter().filter(|row| !row.extra).count()
    }

    fn toggle_lanes(&mut self, i: usize) {
        let drum = self.ordinal(i);
        if !self.expanded.remove(&drum) {
            self.expanded.insert(drum);
            return;
        }
        // A hidden lane is never selected: a group edit would change it unseen.
        let hidden: Vec<usize> = self.selected.iter().copied().filter(|&row| !self.is_visible(row)).collect();
        for row in hidden {
            self.selected.remove(&row);
            if self.selected_row == Some(row) {
                self.selected_row = Some(i);
                self.play_when_ready = false;
            }
        }
        if self.selected.is_empty() || self.selected_row == Some(i) {
            self.selected.insert(i);
            self.selected_row = Some(i);
        }
    }

    fn is_visible(&self, i: usize) -> bool {
        !self.rows[i].extra || self.expanded.contains(&self.ordinal(i))
    }

    /// Opens the drums of the extra lanes in `rows`.
    pub(super) fn show_lanes(&mut self, rows: impl IntoIterator<Item = usize>) {
        for i in rows {
            if self.rows[i].extra {
                self.expanded.insert(self.ordinal(i));
            }
        }
    }

    /// The other articulations of row `i`'s drum in the loaded kit, without chokes.
    fn articulations(&self, i: usize) -> Vec<(String, u8)> {
        let row = &self.rows[i];
        let kind = DrumKind::from_name(&row.name);
        let mut found: Vec<(String, u8)> = Vec::new();
        for group in &self.kit {
            let same_piece = group.items.iter().any(|item| Some(item.midi_note) == row.note);
            for item in group.items.iter().filter(|item| !item.is_choke && Some(item.midi_note) != row.note) {
                let same_kind = kind != DrumKind::Other && DrumKind::from_name(&item.display_name) == kind;
                if (same_piece || same_kind) && !found.iter().any(|(_, note)| *note == item.midi_note) {
                    found.push((item.display_name.clone(), item.midi_note));
                }
            }
        }
        found
    }

    /// Puts `row` under row `i`'s drum and shows it. Returns its place.
    fn insert_lane(&mut self, i: usize, row: PackRow) -> usize {
        let at = (i + 1..self.rows.len()).find(|&next| !self.rows[next].extra).unwrap_or(self.rows.len());
        self.expanded.insert(self.ordinal(i));
        self.rows.insert(at, PackRow { extra: true, ..row });
        at
    }

    /// Adds `row`, made from the drum it plays, in a free file and selects it.
    fn add_lane(&mut self, mut row: PackRow, drum: usize) {
        self.error = None;
        let from =
            row.target.clone().unwrap_or(SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(1) });
        let Some(free) = self.free_target(&from, 1) else {
            self.error = Some("All 99 indices for this sound are in use.".into());
            return;
        };
        row.target = Some(free);
        let base = row.name.clone();
        let mut n = 2;
        while self.rows.iter().any(|other| other.name == row.name) {
            row.name = format!("{base} {n}");
            n += 1;
        }
        let at = self.insert_lane(drum, row);
        self.click(at, egui::Modifiers::NONE);
        self.scroll_to = Some(at);
        // Row numbers moved: a later drag must not count from the old ones.
        self.commit();
    }

    fn remove_lane(&mut self, i: usize) {
        let drum = self.drum_of(i);
        self.rows.remove(i);
        self.click(drum, egui::Modifiers::NONE);
        self.drop_unused_edits();
        self.commit();
    }

    /// Copies every selected sound to a free file and selects the copies.
    pub(super) fn add_take(&mut self) {
        self.error = None;
        let mut added: Vec<usize> = Vec::new();
        for picked in self.selected.clone() {
            // Every lane added so far sits above the ones still to copy, or at the end of the same drum.
            let i = added.iter().fold(picked, |i, &at| if at <= i { i + 1 } else { i });
            let Some(target) = self.rows[i].target.clone() else { continue };
            let Some(free) = self.free_target(&target, 1) else {
                self.error = Some("All 99 indices for this sound are in use.".into());
                break;
            };
            let edit = self.file_of(i).and_then(|f| self.edits.get(&f).cloned());
            let copy = self.insert_lane(i, PackRow { target: Some(free), ..self.rows[i].clone() });
            if let (Some(edit), Some(file)) = (edit, self.file_of(copy)) {
                self.edits.insert(file, edit);
            }
            added.push(copy);
        }
        if let Some(&first) = added.first() {
            self.selected_row = Some(first);
            self.play_when_ready = false;
            self.scroll_to = Some(first);
            self.selected = added.into_iter().collect();
        }
        self.commit();
    }
}
