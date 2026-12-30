//! The "Drum sound defaults" window of Drum Map Setup (R-DRUM-DEFAULTS-SETUP). "Current map" shows
//! the open drum map with the default of each row. "Families" has the osu! hitsound each kind of
//! drum gets by default and "Apply to all drum maps". The rules live in `dawsu-hitsounding` and
//! `dawsu-application`; this module only draws and sends actions.

use crate::drum_setup::sidebar_btn;
use dawsu_application::{Application, drum_view::DrumView};
use dawsu_hitsounding::drums::DrumFamily;
use eframe::egui::{self, RichText};

#[path = "drum_defaults/current.rs"]
mod current;
#[path = "drum_defaults/silent.rs"]
mod silent;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DefaultsTab {
    #[default]
    Current,
    Families,
    Silent,
}

/// Session state of the window.
#[derive(Default)]
pub struct DefaultsUi {
    pub open: bool,
    pub tab: DefaultsTab,
    pub current: current::CurrentUi,
    /// "Replace current assignments": Apply overwrites the rows the user chose too.
    pub replace: bool,
    /// Apply with Replace on waits for "Yes, overwrite".
    confirm_replace: bool,
    /// The last Apply's outcome.
    pub status: Option<Result<String, String>>,
}

/// The value shown for a pinnable sound that follows its family.
const AUTOMATIC_LABEL: &str = "Automatic";

/// "Drum sound defaults…" in Drum Map Setup's left pane.
pub fn open_button(ui: &mut egui::Ui, state: &mut DefaultsUi) {
    let open = sidebar_btn(ui, "Drum sound defaults…", 178.0, true, false).on_hover_text("Choose the osu! hitsound each sound of your drum map gets");
    if open.clicked() {
        state.open = true;
        state.tab = DefaultsTab::Current;
        state.confirm_replace = false;
        state.status = None;
        state.current = Default::default();
    }
}

/// Draws the window while it is open. Called after Drum Map Setup's own window, so it sits on top.
pub fn show(ctx: &egui::Context, app: &mut Application, drums: &mut DrumView, state: &mut DefaultsUi) {
    if !state.open {
        return;
    }
    let mut open = true;
    let mut spec = crate::chrome::ModalSpec::new("drum-sound-defaults", "Drum sound defaults", 850.0);
    spec.max_height = 640.0f32.min((ctx.content_rect().height() - 36.0).max(400.0));
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            let tabs =
                [(DefaultsTab::Current, "Current map", true), (DefaultsTab::Families, "Families", true), (DefaultsTab::Silent, "Silent hitnormals", true)];
            if crate::chrome::segmented_tabs(ui, &mut state.tab, &tabs) {
                state.confirm_replace = false;
                state.current.forget();
            }
            match state.tab {
                DefaultsTab::Current => current::show(ui, app, drums, state),
                DefaultsTab::Families => families(ui, app, drums, state),
                DefaultsTab::Silent => silent::show(ui, app, drums),
            }
        });
        let mut close_now = false;
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close_now = crate::chrome::secondary_button(ui, "Done", true).clicked();
            });
        });
        if close_now {
            m.close();
        }
    });
    state.open = open;
}

