//! Sample-Browser-style osu! hitsound slot grid (`sample set × sound` + quick index strip) and
//! multi-row group-editing toolbar for Drum Map Setup (`apps/native/src/drum_setup_table.rs`).

use crate::drums::{DrumUi, act};
use dawsu_application::{
    Application,
    drum_view::{DrumMapAction, DrumSetupRow, DrumView, DrumViewSnapshot},
};
use dawsu_foundation::{Hitsound, SampleSet};
use dawsu_hitsounding::drums::VALID_SNAP_DIVISORS;
use eframe::egui::{self, CornerRadius, RichText, Stroke};

const SETS: [(SampleSet, &str); 3] = [(SampleSet::Normal, "normal"), (SampleSet::Soft, "soft"), (SampleSet::Drum, "drum")];
const SOUNDS: [(Hitsound, &str); 4] = [(Hitsound::Normal, "normal"), (Hitsound::Whistle, "whistle"), (Hitsound::Finish, "finish"), (Hitsound::Clap, "clap")];
const QUICK_INDICES: [(u32, &str); 9] = [(0, "skin"), (1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5"), (6, "6"), (7, "7"), (8, "8")];

/// Parses the normalized `set-hit<sound>[index]` stem from a drum lane key (`Skin|drum-hitnormal`
/// or `BeatmapFile|drum-hitnormal2.wav`). Index 1, the mapset's own file without a number, reads
/// `drum-hitnormal1`, so it is not taken for the skin's sound; [`stem_file`] turns that back.
pub(crate) fn lane_slot_stem(key: &str) -> Option<String> {
    let (_, tail) = key.split_once('|')?;
    let mut stem = tail.rsplit_once('.').map_or(tail, |(stem, _)| stem).to_ascii_lowercase();
    if key.starts_with("BeatmapFile|") && is_osu_sound(&stem) {
        stem.push('1');
    }
    Some(stem)
}

/// `drum-hitnormal`: an osu! hitsound without a number.
fn is_osu_sound(stem: &str) -> bool {
    stem.split_once("-hit").is_some_and(|(set, sound)| SETS.iter().any(|(_, s)| *s == set) && SOUNDS.iter().any(|(_, s)| *s == sound))
}

/// The file name (without its ending) of a [`lane_slot_stem`].
pub(crate) fn stem_file(stem: &str) -> &str {
    stem.strip_suffix('1').filter(|s| is_osu_sound(s)).unwrap_or(stem)
}

/// The [`lane_slot_stem`] of a lane in the scene.
pub(crate) fn scene_slot_stem(lane: &dawsu_application::view::SceneLane) -> String {
    let name = lane.name.to_ascii_lowercase();
    match lane.index {
        Some(1) if is_osu_sound(&name) => format!("{name}1"),
        Some(_) => name,
        None => name.rsplit_once('.').map_or(name.clone(), |(stem, _)| stem.to_owned()),
    }
}

/// A [`lane_slot_stem`] as text: index 1 has the skin sound's name, so it says which it is.
pub(crate) fn stem_label(stem: &str) -> String {
    match stem_file(stem) {
        file if file != stem => format!("{file} (index 1)"),
        file => file.to_owned(),
    }
}

/// Builds a map of normalized osu! slot stem -> first drum row name using it, excluding `exclude_rows`.
pub(crate) fn used_slots_map(rows: &[DrumSetupRow], exclude_rows: &[usize]) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for r in rows {
        if exclude_rows.contains(&r.index) || !r.assigned {
            continue;
        }
        if let Some(stem) = r.lane_key.as_deref().and_then(lane_slot_stem) {
            map.entry(stem).or_insert_with(|| r.name.clone());
        }
    }
    map
}

/// `drum-hitclap3`: the [`lane_slot_stem`] of a slot.
fn slot_stem(set_name: &str, sound_name: &str, index: u32) -> String {
    let suffix = if index == 0 { String::new() } else { index.to_string() };
    format!("{set_name}-hit{sound_name}{suffix}")
}

/// The slot a [`lane_slot_stem`] names, or `None` for a file with a name of its own.
pub(crate) fn stem_slot(stem: &str) -> Option<(SampleSet, Hitsound, u32)> {
    let index = stem_index(stem)?;
    SETS.iter()
        .flat_map(|(set, set_name)| SOUNDS.iter().map(move |(sound, name)| (*set, *sound, slot_stem(set_name, name, index))))
        .find_map(|(set, sound, slot)| (slot == stem).then_some((set, sound, index)))
}

/// Finds the first osu! slot `(set, sound, index)`, from index `first`, that is not in `used_slots`
/// (by its normalized stem) and has the next `rows - 1` indexes free too.
pub(crate) fn next_free_slot(used_slots: &std::collections::HashMap<String, String>, first: u32, rows: u32) -> (SampleSet, Hitsound, u32) {
    let last = rows.max(1) - 1;
    for index in first..=99u32.saturating_sub(last) {
        for (set, set_name) in SETS {
            for (sound, name) in SOUNDS {
                if (index..=index + last).all(|i| !used_slots.contains_key(&slot_stem(set_name, name, i))) {
                    return (set, sound, index);
                }
            }
        }
    }
    (SampleSet::Drum, Hitsound::Normal, 2)
}

/// Renders the Sample Browser's `Slot (sample set × sound)` grid + quick custom-index row.
/// Marks slots already used by other drum rows (`used_slots`: stem -> row name) with an amber
/// indicator + collision tooltip, and offers a 1-click `Next free slot` button.
/// Returns `Some((set, sound, index))` when the user clicks a slot cell. `first` is the lowest
/// index on offer: 0 with the skin's sounds, 1 for files only.
///
/// `fill` is for a picker that stays open: the number of rows a pick fills. The index row then
/// shows the active sound's index and changes it at once, so sound and index work in any order.
pub(crate) fn osu_slot_grid(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    active_stem: Option<&str>,
    used_slots: &std::collections::HashMap<String, String>,
    first: u32,
    fill: Option<u32>,
) -> Option<(SampleSet, Hitsound, u32)> {
    let p = crate::theme::palette();
    let index_id = ui.make_persistent_id(("drum-osu-slot-index", id_salt));
    let active_slot = active_stem.filter(|_| fill.is_some()).and_then(stem_slot);
    // The index picked so far, and the sound it was picked for: a new sound brings its own index.
    let stored: Option<(Option<String>, u32)> = ui.data(|d| d.get_temp(index_id));
    let mut index = match (stored, active_slot) {
        (Some((stem, _)), Some((.., own))) if stem.as_deref() != active_stem => own,
        (Some((_, index)), _) => index,
        (None, _) => active_stem.and_then(stem_index).unwrap_or(0),
    }
    .max(first);
    let mut index_picked = false;
    let mut cell = None;
    let mut chip = None;

    let label_w = 46.0;
    let cell_w = 54.0;
    let mut picked = None;

    ui.horizontal(|ui| {
        ui.label(RichText::new("Slot (sample set × sound)").size(10.5).color(p.muted));
        if !used_slots.is_empty()
            && ui
                .add(
                    egui::Button::new(RichText::new("Next free").size(10.0).color(p.accent_text_on(p.control)))
                        .fill(p.control)
                        .stroke(Stroke::new(1.0, p.accent.gamma_multiply(0.6)))
                        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL)),
                )
                .on_hover_text("Pick the next unused osu! hitsound slot")
                .clicked()
        {
            picked = Some(next_free_slot(used_slots, first, fill.unwrap_or(1)));
        }
    });
    ui.add_space(2.0);
    // Column headers: normal | whistle | finish | clap (mirroring browser/facets_ui.rs).
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_sized([label_w, 14.0], egui::Label::new(""));
        for (_, name) in SOUNDS {
            ui.add_sized([cell_w, 14.0], egui::Label::new(RichText::new(name).size(10.0).color(p.muted)));
        }
    });

    for (set, set_name) in SETS {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_sized([label_w, 20.0], egui::Label::new(RichText::new(set_name).size(10.5).color(p.muted)));
            for (sound, short) in SOUNDS {
                let full_name = slot_stem(set_name, short, index);
                let on = active_stem.is_some_and(|s| s == full_name);
                let owner = used_slots.get(&full_name).map(String::as_str);
                let cell_label = match (index == 0, owner.is_some() && !on) {
                    (true, true) => format!("{short}·"),
                    (true, false) => short.to_string(),
                    (false, true) => format!("{short}{index}·"),
                    (false, false) => format!("{short}{index}"),
                };
                let (fill, ink, stroke) = if on {
                    (p.accent, p.accent_ink, Stroke::new(1.0, p.accent))
                } else if owner.is_some() {
                    (p.control, p.warning, Stroke::new(1.0, p.warning.gamma_multiply(0.75)))
                } else {
                    (p.control, p.text, Stroke::new(1.0, p.border))
                };
                // What osu! calls the file: index 1 has no number in its name.
                let full_name = stem_file(&full_name);
                let tip = match owner {
                    Some(other) if !on => format!("{full_name} — already used by {other} (picking this will share the slot)"),
                    Some(other) => format!("{full_name} — shared with {other}"),
                    None => full_name.to_owned(),
                };
                let resp = ui.add_sized(
                    [cell_w, 20.0],
                    egui::Button::new(RichText::new(cell_label).size(10.5).color(ink))
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL)),
                );
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, full_name));
                if resp.on_hover_text(tip).clicked() {
                    cell = Some((set, sound));
                }
            }
        });
    }

    ui.add_space(3.0);
    // Index row: 1-click chips (`skin`, `1..=8`) + DragValue for higher custom indices.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_sized([label_w, 24.0], egui::Label::new(RichText::new("index").size(10.5).color(p.muted)));
        for (idx_val, label) in QUICK_INDICES.into_iter().filter(|(i, _)| *i >= first) {
            let on = index == idx_val;
            let (fill, ink, stroke) =
                if on { (p.accent, p.accent_ink, Stroke::new(1.0, p.accent)) } else { (p.control, p.secondary, Stroke::new(1.0, p.border)) };
            let w = if idx_val == 0 { 32.0 } else { 24.0 };
            if ui
                .add_sized(
                    [w, 24.0],
                    egui::Button::new(RichText::new(label).size(10.0).color(ink))
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL)),
                )
                .on_hover_text(match idx_val {
                    0 => "Index 0 (the player's skin)".to_string(),
                    1 => "Custom index 1 (the file without a number)".to_string(),
                    _ => format!("Custom index {idx_val}"),
                })
                .clicked()
            {
                chip = Some(idx_val);
            }
        }
        // Typed digits count once the field is left, so 12 does not pass through 1.
        let field = ui
            .add(egui::DragValue::new(&mut index).range(first..=99).speed(0.2).update_while_editing(fill.is_none()))
            .on_hover_text(format!("Custom sample index ({first}–99)"));
        index_picked |= chip.is_some() || field.drag_stopped() || (field.changed() && !field.dragged());
        // A click on a button also leaves the field: the button's own index wins.
        index = chip.unwrap_or(index);
    });
    // After the index row: a click on a sound takes the digits typed just before it.
    picked = cell.map(|(set, sound)| (set, sound, index)).or(picked);
    if let Some(rows) = fill.filter(|rows| *rows > 1) {
        let last = (index + rows - 1).min(99);
        let indexes = if index == 0 && last == 1 {
            "skin, then index 1".to_owned()
        } else if index == 0 {
            format!("skin, then index 1 to {last}")
        } else {
            format!("index {index} to {last}")
        };
        ui.label(RichText::new(format!("{rows} rows, top to bottom: {indexes}")).size(10.5).color(p.muted));
    }
    ui.data_mut(|d| d.insert_temp(index_id, (active_stem.map(str::to_owned), index)));
    if index_picked && let Some((set, sound, own)) = active_slot {
        picked = picked.or((own != index || fill.is_some_and(|rows| rows > 1)).then_some((set, sound, index)));
    }
    picked
}

