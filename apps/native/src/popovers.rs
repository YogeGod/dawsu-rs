//! Grid options and Lane options (MAP.md W5-1, Tauri `GridOptions.svelte`, `LaneOptions.svelte`,
//! `lib/popovers.js` and boot.js's `popoverAction`): the snap's mode, beats and divisor and the
//! triplet group; the lanes' height, which lanes show (used only, a filter), sample-set folders and
//! folding every layer family.

use dawsu_application::{Application, view::SceneSnapshot};
use dawsu_editor::tempo::SnapMode;
use eframe::egui;

/// `clampSnapPart`: a typed beat count or divisor, whole and 1 to 64, else the current one.
pub fn clamp_snap_part(value: &str, fallback: u32) -> u32 {
    match value.trim().parse::<f64>() {
        Ok(v) if v.is_finite() => v.trunc().clamp(1.0, 64.0) as u32,
        _ => fallback,
    }
}

/// `stepLaneHeight`: the lane height times a step, rounded (the editor keeps it within 20 to 65).
pub fn step_lane_height(current: f32, factor: f32) -> f32 {
    (current * factor + 0.5).floor()
}

/// `tripletSnapAction`'s divisor: Triplets on is 1/6, off is 1/4.
pub fn triplet_divisor(triplets: bool) -> u32 {
    if triplets { 6 } else { 4 }
}

/// `laneFilterText`'s match: any of the lane's names holds the filter, ignoring case.
pub fn lane_matches(names: &[&str], filter: &str) -> bool {
    let filter = filter.trim().to_lowercase();
    filter.is_empty() || names.iter().any(|n| n.to_lowercase().contains(&filter))
}

/// Collapse sample layers: every family folded, kept in the lane layout.
pub fn collapse_layers(app: &mut Application, lanes: &crate::timeline::Lanes) {
    let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
    for family in lanes.rows.iter().chain(&lanes.pieces).filter(|r| r.family_head).filter_map(|r| r.family.clone()) {
        layout.collapsed_families.insert(family);
    }
    if let Err(error) = app.set_lane_layout(layout).and_then(|()| app.save_session()) {
        app.set_error(Some(error));
    }
}

/// Used only's snapshot: the keys of the lanes that have hits now.
pub fn used_keys(scene: &SceneSnapshot) -> Vec<String> {
    let mut keys: Vec<String> =
        scene.moments.hits_by_time().flat_map(|(_, _, hits)| hits.map(|h| scene.lanes[h.row].key.clone()).collect::<Vec<_>>()).collect();
    keys.sort();
    keys.dedup();
    keys
}

/// Which lanes show: all, or only those that had hits when Used only was switched on (a snapshot,
/// so a lane does not vanish when its last hit moves), and those that match the filter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaneOptions {
    pub used: Option<Vec<String>>,
    /// Hide the lanes under "Other lanes in this map".
    pub kit_only: bool,
    pub filter: String,
}

fn mode_of(scene: &SceneSnapshot) -> SnapMode {
    match scene.snap_mode {
        "objects" => SnapMode::Objects,
        "relative" => SnapMode::GridRelative,
        _ => SnapMode::Grid,
    }
}

/// Grid options: object lines, snap, its mode, beats / divisor, Triplets.
pub fn grid_options(ui: &mut egui::Ui, app: &mut Application, scene: &SceneSnapshot, group: crate::snap::Group) {
    let ready = !app.is_busy();
    let mut lines = crate::menus::toggle(app, "objectLines").unwrap_or(false);
    // Snap mode Objects: the object lines are always on, so the checkbox shows on, grayed out.
    let forced = crate::grid::object_lines_forced(app);
    if ui.add_enabled(!forced, egui::Checkbox::new(&mut lines, "Object lines")).on_disabled_hover_text(crate::grid::OBJECT_LINES_FORCED_TIP).changed() {
        crate::menus::set_toggle(app, "objectLines", lines);
    }
    let (mut on, mode) = (scene.snap, mode_of(scene));
    if ui.checkbox(&mut on, "Snap").changed() {
        app.set_snap_options(on, scene.beats.max(1), scene.divisor, mode);
    }
    let mut picked = mode;
    egui::ComboBox::from_label("Snap mode")
        .selected_text(match mode {
            SnapMode::Objects => "Objects",
            SnapMode::GridRelative => "Grid relative",
            _ => "Grid",
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut picked, SnapMode::Grid, "Grid");
            ui.selectable_value(&mut picked, SnapMode::GridRelative, "Grid relative");
            ui.selectable_value(&mut picked, SnapMode::Objects, "Objects");
        });
    if picked != mode {
        app.set_snap_options(scene.snap, scene.beats.max(1), scene.divisor, picked);
    }
    // Snap mode Objects snaps only to hit objects: the grid snap controls show, grayed out.
    let grid = mode != SnapMode::Objects;
    ui.add_enabled_ui(grid, |ui| {
        ui.horizontal(|ui| {
            let beat_label = ui.label("Beat").id;
            let id = ui.make_persistent_id("snap-parts");
            let (mut beats, mut divisor) = ui.data_mut(|d| d.get_temp::<(String, String)>(id)).unwrap_or((scene.beats.to_string(), scene.divisor.to_string()));
            let b = ui
                .add(egui::TextEdit::singleline(&mut beats).desired_width(28.0))
                .labelled_by(beat_label)
                .on_disabled_hover_text(crate::grid::GRID_SNAP_OFF_TIP);
            ui.label("/");
            let d = ui.add(egui::TextEdit::singleline(&mut divisor).desired_width(28.0));
            d.widget_info(|| egui::WidgetInfo {
                current_text_value: Some(divisor.clone()),
                ..egui::WidgetInfo::labeled(egui::Role::TextInput, ui.is_enabled(), "Divisor")
            });
            let d = d.on_disabled_hover_text(crate::grid::GRID_SNAP_OFF_TIP);
            if (b.lost_focus() || d.lost_focus()) && !b.has_focus() && !d.has_focus() {
                let (nb, nd) = (clamp_snap_part(&beats, scene.beats.max(1)), clamp_snap_part(&divisor, scene.divisor));
                if (nb, nd) != (scene.beats, scene.divisor) {
                    app.set_snap_options(scene.snap, nb, nd, mode);
                }
                ui.data_mut(|d| d.remove::<(String, String)>(id));
            } else if b.has_focus() || d.has_focus() {
                ui.data_mut(|data| data.insert_temp(id, (beats, divisor)));
            }
        })
    });
    let mut triplets = group == crate::snap::Group::Triplets;
    let mut triplets_row =
        ui.add_enabled(ready && grid, egui::Checkbox::new(&mut triplets, "Triplets")).on_hover_text("Step through 1/3, 1/6 and 1/12 with the wheel");
    if !grid {
        triplets_row = triplets_row.on_disabled_hover_text(crate::grid::GRID_SNAP_OFF_TIP);
    }
    if triplets_row.changed() {
        app.set_snap_options(scene.snap, 1, triplet_divisor(triplets), mode);
    }
}