fn families(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, state: &mut DefaultsUi) {
    let p = crate::theme::palette();
    ui.spacing_mut().item_spacing.y = 4.0;
    let intro = "The osu! hitsound each drum sound gets when Rebuild from instrument runs, a kit preset loads, + New Map makes a map, or you apply it below. \
                 A second piece of one family takes the next free sound, then custom index 2, 3, …";
    ui.add(egui::Label::new(RichText::new(intro).size(11.0).color(p.muted)).wrap());
    ui.add_space(6.0);
    let table = DrumFamily::sound_table(app.drum_sound_choices());
    let mut picked: Option<(&'static str, String)> = None;
    let height = (ui.available_height() - 240.0).clamp(160.0, 330.0);
    egui::ScrollArea::vertical().id_salt("drum-sound-defaults-rows").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
        egui::Grid::new("drum-sound-defaults-grid").num_columns(3).spacing([12.0, 4.0]).show(ui, |ui| {
            for entry in DrumFamily::SOUND_DEFAULTS {
                ui.label(RichText::new(entry.label).size(12.0));
                let current = table.sound(entry.id);
                let shown = current.map_or_else(|| AUTOMATIC_LABEL.to_string(), DrumFamily::osu_sound_name);
                crate::controls::combo(("drum-sound-default", entry.id)).selected_text(&shown).width(150.0).show_ui(ui, |ui| {
                    if entry.slot.is_none() && ui.selectable_label(current.is_none(), AUTOMATIC_LABEL).clicked() {
                        picked = Some((entry.id, DrumFamily::AUTOMATIC.to_string()));
                    }
                    for row in DrumFamily::OSU_SOUNDS.chunks(4) {
                        ui.horizontal(|ui| {
                            for &sound in row {
                                let name = DrumFamily::osu_sound_name(sound);
                                if ui.selectable_label(current == Some(sound), &name).clicked() {
                                    picked = Some((entry.id, name));
                                }
                            }
                        });
                    }
                });
                let changed = current != entry.default;
                ui.label(RichText::new(if changed { "changed" } else { "" }).size(10.5).color(p.muted));
                ui.end_row();
            }
        });
    });
    if let Some((id, value)) = picked
        && let Err(error) = app.set_drum_sound_default(id, &value)
    {
        state.status = Some(Err(error));
    }
    ui.add_space(6.0);
    let changed_any = !app.drum_sound_choices().is_empty();
    if sidebar_btn(ui, "Reset to dawsu! defaults", 178.0, changed_any, false)
        .on_hover_text("Forget your changes and use the dawsu! defaults again")
        .on_disabled_hover_text("These are the dawsu! defaults")
        .clicked()
    {
        app.reset_drum_sound_defaults();
    }
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(4.0);
    crate::chrome::switch_text(ui, &mut state.replace, RichText::new("Replace current assignments").size(12.0), true)
        .on_hover_text("Also change rows with an assigned osu! hitsound. See Current map for a preview of this difficulty.");
    let apply = sidebar_btn(ui, "Apply to all drum maps", 178.0, !state.confirm_replace, false).on_hover_text(
        "In this difficulty, notes move with their rows where possible. One Undo takes that back. \
         Other difficulties keep their notes in place. Their drum maps and your saved drum maps are backed up first.",
    );
    if apply.clicked() {
        if state.replace {
            state.confirm_replace = true;
        } else {
            state.status = Some(apply_all(app, drums, false));
        }
    }
    if state.confirm_replace {
        ui.label(RichText::new("Overwrite the osu! hitsound of every row in every drum map?").size(11.5).color(p.warning));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if sidebar_btn(ui, "Yes, overwrite", 96.0, true, true).clicked() {
                state.confirm_replace = false;
                state.status = Some(apply_all(app, drums, true));
            }
            if sidebar_btn(ui, "Cancel", 68.0, true, false).clicked() {
                state.confirm_replace = false;
            }
        });
    }
    status_line(ui, state.status.as_ref());
}

/// The outcome of the last Apply.
fn status_line(ui: &mut egui::Ui, status: Option<&Result<String, String>>) {
    let p = crate::theme::palette();
    let (text, color) = match status {
        Some(Ok(text)) => (text, p.secondary),
        Some(Err(text)) => (text, p.error),
        None => return,
    };
    ui.add(egui::Label::new(RichText::new(text).size(11.0).color(color)).wrap());
}

/// Applies the defaults to the open difficulty's drum map, then to the other difficulties' drum
/// maps and the saved drum maps.
fn apply_all(app: &mut Application, drums: &mut DrumView, replace: bool) -> Result<String, String> {
    // The drum map of Default Hitsounding is a fixed one with osu!'s own 12 sounds.
    let rows = match app.document().map(|d| d.path.clone()).filter(|_| !app.default_hitsound_mode()) {
        Some(map) => drums.apply_defaults_here(app, &map, replace)?,
        None => 0,
    };
    let others = drums.apply_sound_defaults_to_other_difficulties(app, replace)?;
    let maps = app.apply_drum_sound_defaults_to_library(replace)?;
    Ok(status_text(rows, others, maps))
}

fn status_text(rows: usize, others: usize, maps: usize) -> String {
    let plural = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
    if rows == 0 && others == 0 && maps == 0 {
        return "Every drum map already uses these defaults.".into();
    }
    format!(
        "Changed {} in this drum map, {} and {}.",
        plural(rows, "row", "rows"),
        plural(others, "other difficulty's drum map", "other difficulties' drum maps"),
        plural(maps, "saved drum map", "saved drum maps")
    )
}

#[cfg(test)]
mod tests {
    use super::status_text;

    #[test]
    fn apply_says_what_changed() {
        assert_eq!(status_text(0, 0, 0), "Every drum map already uses these defaults.");
        assert_eq!(status_text(1, 0, 2), "Changed 1 row in this drum map, 0 other difficulties' drum maps and 2 saved drum maps.");
        assert_eq!(status_text(3, 1, 1), "Changed 3 rows in this drum map, 1 other difficulty's drum map and 1 saved drum map.");
    }
}
