//! The lane header's right-click menu (Tauri `commands.js` lane rows and `menus.js` lane rules): its
//! items in order, which are enabled, and the pure parts of moving and renaming a lane.

use crate::lanes::HeaderRow;
use crate::timeline::Lanes;

/// One row of the lane menu, in Tauri's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Rename,
    MoveUp,
    MoveDown,
    ReplaceSample,
    Colour,
    AddLayer,
    Clone,
    Alternate,
    AddLane,
    Delete,
}

impl Item {
    pub const ALL: [Item; 10] = [Item::Rename, Item::MoveUp, Item::MoveDown, Item::ReplaceSample, Item::Colour, Item::AddLayer, Item::Clone, Item::Alternate, Item::AddLane, Item::Delete];

    pub fn label(self) -> &'static str {
        match self {
            Item::Rename => "Rename…",
            Item::MoveUp => "Move up",
            Item::MoveDown => "Move down",
            Item::ReplaceSample => "Replace sample…",
            Item::Colour => "Lane colour…",
            Item::AddLayer => "Add numbered layer",
            Item::Clone => "Clone as next numbered variant",
            Item::Alternate => "Alternate selected hits with next lane",
            Item::AddLane => "Add lane…",
            Item::Delete => "Delete lane…",
        }
    }
}

/// What the rules read besides the lane: busy, the Drums view, the selected hits, the scene's lanes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ctx {
    pub busy: bool,
    pub drum_view: bool,
    pub selection: usize,
    pub lane_count: usize,
}

/// The menu for `lanes.rows[row]`: every item with whether it is enabled (Tauri `menuRules` lane*).
pub fn items(lanes: &Lanes, row: usize, ctx: &Ctx) -> Vec<(Item, bool)> {
    let Some(lane) = lanes.rows.get(row) else { return Item::ALL.iter().map(|&i| (i, false)).collect() };
    Item::ALL
        .iter()
        .map(|&item| {
            let on = match item {
                Item::Rename => !lane.colour_key.is_empty() && !ctx.drum_view,
                Item::MoveUp => adjacent_for_move(lanes, row, -1, ctx.drum_view).is_some(),
                Item::MoveDown => adjacent_for_move(lanes, row, 1, ctx.drum_view).is_some(),
                Item::ReplaceSample | Item::Clone => lane.can_replace,
                Item::Colour => !lane.colour_key.is_empty(),
                Item::AddLayer => lane.can_add_layer,
                Item::Alternate => lane.scene_row + 1 < ctx.lane_count && ctx.selection >= 2,
                Item::AddLane => true,
                Item::Delete => lane.remove == Some(true),
            };
            (item, on && !ctx.busy)
        })
        .collect()
}

/// Tauri `adjacentLaneForMove`: the lane (index into `lanes.rows`) that `row` moves past one step
/// up (`-1`) or down (`1`). A main lane moves with its layers past the next lane or family; a layer
/// keeps its place by number; a lane never leaves its folder. None in the Drums view.
pub fn adjacent_for_move(lanes: &Lanes, row: usize, dir: i32, drum_view: bool) -> Option<usize> {
    let lane = lanes.rows.get(row)?;
    if drum_view || lane.colour_key.is_empty() || lane.layer {
        return None;
    }
    // Folder rows stay in the list so a move cannot cross one.
    let units: Vec<&HeaderRow> = lanes.header.iter().filter(|h| !matches!(h, HeaderRow::Lane(i) if lanes.rows[*i].layer)).collect();
    let at = units.iter().position(|h| matches!(h, HeaderRow::Lane(i) if *i == row))?;
    let next = units.get(at.checked_add_signed(dir as isize)?)?;
    match next {
        HeaderRow::Lane(i) if !lanes.rows[*i].colour_key.is_empty() && lanes.rows[*i].group == lane.group => Some(*i),
        _ => None,
    }
}

/// Tauri `moveLane`: the saved lane order after `moving` goes just before (`dir < 0`) or after
/// (`dir > 0`) `adjacent`. `saved` is every shown lane's colour key in the saved order (not only the
/// filtered rows), and keys the old order named that are not shown now keep their place at the end.
pub fn move_order(saved: &[String], old: &[String], moving: &str, adjacent: &str, dir: i32) -> Option<Vec<String>> {
    let mut keys: Vec<String> = saved.iter().filter(|k| *k != moving).cloned().collect();
    let at = keys.iter().position(|k| k == adjacent)? + usize::from(dir > 0);
    keys.insert(at, moving.to_string());
    let present: std::collections::HashSet<String> = keys.iter().cloned().collect();
    keys.extend(old.iter().filter(|k| !present.contains(*k)).cloned());
    Some(keys)
}

/// Tauri `renameLane`'s apply, with `LaneLayout::normalise`'s rules: the trimmed name without control
/// characters, at most 120 characters; `None` (back to the sample's own name) when blank or equal to
/// `default_name`.
pub fn lane_name(input: &str, default_name: &str) -> Option<String> {
    let name: String = input.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(120).collect();
    (!name.is_empty() && name != default_name).then_some(name)
}