#[cfg(not(test))]
static FOCUS_FILTER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    static FOCUS_FILTER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Set when Filter lanes… (Ctrl+F) opens the popover: its filter field takes the keyboard.
pub fn request_focus_filter() {
    #[cfg(not(test))]
    FOCUS_FILTER.store(true, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    FOCUS_FILTER.with(|flag| flag.set(true));
}

fn take_focus_filter() -> bool {
    #[cfg(not(test))]
    {
        FOCUS_FILTER.swap(false, std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(test)]
    {
        FOCUS_FILTER.with(|flag| flag.replace(false))
    }
}

/// Lane options: lane height, Collapse sample layers, which lanes show, Group by sample set and the filter.
/// Returns whether which lanes show changed, so the rows are built again.
pub fn lane_options(ui: &mut egui::Ui, app: &mut Application, scene: &SceneSnapshot, lanes: &crate::timeline::Lanes, options: &mut LaneOptions) -> bool {
    let ready = !app.is_busy();
    let mut changed = false;
    ui.add_enabled_ui(ready, |ui| {
        ui.horizontal(|ui| {
            let height = app.row_height();
            ui.label("Lane height");
            if ui.button("−").on_hover_text("Shorter lanes").clicked() {
                app.set_row_height(step_lane_height(height, 1.0 / 1.15));
            }
            let mut h = height;
            if ui.add(egui::Slider::new(&mut h, 20.0..=65.0).step_by(1.0).suffix(" px")).changed() {
                app.set_row_height(h);
            }
            if ui.button("+").on_hover_text("Taller lanes").clicked() {
                app.set_row_height(step_lane_height(height, 1.15));
            }
        });
        if ui.button("Collapse sample layers").on_hover_text("Fold all numbered sample families (e.g. Normal 2, 3…) under their head lane").clicked() {
            collapse_layers(app, lanes);
        }
        ui.horizontal(|ui| {
            let (kit, used) = (options.kit_only, options.used.is_some());
            let mut pick = None;
            for (label, on, hint, choice) in [
                ("All lanes", !kit && !used, "Show every lane", (false, false)),
                ("Kit only", kit, "Hide the lanes under \"Other lanes in this map\"", (!kit, false)),
                ("Used only", used, "Show only the lanes that have hits when switched on", (false, !used)),
            ] {
                if ui.selectable_label(on, label).on_hover_text(hint).clicked() {
                    pick = Some(choice);
                }
            }
            if let Some((kit, used)) = pick {
                options.kit_only = kit;
                options.used = used.then(|| used_keys(scene));
                changed = true;
            }
        });
        let mut grouped = !scene.lane_layout.as_ref().is_some_and(|l| l.plain_list());
        if ui.checkbox(&mut grouped, "Group by sample set").on_hover_text("Group standard lanes under Normal, Soft, and Drum folders").changed() {
            let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
            layout.plain_list = !grouped;
            if let Err(error) = app.set_lane_layout(layout).and_then(|()| app.save_session()) {
                app.set_error(Some(error));
            }
        }
        ui.horizontal(|ui| {
            let filter = ui.add(egui::TextEdit::singleline(&mut options.filter).hint_text("Filter lanes").desired_width(150.0));
            if take_focus_filter() {
                filter.request_focus();
            }
            if filter.changed() {
                changed = true;
            }
            if !options.filter.is_empty() && ui.small_button("×").on_hover_text("Clear lane filter").clicked() {
                options.filter.clear();
                changed = true;
            }
        });
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri's popovers test cases.
    #[test]
    fn the_popover_helpers_equal_tauri_s() {
        assert_eq!((clamp_snap_part("0", 4), clamp_snap_part("99", 4), clamp_snap_part("", 4), clamp_snap_part("6", 4)), (1, 64, 4, 6));
        assert_eq!(clamp_snap_part("abc", 3), 3);
        assert_eq!((triplet_divisor(true), triplet_divisor(false)), (6, 4));
        assert_eq!((step_lane_height(30.0, 1.15), step_lane_height(35.0, 1.0 / 1.15)), (35.0, 30.0));
        assert!(lane_matches(&["Snare", "drum-hitnormal"], " sNa "));
        assert!(lane_matches(&["Kick"], ""));
        assert!(!lane_matches(&["Kick", "drum-hitclap"], "snare"));
    }
}
