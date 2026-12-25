//! The instrument kind of a drum row (Kick, Snare, High Tom, Closed Hat, …): what the row's
//! standard color follows ([`crate::colors::drum_kind_color`]) and what a row's color is matched
//! on when the drum map changes. A row's kind defaults from its name, with the same word rules
//! as [`crate::drums::drum_family`], one step finer.

use crate::drums::{DrumMap, DrumRow};

pub use dawsu_foundation::drum_kind::DrumKind;

/// The drum map changed (another preset, a rebuild): each row of `new` without its own color
/// takes the color of the `old` row that plays the same instrument, the same kind and the same
/// name (case and outer spaces ignored). A row that has its own color keeps it.
///
/// The row with the same row id comes first (two rows with one name keep their own colors); it
/// counts only for the same instrument, as row ids can repeat by position between drum maps.
pub fn carry_row_colors(old: &DrumMap, new: &mut DrumMap) {
    let by_id = |row: &DrumRow| old.rows.iter().position(|o| o.id == row.id && instrument_key(o) == instrument_key(row));
    let claimed: Vec<usize> = new.rows.iter().filter_map(by_id).collect();
    let colors: Vec<Option<String>> = new
        .rows
        .iter()
        .map(|row| match by_id(row) {
            Some(same) => old.rows[same].color.clone(),
            None => old
                .rows
                .iter()
                .enumerate()
                .find(|(i, o)| o.color.is_some() && !claimed.contains(i) && instrument_key(o) == instrument_key(row))
                .and_then(|(_, o)| o.color.clone()),
        })
        .collect();
    for (row, color) in new.rows.iter_mut().zip(colors) {
        if row.color.is_none() {
            row.color = color;
        }
    }
}

/// What a row's color follows between drum maps: its kind and its name (case and outer spaces
/// ignored).
pub fn instrument_key(row: &DrumRow) -> (DrumKind, String) {
    (row.kind, row.name.trim().to_lowercase())
}