/// The lane the open menu or dialog is for: its map and lane (by source key), so a map switch or a
/// row shift while it is open cannot hit another lane (Tauri's menu `target`).
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub map: std::path::PathBuf,
    pub source_key: String,
}

/// The lane menu and its dialogs (Rename…, Lane colour…, the Delete lane… question).
#[derive(Default)]
pub struct LaneMenu {
    pub open: Option<(Target, eframe::egui::Pos2)>,
    pub rename: Option<(Target, String, String, String)>,
    pub colour: Option<(String, String)>,
    pub delete: Option<(Target, String, usize)>,
    colour_unsaved: bool,
}

impl LaneMenu {
    /// A dialog of its own is open: the editor's keys wait.
    pub fn modal(&self) -> bool {
        self.rename.is_some() || self.colour.is_some() || self.delete.is_some()
    }

    /// The open menu; the item picked and the lane's row (index into `lanes.rows`) on a click.
    pub fn show(&mut self, ctx: &eframe::egui::Context, lanes: &Lanes, rules: &Ctx, map: Option<&std::path::Path>) -> Option<(Item, usize)> {
        use eframe::egui;
        let (target, at) = self.open.clone()?;
        let row = lanes.rows.iter().position(|r| r.source_key == target.source_key).filter(|_| map == Some(target.map.as_path()));
        let Some(row) = row else {
            self.open = None;
            return None;
        };
        let mut picked = None;
        let area = egui::Area::new(egui::Id::unique("lane-menu")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_min_width(220.0);
                for (item, on) in items(lanes, row, rules) {
                    if matches!(item, Item::ReplaceSample | Item::AddLayer | Item::AddLane) {
                        ui.separator();
                    }
                    if ui.add_enabled(on, egui::Button::new(item.label()).frame(false)).clicked() {
                        picked = Some((item, row));
                    }
                }
            });
        });
        let outside = ctx.input(|i| (i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p))) || i.key_pressed(egui::Key::Escape));
        if picked.is_some() || outside {
            self.open = None;
        }
        picked
    }

    /// The Rename…, Lane colour… and Delete lane… dialogs. Returns a rename to apply (target, new
    /// name or `None` for the sample's own name) and a delete the mapper confirmed.
    #[allow(clippy::type_complexity)]
    pub fn dialogs(&mut self, ctx: &eframe::egui::Context, app: &mut dawsu_application::Application) -> (Option<(Target, String, Option<String>)>, Option<Target>) {
        use eframe::egui;
        let (mut renamed, mut deleted) = (None, None);
        if let Some((target, colour_key, default_name, text)) = &mut self.rename {
            let (mut apply, mut close) = (false, false);
            egui::Modal::new(egui::Id::unique("lane-rename")).show(ctx, |ui| {
                ui.heading("Rename lane");
                let field = ui.add(egui::TextEdit::singleline(text).hint_text(default_name.as_str()).char_limit(120).desired_width(280.0));
                field.request_focus();
                ui.label(egui::RichText::new("Leave blank to use the sample's name.").small().weak());
                apply = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    close = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                    apply |= ui.button("Rename").clicked();
                });
            });
            if apply {
                renamed = Some((target.clone(), colour_key.clone(), lane_name(text, default_name)));
            }
            if apply || close {
                self.rename = None;
            }
        }
        if let Some((colour_key, name)) = &self.colour {
            let current = app.document().and_then(|d| d.lane_layout()).and_then(|l| l.lane_colours.get(colour_key).cloned());
            let (key, name) = (colour_key.clone(), name.clone());
            let mut close = false;
            egui::Modal::new(egui::Id::unique("lane-colour")).show(ctx, |ui| {
                ui.heading(format!("Lane colour · {name}"));
                close = crate::inspector::swatches(ui, app, &key, current.as_deref(), &mut self.colour_unsaved);
                close |= ui.button("Done").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
            if close {
                if std::mem::take(&mut self.colour_unsaved) {
                    let colour = app.document().and_then(|d| d.lane_layout()).and_then(|l| l.lane_colours.get(&key).cloned());
                    crate::inspector::set_lane_colour(app, &key, colour, true);
                }
                self.colour = None;
            }
        }
        if let Some((target, name, hits)) = &self.delete {
            let (mut yes, mut no) = (false, false);
            egui::Modal::new(egui::Id::unique("lane-delete")).show(ctx, |ui| {
                ui.heading("Delete lane");
                ui.label(format!("Delete {name} and its {hits} {}?", if *hits == 1 { "hit" } else { "hits" }));
                ui.label("Undo restores the lane and its hits. The sample file stays in the map folder.");
                ui.horizontal(|ui| {
                    no = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                    yes = ui.button("Delete").clicked();
                });
            });
            if yes {
                deleted = Some(target.clone());
            }
            if yes || no {
                self.delete = None;
            }
        }
        (renamed, deleted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::Row;

    fn row(i: usize, key: &str, group: Option<&'static str>, layer: bool) -> Row {
        Row {
            scene_row: i,
            key: key.into(),
            members: vec![i],
            keys: vec![key.into()],
            colour_key: key.into(),
            colour: None,
            name: key.into(),
            set: String::new(),
            group,
            muted: false,
            solo: false,
            family: None,
            family_head: false,
            layer,
            can_add_layer: true,
            remove: Some(true),
            can_replace: true,
            default_name: key.into(),
            hit_count: 0,
            source_key: key.into(),
            vst: None,
            hits_ms: Vec::new(),
            volumes: Vec::new(),
            gains: Vec::new(),
            on_object: Vec::new(),
            selected: Vec::new(),
        }
    }

    /// Soft folder: a, a2 (layer of a), b; Drum folder: c.
    fn sample() -> Lanes {
        let rows = vec![row(0, "a", Some("soft"), false), row(1, "a2", Some("soft"), true), row(2, "b", Some("soft"), false), row(3, "c", Some("drum"), false)];
        let header = vec![
            HeaderRow::Folder { group: "soft".into(), count: 3 },
            HeaderRow::Lane(0),
            HeaderRow::Lane(1),
            HeaderRow::Lane(2),
            HeaderRow::Folder { group: "drum".into(), count: 1 },
            HeaderRow::Lane(3),
        ];
        Lanes { rows, header, ..Default::default() }
    }

    fn enabled(lanes: &Lanes, row: usize, ctx: Ctx) -> Vec<Item> {
        items(lanes, row, &ctx).into_iter().filter(|(_, on)| *on).map(|(i, _)| i).collect()
    }

    #[test]
    fn the_menu_has_tauri_s_ten_items_in_order() {
        let labels: Vec<&str> = items(&sample(), 0, &Ctx { lane_count: 4, ..Default::default() }).iter().map(|(i, _)| i.label()).collect();
        assert_eq!(labels, ["Rename…", "Move up", "Move down", "Replace sample…", "Lane colour…", "Add numbered layer", "Clone as next numbered variant", "Alternate selected hits with next lane", "Add lane…", "Delete lane…"]);
    }

    #[test]
    fn a_main_lane_moves_past_the_next_family_and_never_across_a_folder() {
        let lanes = sample();
        assert_eq!(adjacent_for_move(&lanes, 0, -1, false), None, "first in its folder");
        assert_eq!(adjacent_for_move(&lanes, 0, 1, false), Some(2), "past its own layer to b");
        assert_eq!(adjacent_for_move(&lanes, 2, 1, false), None, "the next row is the drum folder");
        assert_eq!(adjacent_for_move(&lanes, 1, -1, false), None, "a layer keeps its place");
        assert_eq!(adjacent_for_move(&lanes, 2, -1, true), None, "not in the Drums view");
    }

    #[test]
    fn the_rules_follow_the_lane_the_selection_and_busy() {
        let lanes = sample();
        let ctx = Ctx { lane_count: 4, ..Default::default() };
        let on = enabled(&lanes, 0, ctx);
        assert!(on.contains(&Item::MoveDown) && !on.contains(&Item::MoveUp));
        assert!(!on.contains(&Item::Alternate), "needs two selected hits");
        assert!(enabled(&lanes, 0, Ctx { selection: 2, ..ctx }).contains(&Item::Alternate));
        assert!(!enabled(&lanes, 3, Ctx { selection: 2, ..ctx }).contains(&Item::Alternate), "no lane after the last");
        assert!(!enabled(&lanes, 0, Ctx { drum_view: true, ..ctx }).contains(&Item::Rename));
        assert!(enabled(&lanes, 0, Ctx { busy: true, ..ctx }).is_empty());
        let mut locked = sample();
        locked.rows[0].remove = Some(false);
        locked.rows[0].can_replace = false;
        let on = enabled(&locked, 0, ctx);
        assert!(!on.contains(&Item::Delete) && !on.contains(&Item::ReplaceSample) && !on.contains(&Item::Clone));
        assert!(on.contains(&Item::AddLane));
    }

    #[test]
    fn a_move_rewrites_the_whole_saved_order_and_keeps_hidden_keys() {
        let saved = ["a", "b", "c"].map(String::from);
        let old = ["x", "a", "b", "c"].map(String::from);
        assert_eq!(move_order(&saved, &old, "a", "b", 1).unwrap(), ["b", "a", "c", "x"]);
        assert_eq!(move_order(&saved, &old, "c", "b", -1).unwrap(), ["a", "c", "b", "x"]);
        assert_eq!(move_order(&saved, &[], "a", "zz", 1), None);
    }

    #[test]
    fn a_rename_is_trimmed_capped_and_cleared_back_to_the_sample_name() {
        assert_eq!(lane_name("  Kick  ", "soft-hitclap"), Some("Kick".into()));
        assert_eq!(lane_name("   ", "soft-hitclap"), None);
        assert_eq!(lane_name("soft-hitclap", "soft-hitclap"), None);
        assert_eq!(lane_name("a\u{7}b", "x"), Some("ab".into()));
        assert_eq!(lane_name(&"é".repeat(130), "x").unwrap().chars().count(), 120);
    }
}
