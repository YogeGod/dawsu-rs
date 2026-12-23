//! The lane header's right-click menu (Tauri `commands.js` lane rows and `menus.js` lane rules): its
//! items in order, which are enabled, and the pure parts of moving and renaming a lane.

use crate::lanes::HeaderRow;
use crate::timeline::Lanes;
use dawsu_application::{drum_view::DrumView, view::SceneSnapshot};

/// One row of the lane menu, in Tauri's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Rename,
    MoveUp,
    MoveDown,
    EditSample,
    ReplaceSample,
    Colour,
    AddLayer,
    Clone,
    Alternate,
    AddLane,
    Delete,
    /// The Drums view's items for kit pieces: only there.
    OneLane,
    MainSound,
    TakeOut,
}

impl Item {
    pub const ALL: [Item; 14] = [
        Item::Rename,
        Item::MoveUp,
        Item::MoveDown,
        Item::EditSample,
        Item::ReplaceSample,
        Item::Colour,
        Item::AddLayer,
        Item::Clone,
        Item::Alternate,
        Item::AddLane,
        Item::Delete,
        Item::OneLane,
        Item::MainSound,
        Item::TakeOut,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Item::Rename => "Rename…",
            Item::MoveUp => "Move up",
            Item::MoveDown => "Move down",
            Item::EditSample => "Edit sample…",
            Item::ReplaceSample => "Replace sample…",
            Item::Colour => "Lane color…",
            Item::AddLayer => "Add numbered layer",
            Item::Clone => "Clone as next numbered variant",
            Item::Alternate => "Alternate selected hits with next lane",
            Item::AddLane => "Add lane…",
            Item::Delete => "Delete lane…",
            Item::OneLane => "Put selected drums in one lane",
            Item::MainSound => "Make main sound",
            Item::TakeOut => "Take out of this drum",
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
    /// The selected drums, the clicked one's selection included.
    pub picked_drums: usize,
}

/// The menu for `lanes.rows[row]`: every item with whether it is enabled (Tauri `menuRules` lane*).
pub fn items(lanes: &Lanes, row: usize, ctx: &Ctx) -> Vec<(Item, bool)> {
    let Some(lane) = lanes.rows.get(row) else { return Item::ALL.iter().map(|&i| (i, false)).collect() };
    Item::ALL
        .iter()
        .filter(|item| ctx.drum_view || !matches!(item, Item::OneLane | Item::MainSound | Item::TakeOut))
        .map(|&item| {
            // A sound under its unfolded drum.
            let sound = lane.layer && lane.piece.is_some();
            let on = match item {
                Item::Rename => !lane.colour_key.is_empty() && !ctx.drum_view,
                Item::MoveUp => adjacent_for_move(lanes, row, -1, ctx.drum_view).is_some(),
                Item::MoveDown => adjacent_for_move(lanes, row, 1, ctx.drum_view).is_some(),
                Item::EditSample => true,
                Item::ReplaceSample => lane.can_replace,
                Item::Clone => lane.can_replace && !ctx.drum_view,
                Item::Colour => !lane.colour_key.is_empty(),
                Item::AddLayer => lane.can_add_layer,
                Item::Alternate => lane.scene_row + 1 < ctx.lane_count && ctx.selection >= 2,
                Item::AddLane => true,
                Item::Delete => lane.remove == Some(true),
                Item::OneLane => ctx.picked_drums > 1,
                Item::MainSound => sound && !lanes.pieces.iter().any(|p| p.members.first() == Some(&lane.scene_row)),
                Item::TakeOut => sound,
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

/// Saved lane order after `moving` (one or more sibling lanes in their current relative order)
/// goes just before (`dir < 0`) or after (`dir > 0`) `adjacent`. `saved` is every shown lane's
/// colour key in the saved order (not only the filtered rows), and keys the old order named that
/// are not shown now keep their place at the end.
pub fn move_group_order(saved: &[String], old: &[String], moving: &[String], adjacent: &str, dir: i32) -> Option<Vec<String>> {
    let moving_set: std::collections::HashSet<&str> = moving.iter().map(String::as_str).collect();
    if moving_set.is_empty() || moving_set.contains(adjacent) {
        return None;
    }
    let block: Vec<String> = saved.iter().filter(|k| moving_set.contains(k.as_str())).cloned().collect();
    if block.is_empty() {
        return None;
    }
    let mut keys: Vec<String> = saved.iter().filter(|k| !moving_set.contains(k.as_str())).cloned().collect();
    let at = keys.iter().position(|k| k == adjacent)? + usize::from(dir > 0);
    keys.splice(at..at, block);
    let present: std::collections::HashSet<String> = keys.iter().cloned().collect();
    keys.extend(old.iter().filter(|k| !present.contains(*k)).cloned());
    Some(keys)
}

/// Tauri `moveLane`: the saved lane order after `moving` goes just before (`dir < 0`) or after
/// (`dir > 0`) `adjacent`. `saved` is every shown lane's colour key in the saved order (not only the
/// filtered rows), and keys the old order named that are not shown now keep their place at the end.
#[cfg(test)]
pub fn move_order(saved: &[String], old: &[String], moving: &str, adjacent: &str, dir: i32) -> Option<Vec<String>> {
    move_group_order(saved, old, &[moving.to_string()], adjacent, dir)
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
    pub colour: Option<(std::path::PathBuf, Vec<String>, String)>,
    /// Set with `colour` on a Drums view lane of a drum row: the dialog sets the instrument's
    /// color, and this is its own color now (`None`: its standard color).
    pub colour_instrument: Option<Option<String>>,
    pub delete: Option<(Target, String, usize)>,
    rename_focused: bool,
    /// The Lane colour… dialog's pick (color keys, color), for [`LaneMenu::apply_colour`].
    colour_pick: Option<(Vec<String>, Option<String>)>,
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
            crate::theme::popover().show(ui, |ui| {
                crate::theme::menu(ui);
                ui.set_min_width(220.0);
                for (item, on) in items(lanes, row, rules) {
                    if matches!(item, Item::ReplaceSample | Item::AddLayer | Item::AddLane | Item::OneLane) {
                        ui.separator();
                    }
                    if crate::controls::add_enabled(ui, on, egui::Button::new(item.label()).frame(false)).clicked() {
                        picked = Some((item, row));
                    }
                }
            });
        });
        let outside = ctx.input_mut(|i| {
            (i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p)))
                || i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
        });
        if picked.is_some() || outside {
            self.open = None;
        }
        picked
    }

