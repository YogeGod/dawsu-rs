//! Drum row colors for [`crate::drum_view`]: a row's own color, each instrument keeping its
//! color when another drum map takes its place (another preset, a rebuild), and the lane color
//! controls of a Drums view lane setting its instrument's color.

use super::{DrumMapAction, DrumView, current_mapset};
use crate::Application;
use crate::view::SceneSnapshot;
use dawsu_hitsounding::colors::normalize_hex_color;
use dawsu_hitsounding::drums::{DrumMap, DrumRow, carry_row_colors, instrument_key};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Per difficulty: the rows that had their own color in an earlier drum map, so an instrument's
/// color comes back after a drum map without that instrument was in between. Kept while the
/// editor runs.
pub(crate) type ColorMemory = HashMap<PathBuf, Vec<DrumRow>>;

/// Sets a row's own color, or clears it (`None`: the row shows its kind's standard color).
pub(crate) fn set_row_color(preset: &mut DrumMap, row_index: usize, color: Option<&str>) -> Result<(), String> {
    let color = match color {
        Some(raw) => Some(normalize_hex_color(raw).ok_or("A color is written #rrggbb.")?),
        None => None,
    };
    preset.rows.get_mut(row_index).ok_or("That drum row does not exist.")?.color = color;
    Ok(())
}

impl DrumView {
    /// The difficulty's drum map before an action, for [`DrumView::carry_colors`].
    pub(super) fn map_before(&self, app: &Application) -> Option<DrumMap> {
        app.document().and_then(|d| self.kit_for(d)).map(|kit| kit.preset.clone())
    }

    /// After an action that put another drum map in place: its rows take the colors `before`
    /// gave the same instruments, else the colors remembered for the difficulty
    /// ([`DrumView::remember_colors`]). A map that took a color is kept for the difficulty, so
    /// the session file saves it.
    pub(super) fn carry_colors(&mut self, app: &Application, expected_map: &Path, before: Option<&DrumMap>) {
        // Row edits pass no `before`: a cleared color must not come back from the memory.
        let Some(before) = before else { return };
        let Ok(folder) = current_mapset(app, expected_map).map(Path::to_path_buf) else { return };
        let old = self.remember_colors(expected_map, before);
        if old.rows.iter().all(|r| r.color.is_none()) {
            return;
        }
        // Runs after every action that is not a row edit; on an unchanged map it changes nothing.
        // A reloaded map (same ids, fresh rows) takes the colors back too.
        let Some(kit) = self.kit_for_mut(expected_map, &folder) else { return };
        let mut preset = kit.preset.clone();
        carry_row_colors(&old, &mut preset);
        if preset != kit.preset {
            kit.preset = preset;
            self.promote_to_per_diff(expected_map, &folder);
            self.bump_revision();
        }
    }

    /// Updates the difficulty's color memory with the instruments of `before` (their colors, or
    /// no color when it was cleared) and returns the rows a new drum map takes colors from:
    /// `before`'s rows, then the remembered instruments `before` does not have.
    pub(super) fn remember_colors(&mut self, expected_map: &Path, before: &DrumMap) -> DrumMap {
        let memory = self.color_memory.entry(expected_map.to_path_buf()).or_default();
        let keys: HashSet<_> = before.rows.iter().map(instrument_key).collect();
        memory.retain(|m| !keys.contains(&instrument_key(m)));
        let mut rows = before.rows.clone();
        rows.extend(memory.iter().cloned());
        memory.extend(before.rows.iter().filter(|r| r.color.is_some()).cloned());
        DrumMap { id: String::new(), name: String::new(), rows, audio: Vec::new() }
    }

    /// A lane color control's pick (Ctrl+Alt+wheel, lane menu, color popover, Reset) for the
    /// lanes with these color keys (`SceneLane::colour_key`). On a Drums view lane of a drum row
    /// it sets the instrument's own color (`None`: back to its standard color), the color that
    /// lane shows; anywhere else it sets the lanes' osu! lane color.
    pub fn set_lanes_color(&mut self, app: &mut Application, scene: Option<&SceneSnapshot>, keys: &[String], color: Option<&str>) -> Result<(), String> {
        let row = scene.and_then(|scene| self.drum_row_of_colour_keys(app, scene, keys));
        let map = app.document().map(|d| d.path.clone());
        match (row, map) {
            (Some(row_index), Some(map)) => self.apply_action_and_sync(app, &map, DrumMapAction::SetRowColor { row_index, color: color.map(str::to_string) }),
            _ => app.set_lanes_color(keys, color).map(|_| ()),
        }
    }

    /// The drum row whose Drums view lane has exactly the lanes with these color keys, while the
    /// Drums view is on.
    fn drum_row_of_colour_keys(&self, app: &Application, scene: &SceneSnapshot, keys: &[String]) -> Option<usize> {
        if keys.is_empty() {
            return None;
        }
        let lane_keys: Vec<(String, String)> = scene.lanes.iter().map(|l| (l.key.clone(), l.source_key.clone())).collect();
        let decorated = self.build_decorated_view(app, Some((scene.lane_order.as_slice(), lane_keys.as_slice())))?;
        if !decorated.drum_view.enabled {
            return None;
        }
        let wanted: HashSet<&str> = keys.iter().map(String::as_str).collect();
        decorated.drum_rows?.into_iter().find_map(|drum| {
            let members = if drum.rows.is_empty() { drum.row.into_iter().collect() } else { drum.rows };
            let colour_keys: HashSet<&str> = members.iter().filter_map(|&m| scene.lanes.get(m)).map(|l| l.colour_key.as_str()).collect();
            drum.drum_row_index.filter(|_| colour_keys == wanted)
        })
    }
}
