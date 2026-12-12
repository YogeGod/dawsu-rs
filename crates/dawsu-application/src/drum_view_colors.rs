//! Drum row colors for [`crate::drum_view`]: a row's own color, and each instrument keeping its
//! color when another drum map takes its place (another preset, a rebuild).

use super::{DrumView, current_mapset};
use crate::Application;
use dawsu_hitsounding::colors::normalize_hex_color;
use dawsu_hitsounding::drums::{DrumMap, carry_row_colors};
use std::path::Path;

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
    /// gave the same instruments ([`carry_row_colors`]). A map that took a color is kept for the
    /// difficulty, so the session file saves it.
    pub(super) fn carry_colors(&mut self, app: &Application, expected_map: &Path, before: Option<&DrumMap>) {
        let Some(before) = before.filter(|b| b.rows.iter().any(|r| r.color.is_some())) else { return };
        let Ok(folder) = current_mapset(app, expected_map).map(Path::to_path_buf) else { return };
        // Runs after every action that is not a row edit; on an unchanged map it changes nothing.
        // A reloaded map (same ids, fresh rows) takes the colors back too.
        let Some(kit) = self.kit_for_mut(expected_map, &folder) else { return };
        let mut preset = kit.preset.clone();
        carry_row_colors(before, &mut preset);
        if preset != kit.preset {
            kit.preset = preset;
            self.promote_to_per_diff(expected_map, &folder);
            self.bump_revision();
        }
    }
}
