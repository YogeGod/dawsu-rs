//! How far a mapset's hitsounds are, from its difficulty rows. The one rule for the song list's
//! labels and its tabs.

use crate::desktop_services::is_hs_version_name;
use crate::mapset_overview::{DiffSummary, RowStatus};
use std::path::PathBuf;

/// This many playable moments after the last hitsound still count as done: a map often ends on a
/// few plain hits.
const PLAIN_ENDING: usize = 8;
/// A playable moment this close after the last hitsound is the same moment (Copy hitsounds'
/// default leniency).
const SAME_MOMENT_MS: f64 = 5.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MapState {
    /// Not every difficulty has been read yet.
    #[default]
    Checking,
    /// No osu!standard or osu!catch difficulty could be read, or the only hitsounds may be in a
    /// difficulty that could not be read (a mania hitsound difficulty, a broken or locked file).
    Unknown,
    NoHitsounds,
    Unfinished,
    Done,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapProgress {
    pub state: MapState,
    /// The difficulty the answer comes from: the hitsound difficulty, else the one with the most
    /// hitsounds. `None` when there are no hitsounds.
    pub from: Option<PathBuf>,
    pub last_hitsound_ms: Option<f64>,
    /// Playable moments after the last hitsound.
    pub moments_left: usize,
}

fn named_hitsounds(row: &DiffSummary) -> bool {
    // `DiffSummary::is_hs` also holds for every row without hits, so ask for the name alone.
    is_hs_version_name(&row.version, true)
}

/// The mapset's hitsound difficulty: by name among the rows that could be read and have hits, the
/// one with the most hits first.
pub fn hitsound_difficulty(rows: &[DiffSummary]) -> Option<&DiffSummary> {
    best(rows, |row| if named_hitsounds(row) { row.hits.len() } else { 0 })
}

/// The readable row with the highest score above 0; ties go to more hits, then the first path.
fn best(rows: &[DiffSummary], score: impl Fn(&DiffSummary) -> usize) -> Option<&DiffSummary> {
    let ready = rows.iter().filter(|row| row.status == RowStatus::Ready && score(row) > 0);
    ready.max_by(|a, b| score(a).cmp(&score(b)).then_with(|| a.hits.len().cmp(&b.hits.len())).then_with(|| b.path.cmp(&a.path)))
}

/// The answer for a mapset whose difficulties have all been read (never `Checking`).
///
/// "Playable moments" are those of the readable difficulty with the most of them, the hitsound
/// difficulty left out. Star ratings are not used, so the answer is the same without osu!.db.
pub fn map_progress(rows: &[DiffSummary]) -> MapProgress {
    let Some(from) = hitsound_difficulty(rows).or_else(|| best(rows, |row| row.sounds.hitsounds)) else {
        let hidden = rows.iter().any(|row| row.status != RowStatus::Ready && named_hitsounds(row));
        let readable = rows.iter().any(|row| row.status == RowStatus::Ready);
        let state = if hidden || !readable { MapState::Unknown } else { MapState::NoHitsounds };
        return MapProgress { state, ..MapProgress::default() };
    };
    let playable = best(rows, |row| if named_hitsounds(row) { 0 } else { row.hits.len() }).unwrap_or(from);
    let last = from.sounds.last_hitsound_ms;
    let moments_left = playable.hits.iter().filter(|hit| last.is_none_or(|last| hit.0 > last + SAME_MOMENT_MS)).count();
    MapProgress {
        state: if moments_left >= PLAIN_ENDING { MapState::Unfinished } else { MapState::Done },
        from: Some(from.path.clone()),
        last_hitsound_ms: last,
        moments_left,
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/mapset_peek/state.rs"]
mod tests;