fn stem_index(stem: &str) -> Option<u32> {
    let digits: String = stem.chars().rev().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return Some(0);
    }
    let rev: String = digits.chars().rev().collect();
    rev.parse::<u32>().ok().filter(|n| *n <= 99)
}

/// Returns the target row indices for an edit triggered on `row_index`: all selected rows when
/// multi-selecting and `row_index` is part of the selection, else just `[row_index]`.
pub(crate) fn edit_targets(selected: &std::collections::BTreeSet<usize>, row_index: usize) -> Vec<usize> {
    if selected.len() > 1 && selected.contains(&row_index) { selected.iter().copied().collect() } else { vec![row_index] }
}

/// The osu! lane picker's slot grid for `targets` (Drum Map Setup): a pick puts the first row on
/// it and the rows below on the next indexes of the same sound. It leaves the picker open.
/// `cleared`: "Unassigned" was clicked this frame, which wins over digits typed before it.
pub(crate) fn assign_slot_grid(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    rows: &[DrumSetupRow],
    targets: &[usize],
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    cleared: bool,
) {
    let first = targets.first().and_then(|&i| rows.get(i)).filter(|r| r.assigned);
    let active_stem = first.and_then(|r| r.lane_key.as_deref()).and_then(lane_slot_stem);
    let used_slots = used_slots_map(rows, targets);
    let Some(slot) = osu_slot_grid(ui, id_salt, active_stem.as_deref(), &used_slots, 0, Some(targets.len() as u32)).filter(|_| !cleared) else { return };
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    match drums.assign_osu_sounds(app, &map, targets, slot) {
        Ok(0) => {}
        Ok(left) => crate::toasts::show(crate::toasts::Input {
            tone: "warning",
            title: "Index 99 is the last one".into(),
            body: format!("Rows that kept their old lane: {left}. Start at a lower index to fill them all."),
            ..Default::default()
        }),
        Err(error) => app.set_error(Some(error)),
    }
}

