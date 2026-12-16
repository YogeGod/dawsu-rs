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
    /// lanes with these color keys (`SceneLane::colour_key`; one lane, or several picked lanes).
    /// Each Drums view lane of a drum row among them takes the color as its instrument's own
    /// color (`None`: its own color is cleared), the color that lane shows; the other lanes take
    /// it as their osu! lane color. A drum row's osu! lane color is never changed here: the
    /// Hitsounds view and the other drum rows on that osu! lane keep it. Every lane is tried; the
    /// first error is returned.
    pub fn set_lanes_color(&mut self, app: &mut Application, scene: Option<&SceneSnapshot>, keys: &[String], color: Option<&str>) -> Result<(), String> {
        let (rows, rest) = match scene {
            Some(scene) => self.drum_rows_of_colour_keys(app, scene, keys),
            None => (Vec::new(), keys.to_vec()),
        };
        let mut first_error = None;
        if let Some(map) = app.document().map(|d| d.path.clone()) {
            for row_index in rows {
                if let Err(err) = self.apply_action_and_sync(app, &map, DrumMapAction::SetRowColor { row_index, color: color.map(str::to_string) }) {
                    first_error.get_or_insert(err);
                }
            }
        }
        if !rest.is_empty()
            && let Err(err) = app.set_lanes_color(&rest, color)
        {
            first_error.get_or_insert(err);
        }
        first_error.map_or(Ok(()), Err)
    }

    /// When the lanes with these color keys are the Drums view lanes of drum rows (a lane color
    /// control there sets the instrument's color, [`DrumView::set_lanes_color`]): the first such
    /// row's own color (`None`: it shows its standard color). `None` on any other lanes.
    pub fn instrument_color_of_colour_keys(&self, app: &Application, scene: Option<&SceneSnapshot>, keys: &[String]) -> Option<Option<String>> {
        let (rows, rest) = self.drum_rows_of_colour_keys(app, scene?, keys);
        if !rest.is_empty() {
            return None;
        }
        let row = *rows.first()?;
        let kit = self.kit_for(app.document()?)?;
        Some(kit.preset.rows.get(row)?.color.clone())
    }

    /// The color currently shown for drum row `row_index` in the open difficulty's active drum map
    /// (its own color, else its kind's standard color), or `None` when no such active row exists.
    pub fn row_shown_color(&self, app: &Application, row_index: usize) -> Option<String> {
        self.active_map(app)?.rows.get(row_index).map(|row| row.shown_color().to_owned())
    }

    /// Sets or clears drum row `row_index`'s own instrument color (`None`: its standard color) on
    /// the open difficulty's drum map, promoting a built-in/auto-detected mapset kit to per-diff
    /// and persisting it.
    pub fn set_row_color_by_index(&mut self, app: &mut Application, row_index: usize, color: Option<&str>) -> Result<(), String> {
        let map = app.document().ok_or("Open a difficulty first.")?.path.clone();
        self.apply_action_and_sync(app, &map, DrumMapAction::SetRowColor { row_index, color: color.map(str::to_string) })
    }

    /// The drum rows whose Drums view lanes overlap the lanes with these color keys (while the
    /// Drums view is on), and the keys left over for the osu! lane color. Matching any member key
    /// ensures merged multi-lane drum rows still resolve to their instrument even when a caller
    /// passes a single member's color key, without leaking sibling keys into `rest`.
    fn drum_rows_of_colour_keys(&self, app: &Application, scene: &SceneSnapshot, keys: &[String]) -> (Vec<usize>, Vec<String>) {
        let lane_keys: Vec<(String, String)> = scene.lanes.iter().map(|l| (l.key.clone(), l.source_key.clone())).collect();
        let drum_rows = self
            .build_decorated_view(app, Some((scene.lane_order.as_slice(), lane_keys.as_slice())))
            .filter(|d| d.drum_view.enabled)
            .and_then(|d| d.drum_rows)
            .unwrap_or_default();
        let wanted: HashSet<&str> = keys.iter().map(String::as_str).collect();
        let mut taken: HashSet<&str> = HashSet::new();
        let mut rows = Vec::new();
        for drum in &drum_rows {
            let Some(index) = drum.drum_row_index else { continue };
            let members = if drum.rows.is_empty() { drum.row.into_iter().collect() } else { drum.rows.clone() };
            let colour_keys: HashSet<&str> = members.iter().filter_map(|&m| scene.lanes.get(m)).map(|l| l.colour_key.as_str()).collect();
            if !colour_keys.is_empty() && colour_keys.iter().any(|&k| wanted.contains(k)) {
                rows.push(index);
                taken.extend(colour_keys);
            }
        }
        let rest = keys.iter().filter(|k| !taken.contains(k.as_str())).cloned().collect();
        (rows, rest)
    }
}
