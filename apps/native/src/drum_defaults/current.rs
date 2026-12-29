//! "Current map" in the Drum sound defaults window: the open drum map row by row, with the lane
//! each sound has now, its default and what Apply does. Apply changes this difficulty only.

use super::DefaultsUi;
use crate::drum_setup::{format_pitch_short, sidebar_btn};
use dawsu_application::{
    Application, ViewStateToken,
    drum_view::{AfterApply, DefaultRow, DefaultsPreview, DrumView},
};
use dawsu_foundation::{Hitsound, SampleSet};
use dawsu_hitsounding::drums::DrumFamily;
use eframe::egui::{self, Color32, CornerRadius, RichText, Sense, Stroke, vec2};

#[derive(Default)]
pub struct CurrentUi {
    /// "Replace current lanes": rows with a lane go to their default too.
    pub replace: bool,
    pub status: Option<Result<String, String>>,
    /// The rows as last worked out, and what they were worked out from.
    shown: Option<((ViewStateToken, u64, bool), Option<DefaultsPreview>)>,
}

impl CurrentUi {
    /// The next frame works the rows out again: a drum family got another sound.
    pub fn forget(&mut self) {
        self.shown = None;
    }
}

const FOLLOW: &str = "Follow the drum family";
/// Name, width and hover text of the columns, in the order of the cells in [`table_row`].
const COLUMNS: [(&str, f32, &str); 7] = [
    ("", 18.0, "Color"),
    ("Pitch", 36.0, "Drum pitch"),
    ("Sound", 150.0, "The rows of your drum map, in its order"),
    ("Sample now", 136.0, "The sample this row plays now"),
    ("osu! lane now", 126.0, "The osu! hitsound this row writes to now"),
    ("Default", 144.0, "The osu! hitsound this row should get"),
    ("Apply", 150.0, "What Apply does with this row"),
];

pub(super) fn show(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, state: &mut DefaultsUi) {
    let p = crate::theme::palette();
    let state = &mut state.current;
    let key = (app.view_state_token(), drums.revision(), state.replace);
    let shown = match state.shown.take() {
        Some((old, shown)) if old == key => shown,
        _ => drums.defaults_preview(app, state.replace),
    };
    let Some(preview) = &shown else {
        ui.label(RichText::new("Open a drum map first.").size(12.0).color(p.muted));
        return;
    };
    let intro =
        "What each sound of this drum map plays now, and its default. A default you pick here is kept for this drum map. Nothing moves until you click Apply.";
    ui.add(egui::Label::new(RichText::new(&preview.name).size(13.0).strong().color(p.text)).truncate());
    ui.add(egui::Label::new(RichText::new(intro).size(11.0).color(p.muted)).wrap());

    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    let mut picked = None;
    let height = (ui.available_height() - 150.0).clamp(120.0, 400.0);
    egui::ScrollArea::horizontal().id_salt("drum-defaults-current-h").show(ui, |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (title, width, tip) in COLUMNS {
                    cell(ui, width, title, p.muted, tip);
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().id_salt("drum-defaults-current-v").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                for row in &preview.rows {
                    if let Some(sound) = table_row(ui, row) {
                        picked = Some((row.row.index, sound));
                    }
                }
                if preview.rows.is_empty() {
                    ui.label(RichText::new("This drum map has no sounds yet.").size(12.0).color(p.muted));
                }
            });
        });
    });
    if let Some((row, sound)) = picked {
        state.status = drums.set_row_default(app, &map, row, sound).err().map(Err);
    }

    ui.separator();
    let any_own = preview.rows.iter().any(|row| row.own);
    let hits_stay = preview.rows.iter().any(|row| matches!(row.after, AfterApply::HitsStay(_)));
    let changes = preview.changes;
    state.shown = Some((key, shown));
    crate::chrome::switch_text(ui, &mut state.replace, RichText::new("Replace current lanes").size(12.0), true)
        .on_hover_text("Also change rows that have an osu! lane. Check the Apply column for hits that would stay on their old lane.");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let busy = app.is_busy();
        let apply = sidebar_btn(ui, "Apply to this drum map", 160.0, changes > 0 && !busy, false)
            .on_hover_text("Only this difficulty changes. One Undo takes it back.")
            .on_disabled_hover_text(if busy { "Wait for the current job" } else { "No row would change" });
        if apply.clicked() {
            state.status = Some(drums.apply_defaults_here(app, &map, state.replace).map(|rows| applied_text(rows, hits_stay)));
        }
        if drums.can_undo_defaults(app) && sidebar_btn(ui, "Undo Apply", 90.0, !busy, false).on_hover_text("Put the rows and their hits back").clicked() {
            state.status = Some(drums.undo_defaults(app).map(|()| "The rows and their hits are back.".into()));
        }
        let reset = sidebar_btn(ui, "Reset row defaults", 130.0, any_own, false)
            .on_hover_text("Forget the defaults you picked for the rows of this drum map. No lane changes.")
            .on_disabled_hover_text("Every row follows its drum family");
        if reset.clicked() {
            state.status = drums.reset_row_defaults(app, &map).err().map(Err);
        }
    });
    super::status_line(ui, state.status.as_ref());
}

fn applied_text(rows: usize, hits_stay: bool) -> String {
    match rows {
        0 => "No row changed.".into(),
        1 if hits_stay => "Changed 1 row. Overlapping hits stayed on their old lane.".into(),
        n if hits_stay => format!("Changed {n} rows. Overlapping hits stayed on their old lanes."),
        1 => "1 row went to its default, with its hits.".into(),
        n => format!("{n} rows went to their defaults, with their hits."),
    }
}