/// Renders a compact group-editing strip above the table whenever 2+ drum rows are selected.
pub(crate) fn group_edit_bar(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    view: &DrumViewSnapshot,
    choices: &[(String, String, Option<String>)],
    state: &mut DrumUi,
) {
    let count = state.setup_ui.selected_rows.len();
    if count < 2 {
        return;
    }
    let p = crate::theme::palette();
    let targets: Vec<usize> = state.setup_ui.selected_rows.iter().copied().filter(|&i| i < view.rows.len()).collect();
    if targets.len() < 2 {
        return;
    }
    let any_unmuted = targets.iter().any(|&i| view.rows.get(i).is_some_and(|r| !r.muted));
    let first_color = targets.first().and_then(|&i| view.rows.get(i)).and_then(|r| r.color.as_deref());

    egui::Frame::new()
        .fill(p.accent_mark().gamma_multiply(0.07))
        .stroke(Stroke::new(1.0, p.accent_mark().gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(format!("{} rows selected", targets.len())).size(11.5).family(crate::theme::semi_family()).color(p.accent_text()));

                let mute_label = if any_unmuted { "Mute all" } else { "Unmute all" };
                if ui.small_button(mute_label).clicked() {
                    for &idx in &targets {
                        if let Some(row) = view.rows.get(idx)
                            && row.muted != any_unmuted
                        {
                            act(app, drums, DrumMapAction::ToggleRowMute { row_index: idx });
                        }
                    }
                }

                crate::controls::combo("drum-group-snap").selected_text("Snap").width(64.0).show_ui(ui, |ui| {
                    if ui.selectable_label(false, "Map").clicked() {
                        for &idx in &targets {
                            act(app, drums, DrumMapAction::SetSnapDivisor { row_index: idx, divisor: None });
                        }
                    }
                    for &div in VALID_SNAP_DIVISORS {
                        if ui.selectable_label(false, format!("1/{div}")).clicked() {
                            for &idx in &targets {
                                act(app, drums, DrumMapAction::SetSnapDivisor { row_index: idx, divisor: Some(div) });
                            }
                        }
                    }
                });

                let lane_btn = crate::controls::list_button(ui, "osu! lane");
                egui::Popup::menu(&lane_btn).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    let cleared = ui.selectable_label(false, "Unassigned (clear all)").clicked();
                    if cleared {
                        for &idx in &targets {
                            act(app, drums, DrumMapAction::AssignRow { row_index: idx, lane_key: None });
                        }
                    }
                    ui.separator();
                    assign_slot_grid(ui, app, drums, &view.rows, &targets, "group-lane", cleared);
                    if !choices.is_empty() {
                        ui.separator();
                        egui::ScrollArea::vertical().id_salt("drum-group-lane-list").max_height(160.0).show(ui, |ui| {
                            for (key, label, _) in choices {
                                if ui.selectable_label(false, label).clicked() {
                                    for &idx in &targets {
                                        act(app, drums, DrumMapAction::AssignRow { row_index: idx, lane_key: Some(key.clone()) });
                                    }
                                }
                            }
                        });
                    }
                });

                let color_btn =
                    crate::controls::list_button(ui, "Color").on_hover_text("Set color for all selected rows (or Ctrl+Alt+Scroll on any selected row)");
                egui::Popup::menu(&color_btn).show(|ui| {
                    if let Some(choice) = crate::color_popover::inline_swatch_grid(ui, "drum-group-color", first_color, None) {
                        for &idx in &targets {
                            act(app, drums, DrumMapAction::SetRowColor { row_index: idx, color: choice.clone() });
                        }
                        ui.close();
                    }
                });

                if ui.small_button("Clear selection").clicked() {
                    state.setup_ui.selected_rows.clear();
                    state.setup_ui.selection_anchor = None;
                }
                // Away from the others: a near miss deletes nothing.
                ui.add_space(24.0);
                if ui.small_button("Delete rows").on_hover_text("Remove the selected rows from the drum map (Delete). Their notes stay in the map.").clicked() {
                    state.setup_ui.pending_delete = Some(targets.clone());
                }
            });
        });
    ui.add_space(4.0);
}