    /// Applies the Lane colour… dialog's pick: on a Drums view lane of a drum row the
    /// instrument's color, else the lanes' color ([`crate::color_popover::set_lanes_color`]).
    pub fn apply_colour(&mut self, app: &mut dawsu_application::Application, drums: &mut DrumView, scene: Option<&SceneSnapshot>) {
        if let Some((keys, colour)) = self.colour_pick.take() {
            crate::color_popover::set_lanes_color(app, drums, scene, &keys, colour.as_deref());
        }
    }

    /// The Rename…, Lane colour… and Delete lane… dialogs. Returns a rename to apply (target, new
    /// name or `None` for the sample's own name) and a delete the mapper confirmed.
    #[allow(clippy::type_complexity)]
    pub fn dialogs(
        &mut self,
        ctx: &eframe::egui::Context,
        app: &mut dawsu_application::Application,
    ) -> (Option<(Target, String, Option<String>)>, Option<Target>) {
        use eframe::egui;
        let current_map = app.document().map(|d| d.path.as_path());
        if self.rename.as_ref().is_some_and(|(t, ..)| current_map != Some(t.map.as_path())) {
            self.rename = None;
        }
        if self.rename.is_none() {
            self.rename_focused = false;
        }
        if self.colour.as_ref().is_some_and(|(map, ..)| current_map != Some(map.as_path())) {
            self.colour = None;
        }
        if self.delete.as_ref().is_some_and(|(t, ..)| current_map != Some(t.map.as_path())) {
            self.delete = None;
        }
        let (mut renamed, mut deleted) = (None, None);
        let p = crate::theme::palette();
        if let Some((target, colour_key, default_name, text)) = &mut self.rename {
            let (mut apply, mut cancel, mut open) = (false, false, true);
            let spec = crate::chrome::ModalSpec::new("lane-rename", "Rename lane", 380.0);
            crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
                m.body(|ui| {
                    let field = ui.add(egui::TextEdit::singleline(text).hint_text(default_name.as_str()).char_limit(120).desired_width(ui.available_width()));
                    if !self.rename_focused {
                        field.request_focus();
                        self.rename_focused = true;
                    }
                    ui.label(egui::RichText::new("Leave blank to use the sample's name.").size(11.5).color(p.muted));
                    apply = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                });
                m.footer(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::chrome::primary_button(ui, "Rename", true).clicked() {
                            apply = true;
                        }
                        if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
            if !open && !egui::Popup::is_any_open(ctx) {
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            }
            if apply {
                renamed = Some((target.clone(), colour_key.clone(), lane_name(text, default_name)));
            }
            if apply || cancel || !open {
                self.rename = None;
                self.rename_focused = false;
            }
        }
        if let Some((_, colour_keys, name)) = &self.colour {
            let (current, title, hint) = match &self.colour_instrument {
                Some(own) => (own.clone(), format!("Instrument color · {name}"), crate::color_popover::INSTRUMENT_COLOR_HINT),
                None => (
                    app.document().and_then(|d| d.lane_layout()).and_then(|l| colour_keys.iter().find_map(|k| l.lane_colours.get(k).cloned())),
                    format!("Lane color · {name}"),
                    "Propagates to non-overridden notes",
                ),
            };
            let keys = colour_keys.clone();
            let popup_open = egui::Popup::is_any_open(ctx);
            let (mut done, mut open, mut colour_pick) = (false, true, None);
            let mut spec = crate::chrome::ModalSpec::new("lane-colour", &title, 340.0);
            spec.close_on_escape = !popup_open;
            crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
                m.body(|ui| {
                    if let Some(picked) = crate::color_popover::inline_swatch_grid(ui, ("lane-menu-swatches", keys.first()), current.as_deref(), Some(hint)) {
                        colour_pick = Some((keys.clone(), picked));
                        done = true;
                    }
                });
                m.footer(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::chrome::secondary_button(ui, "Done", true).clicked() {
                            done = true;
                        }
                    });
                });
            });
            if !open && !popup_open && !egui::Popup::is_any_open(ctx) {
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            }
            if done || !open {
                self.colour = None;
                self.colour_instrument = None;
            }
            self.colour_pick = colour_pick;
        }
        if let Some((target, name, hits)) = &self.delete {
            let (mut yes, mut cancel, mut open) = (false, false, true);
            let spec = crate::chrome::ModalSpec::new("lane-delete", "Delete lane", 400.0);
            crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
                m.body(|ui| {
                    ui.label(egui::RichText::new(format!("Delete {name} and its {hits} {}?", if *hits == 1 { "hit" } else { "hits" })).color(p.text));
                    ui.label(egui::RichText::new("Undo restores the lane and its hits. The sample file stays in the map folder.").size(12.0).color(p.muted));
                });
                m.footer(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::chrome::danger_button(ui, "Delete", true, true).clicked() {
                            yes = true;
                        }
                        if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
            if !open && !egui::Popup::is_any_open(ctx) {
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            }
            if yes {
                deleted = Some(target.clone());
            }
            if yes || cancel || !open {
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
            member_colour_keys: vec![key.into()],
            colour: None,
            name: key.into(),
            caption: None,
            set: String::new(),
            icon: crate::lanes::LaneIcon::File,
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
            hit_colors: Vec::new(),
            piece: None,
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
        assert_eq!(
            labels,
            [
                "Rename…",
                "Move up",
                "Move down",
                "Edit sample…",
                "Replace sample…",
                "Lane color…",
                "Add numbered layer",
                "Clone as next numbered variant",
                "Alternate selected hits with next lane",
                "Add lane…",
                "Delete lane…"
            ]
        );
    }

    #[test]
    fn the_kit_piece_items_show_only_in_the_drums_view() {
        let lanes = sample();
        let shown = |drum_view, picked_drums| items(&lanes, 0, &Ctx { drum_view, picked_drums, ..Default::default() });
        assert!(shown(false, 3).iter().all(|(item, _)| !matches!(item, Item::OneLane | Item::MainSound | Item::TakeOut)));
        assert!(shown(true, 2).contains(&(Item::OneLane, true)) && shown(true, 1).contains(&(Item::OneLane, false)));
        assert!(shown(true, 2).contains(&(Item::TakeOut, false)), "an ordinary drum is in no group");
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
        assert!(enabled(&lanes, 0, Ctx { drum_view: true, ..ctx }).contains(&Item::ReplaceSample));
        assert!(!enabled(&lanes, 0, Ctx { drum_view: true, ..ctx }).contains(&Item::Clone), "Drums view adds no lanes");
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

    #[test]
    fn adjacent_for_move_allows_loose_files_and_blocks_crossing_from_folder() {
        let rows = vec![row(0, "c", Some("drum"), false), row(1, "kick.wav", None, false), row(2, "snare.wav", None, false)];
        let header = vec![HeaderRow::Folder { group: "drum".into(), count: 1 }, HeaderRow::Lane(0), HeaderRow::Lane(1), HeaderRow::Lane(2)];
        let lanes = Lanes { rows, header, ..Default::default() };
        assert_eq!(adjacent_for_move(&lanes, 1, -1, false), None, "cannot cross from loose files into drum folder");
        assert_eq!(adjacent_for_move(&lanes, 1, 1, false), Some(2));
        assert_eq!(adjacent_for_move(&lanes, 2, -1, false), Some(1));
        assert_eq!(adjacent_for_move(&lanes, 2, 1, false), None);
    }

    #[test]
    fn open_menu_closes_and_consumes_escape() {
        use eframe::egui;
        let lanes = sample();
        let map = std::path::PathBuf::from("test.osu");
        let rules = Ctx { lane_count: 4, ..Default::default() };
        let mut menu = LaneMenu { open: Some((Target { map: map.clone(), source_key: "a".into() }, egui::pos2(20.0, 20.0))), ..Default::default() };
        let ctx = egui::Context::default();
        let frame =
            |events| egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))), events, ..Default::default() };
        ctx.run_pass(frame(Vec::new()), |ctx| {
            assert!(menu.show(ctx, &lanes, &rules, Some(&map)).is_none());
        })
        .textures_delta
        .clear();
        assert!(menu.open.is_some());
        let esc = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        let mut escape_remaining = true;
        ctx.run_pass(frame(vec![esc]), |ctx| {
            assert!(menu.show(ctx, &lanes, &rules, Some(&map)).is_none());
            escape_remaining = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        })
        .textures_delta
        .clear();
        assert!(menu.open.is_none());
        assert!(!escape_remaining, "Escape must be consumed by the closing menu");
    }

    #[test]
    fn rename_dialog_enter_submits_and_escape_cancels_and_map_change_closes() {
        use eframe::egui;
        let scratch = dawsu_test_support::Scratch::new("native-lane-rename");
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(&map, "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n").unwrap();
        let mut app = dawsu_application::Application::with_data_root(scratch.path("data"));
        app.request_open(map.clone());
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let doc_path = app.document().unwrap().path.clone();
        let target = Target { map: doc_path, source_key: "normal-hitnormal".into() };
        let mut menu =
            LaneMenu { rename: Some((target.clone(), "Skin|normal-hitnormal".into(), "normal-hitnormal".into(), "Kick".into())), ..Default::default() };
        let ctx = egui::Context::default();
        let frame =
            |events| egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))), events, ..Default::default() };
        ctx.run_pass(frame(Vec::new()), |ctx| {
            assert_eq!(menu.dialogs(ctx, &mut app), (None, None));
        })
        .textures_delta
        .clear();
        assert!(menu.rename.is_some());
        let enter = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        let mut out = (None, None);
        ctx.run_pass(frame(vec![enter]), |ctx| {
            out = menu.dialogs(ctx, &mut app);
        })
        .textures_delta
        .clear();
        assert_eq!(out.0, Some((target.clone(), "Skin|normal-hitnormal".into(), Some("Kick".into()))));
        assert!(menu.rename.is_none());

        menu.rename = Some((target.clone(), "Skin|normal-hitnormal".into(), "normal-hitnormal".into(), "Snare".into()));
        ctx.run_pass(frame(Vec::new()), |ctx| {
            let _ = menu.dialogs(ctx, &mut app);
        })
        .textures_delta
        .clear();
        let esc = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        let mut esc_remaining = true;
        ctx.run_pass(frame(vec![esc.clone()]), |ctx| {
            out = menu.dialogs(ctx, &mut app);
            esc_remaining = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        })
        .textures_delta
        .clear();
        assert_eq!(out, (None, None));
        assert!(menu.rename.is_none());
        assert!(!esc_remaining, "Escape must be consumed by the Rename modal");

        // Lane colour modal keeps itself open when Escape dismisses an inner popup (e.g. custom colour picker).
        menu.colour = Some((target.map.clone(), vec!["Skin|normal-hitnormal".into()], "Normal".into()));
        let popup_id = egui::Id::unique("test-colour-picker-popup");
        ctx.run_pass(frame(Vec::new()), |ctx| {
            egui::Popup::open_id(ctx, popup_id);
            let _ = menu.dialogs(ctx, &mut app);
        })
        .textures_delta
        .clear();
        assert!(egui::Popup::is_id_open(&ctx, popup_id));
        ctx.run_pass(frame(vec![esc.clone()]), |ctx| {
            let _ = menu.dialogs(ctx, &mut app);
        })
        .textures_delta
        .clear();
        assert!(menu.colour.is_some(), "Escape with colour picker popup open must not close Lane colour modal");
        egui::Popup::close_id(&ctx, popup_id);

        // Lane colour and Delete modals also render in chrome::modal_frame and consume Escape.
        ctx.run_pass(frame(Vec::new()), |ctx| {
            let _ = menu.dialogs(ctx, &mut app);
        })
        .textures_delta
        .clear();
        assert!(menu.colour.is_some());
        let mut colour_esc_remaining = true;
        ctx.run_pass(frame(vec![esc.clone()]), |ctx| {
            let _ = menu.dialogs(ctx, &mut app);
            colour_esc_remaining = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        })
        .textures_delta
        .clear();
        assert!(menu.colour.is_none());
        assert!(!colour_esc_remaining, "Escape must be consumed by the Lane colour modal");

        menu.delete = Some((target.clone(), "Normal".into(), 2));
        ctx.run_pass(frame(Vec::new()), |ctx| {
            let _ = menu.dialogs(ctx, &mut app);
        })
        .textures_delta
        .clear();
        assert!(menu.delete.is_some());
        let mut delete_esc_remaining = true;
        ctx.run_pass(frame(vec![esc]), |ctx| {
            out = menu.dialogs(ctx, &mut app);
            delete_esc_remaining = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        })
        .textures_delta
        .clear();
        assert_eq!(out, (None, None));
        assert!(menu.delete.is_none());
        assert!(!delete_esc_remaining, "Escape must be consumed by the Delete modal");

        let other_map = scratch.path("Other.osu");
        menu.rename = Some((Target { map: other_map.clone(), source_key: "a".into() }, "k".into(), "d".into(), "x".into()));
        menu.colour = Some((other_map.clone(), vec!["k".into()], "d".into()));
        menu.delete = Some((Target { map: other_map, source_key: "a".into() }, "d".into(), 1));
        ctx.run_pass(frame(Vec::new()), |ctx| {
            let _ = menu.dialogs(ctx, &mut app);
        })
        .textures_delta
        .clear();
        assert!(!menu.modal(), "all lane modals must close on map switch");
    }

    #[test]
    fn move_group_order_reorders_contiguous_and_non_contiguous_blocks() {
        let s = |list: &[&str]| list.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
        let saved = s(&["a", "b", "c", "d"]);
        let old = s(&["a", "b", "c", "d", "hidden"]);

        // Contiguous block [a, b] moved after d.
        assert_eq!(move_group_order(&saved, &old, &s(&["a", "b"]), "d", 1), Some(s(&["c", "d", "a", "b", "hidden"])));
        // Contiguous block [c, d] moved before a.
        assert_eq!(move_group_order(&saved, &old, &s(&["c", "d"]), "a", -1), Some(s(&["c", "d", "a", "b", "hidden"])));
        // Non-contiguous block [a, c] moved before d collapses in saved relative order.
        assert_eq!(move_group_order(&saved, &old, &s(&["c", "a"]), "d", -1), Some(s(&["b", "a", "c", "d", "hidden"])));
        // Non-contiguous block [a, c] moved before b.
        assert_eq!(move_group_order(&saved, &old, &s(&["a", "c"]), "b", -1), Some(s(&["a", "c", "b", "d", "hidden"])));
        // Target inside moving set or empty moving set is rejected.
        assert_eq!(move_group_order(&saved, &old, &s(&["a", "b"]), "a", 1), None);
        assert_eq!(move_group_order(&saved, &old, &[], "d", 1), None);
    }
}