/// One line of text in exactly `width`, cut when it is longer; the hover text has all of it.
fn cell(ui: &mut egui::Ui, width: f32, text: &str, ink: Color32, tip: &str) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout))
        .add(egui::Label::new(RichText::new(text).size(11.5).color(ink)).truncate().selectable(false));
    if !tip.is_empty() {
        response.on_hover_text(tip);
    }
}

/// Draws a row. Gives the default the mapper picks: `Some(None)` follows the drum family.
fn table_row(ui: &mut egui::Ui, row: &DefaultRow) -> Option<Option<(SampleSet, Hitsound)>> {
    let p = crate::theme::palette();
    let widths = COLUMNS.map(|(_, width, _)| width);
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(widths[0], 22.0), Sense::hover());
        let fill = crate::colour::colour32(row.row.color.as_deref().unwrap_or(&row.row.standard_color), 255);
        let radius = CornerRadius::same(crate::theme::RADIUS_SMALL);
        ui.painter().rect(rect.shrink2(vec2(2.0, 4.0)), radius, fill, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        cell(ui, widths[1], &format_pitch_short(row.row.midi_note), p.secondary, "");
        let tip = row.piece.as_ref().map_or_else(|| row.row.name.clone(), |piece| format!("{}, a sound of {piece}", row.row.name));
        cell(ui, widths[2], &row.row.name, p.text, &tip);
        let sample = row.row.sample_label.as_deref().filter(|_| row.row.assigned).unwrap_or("—");
        cell(ui, widths[3], sample, p.secondary, sample);
        let lane = row.row.lane_key.as_deref().and_then(crate::drum_setup::drum_setup_slots::lane_slot_stem);
        match lane.as_deref().map(crate::drum_setup::drum_setup_slots::stem_label) {
            Some(lane) if row.row.assigned => cell(ui, widths[4], &lane, p.text, &lane),
            Some(lane) => cell(ui, widths[4], "not in this map", p.warning, &format!("{lane} is not a lane of this difficulty")),
            None => cell(ui, widths[4], "Unassigned", p.muted, "This row writes to no osu! lane"),
        }
        picked = default_picker(ui, row, widths[5]);
        let (text, ink) = after_text(&row.after, row.row.lane_key.is_some());
        if matches!(row.after, AfterApply::HitsStay(_)) {
            cell(ui, widths[6], &text, p.warning, "This row moves. Hits that would overlap another hit stay on the old lane.");
        } else {
            cell(ui, widths[6], &text, if ink { p.accent_text() } else { p.muted }, &text);
        }
    });
    picked
}

fn default_picker(ui: &mut egui::Ui, row: &DefaultRow, width: f32) -> Option<Option<(SampleSet, Hitsound)>> {
    let p = crate::theme::palette();
    let mut picked = None;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    let text = RichText::new(&row.default).size(11.5).color(if row.own { p.accent_text() } else { p.text });
    let list = crate::controls::combo(("drum-row-default", row.row.index)).selected_text(text).width(width - 8.0).show_ui(&mut ui, |ui| {
        if ui.selectable_label(!row.own, FOLLOW).clicked() {
            picked = Some(None);
        }
        for sounds in DrumFamily::OSU_SOUNDS.chunks(4) {
            ui.horizontal(|ui| {
                for &sound in sounds {
                    let name = DrumFamily::osu_sound_name(sound);
                    let on = row.own && row.default.trim_end_matches(|c: char| c.is_ascii_digit()) == name;
                    if ui.selectable_label(on, &name).clicked() {
                        picked = Some(Some(sound));
                    }
                }
            });
        }
    });
    crate::controls::named_list(&ui, &list.response, &format!("Default of {}: {}", row.row.name, row.default));
    list.response.on_hover_text(if row.own {
        "You picked this default for the row"
    } else {
        "From the drum family. Click to pick another one for this row only."
    });
    picked
}

/// What Apply does with a row, and whether its lane changes.
fn after_text(after: &AfterApply, has_lane: bool) -> (String, bool) {
    match after {
        AfterApply::Keeps if has_lane => ("Keeps its lane".into(), false),
        AfterApply::Keeps => ("Stays unassigned".into(), false),
        AfterApply::There => ("Already there".into(), false),
        AfterApply::GoesTo(lane) => (format!("Goes to {lane}"), true),
        AfterApply::HitsStay(lane) => (format!("Hits stay · {lane}"), true),
        AfterApply::Along { with, lane: Some(lane) } => (format!("Goes to {lane}, shares hits with {with}"), true),
        AfterApply::Along { with, lane: None } => (format!("Stays, shares hits with {with}"), false),
        AfterApply::OwnSample => ("Stays, plays a replaced sample".into(), false),
        AfterApply::SharedSample(with) => (format!("Stays, shares its sample with {with}"), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_answer_says_whether_the_row_moves() {
        let snare = || "Snare".to_owned();
        assert_eq!(after_text(&AfterApply::Keeps, true), ("Keeps its lane".into(), false));
        assert_eq!(after_text(&AfterApply::GoesTo("soft-hitclap2".into()), false), ("Goes to soft-hitclap2".into(), true));
        assert_eq!(after_text(&AfterApply::Along { with: snare(), lane: None }, true), ("Stays, shares hits with Snare".into(), false));
        assert_eq!(after_text(&AfterApply::SharedSample(snare()), true), ("Stays, shares its sample with Snare".into(), false));
        assert_eq!(applied_text(3, false), "3 rows went to their defaults, with their hits.");
        assert!(applied_text(1, true).contains("stayed"));
        assert_eq!(after_text(&AfterApply::HitsStay("soft-hitclap".into()), true), ("Hits stay · soft-hitclap".into(), true));
    }
}
