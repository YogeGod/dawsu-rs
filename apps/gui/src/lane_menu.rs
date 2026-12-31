//! The lane header's right-click menu: its items in order, which are enabled, its dialogs, and the
//! pure parts of moving and renaming a lane.

use crate::lanes::HeaderRow;
use crate::timeline::Lanes;
use dawsu_application::{drum_view::DrumView, view::SceneSnapshot};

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
            // A sound of an unfolded drum: its main lane or one under it.
            let sound = lane.piece.is_some() && !lane.is_folded_piece();
            let on = match item {
                Item::Rename => !lane.colour_key.is_empty() && !ctx.drum_view,
                Item::MoveUp => adjacent_for_move(lanes, row, -1, ctx.drum_view).is_some(),
                Item::MoveDown => adjacent_for_move(lanes, row, 1, ctx.drum_view).is_some(),
                Item::EditSample => true,
                Item::ReplaceSample => lane.can_replace,
                Item::Clone => lane.can_replace && !ctx.drum_view,
                Item::Colour => !lane.colour_key.is_empty(),
                Item::AddLayer => lane.can_add_layer,
                Item::Alternate => ctx.selection >= 2 && lanes.below(row).is_some_and(|below| below < ctx.lane_count),
                Item::AddLane => true,
                Item::Delete => lane.remove == Some(true),
                Item::OneLane => ctx.picked_drums > 1,
                Item::MainSound => sound && lane.layer,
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

/// `LaneLayout::normalise`'s rules: trimmed, no control characters, at most 120 characters; `None`
/// (back to the sample's own name) when blank or equal to `default_name`.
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
#[path = "../../../tests/apps/gui/unit/lane_menu.rs"]
mod tests;