/// Applies a single click with optional Ctrl / Shift modifiers to the Drum Map Setup row selection.
pub(crate) fn update_row_selection(
    selected: &mut std::collections::BTreeSet<usize>,
    anchor: &mut Option<usize>,
    row_index: usize,
    row_count: usize,
    ctrl: bool,
    shift: bool,
) {
    if shift {
        let start = anchor.unwrap_or(row_index).min(row_count.saturating_sub(1));
        let (lo, hi) = if start <= row_index { (start, row_index) } else { (row_index, start) };
        selected.clear();
        for i in lo..=hi.min(row_count.saturating_sub(1)) {
            selected.insert(i);
        }
    } else if ctrl {
        if !selected.remove(&row_index) {
            selected.insert(row_index);
        }
        *anchor = Some(row_index);
    } else {
        selected.clear();
        selected.insert(row_index);
        *anchor = Some(row_index);
    }
}

/// Convenience helper for setting a row's color (or all selected rows when multi-selecting).
pub(crate) fn apply_color_to_targets(
    app: &mut Application,
    drums: &mut DrumView,
    row: &DrumSetupRow,
    selected: &std::collections::BTreeSet<usize>,
    color: Option<String>,
) {
    for idx in edit_targets(selected, row.index) {
        act(app, drums, DrumMapAction::SetRowColor { row_index: idx, color: color.clone() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_1_is_a_slot_of_its_own_next_to_the_skin() {
        assert_eq!(lane_slot_stem("Skin|drum-hitnormal").as_deref(), Some("drum-hitnormal"));
        let one = lane_slot_stem("BeatmapFile|drum-hitnormal.wav").unwrap();
        assert_eq!(lane_slot_stem("Skin|drum-hitnormal1"), Some(one.clone()), "index 1 before its file is there");
        assert_eq!((stem_index(&one), stem_file(&one)), (Some(1), "drum-hitnormal"));
        assert_eq!(lane_slot_stem("BeatmapFile|drum-hitnormal2.wav").as_deref(), Some("drum-hitnormal2"));
        assert_eq!(
            (lane_slot_stem("BeatmapFile|kick1.wav").as_deref(), stem_file("kick1"), stem_file("drum-hitclap11")),
            (Some("kick1"), "kick1", "drum-hitclap11")
        );

        assert_eq!((stem_label(&one), stem_label("drum-hitnormal")), ("drum-hitnormal (index 1)".to_owned(), "drum-hitnormal".to_owned()));

        let mut used = std::collections::HashMap::new();
        assert_eq!(next_free_slot(&used, 1, 1), (SampleSet::Normal, Hitsound::Normal, 1), "a pack starts at 1");
        for (_, set) in SETS {
            for (_, sound) in SOUNDS {
                used.insert(format!("{set}-hit{sound}"), "Kick".to_owned());
            }
        }
        assert_eq!(next_free_slot(&used, 0, 1).2, 1, "after the skin's sounds comes 1, not 2");
        used.insert("normal-hitnormal2".to_owned(), "Snare".to_owned());
        assert_eq!(next_free_slot(&used, 1, 3), (SampleSet::Normal, Hitsound::Whistle, 1), "three rows need 1, 2 and 3 free");

        assert_eq!(stem_slot("soft-hitclap12"), Some((SampleSet::Soft, Hitsound::Clap, 12)));
        assert_eq!((stem_slot(&one), stem_slot("kick1")), (Some((SampleSet::Drum, Hitsound::Normal, 1)), None));
    }
}
