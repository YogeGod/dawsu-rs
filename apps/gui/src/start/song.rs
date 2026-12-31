//! One song of the list as it is drawn: what the Songs index knows of it, and what reading its
//! folder found.

use super::recent_map_name;
use dawsu_application::mapset_overview::{DiffSummary, RowStatus, Tier, order_rows, rounded_stars, sr_tier};
use dawsu_application::mapset_peek::{MapState, MapsetPeek, hitsound_difficulty};
use dawsu_application::project_file::is_project_file;
use dawsu_application::songs_list::SongRow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The song after its last hit, as the editor counts a song it has not decoded (`Document::duration_ms`).
const AFTER_LAST_HIT_MS: f64 = 2000.0;

/// A difficulty the index knows.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Known {
    pub(super) path: PathBuf,
    pub(super) version: String,
    pub(super) mode: u8,
    /// 0 when osu! has not rated it.
    pub(super) stars: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Facts {
    pub(super) folder: PathBuf,
    pub(super) title: String,
    pub(super) artist: String,
    pub(super) creator: String,
    pub(super) bpm: Option<f64>,
    pub(super) length_ms: Option<f64>,
    pub(super) difficulties: Vec<Known>,
}

impl Facts {
    /// Once the folder is read, only the difficulties that are still in it.
    pub(super) fn of(row: &SongRow<'_>, peek: Option<&MapsetPeek>) -> Self {
        let entry = row.entry();
        let difficulties = row.difficulties();
        let title = if entry.title.trim().is_empty() { entry.folder.clone() } else { entry.title.clone() };
        Self {
            folder: row.folder_path(),
            title,
            artist: entry.artist.clone(),
            creator: entry.creator.clone(),
            bpm: row.bpm(),
            length_ms: row.length_ms(),
            difficulties: difficulties
                .filter(|d| is_there(peek, Path::new(&d.entry.path)))
                .map(|d| Known { path: PathBuf::from(&d.entry.path), version: d.entry.version.clone(), mode: d.entry.mode, stars: d.stars })
                .collect(),
        }
    }

    /// Drops the difficulties that are no longer in the folder, once it is read.
    pub(super) fn keep_there(&mut self, peek: Option<&MapsetPeek>) {
        self.difficulties.retain(|d| is_there(peek, &d.path));
    }

    /// A `.dawsuhs` file, which stands in the list as a song of its own.
    pub(super) fn is_project(&self) -> bool {
        is_project_file(&self.folder)
    }

    /// A map the index does not know (outside the Songs folder): from its file name.
    pub(super) fn from_path(map: &Path) -> Self {
        if is_project_file(map) {
            let title = map.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            return Self { folder: map.to_path_buf(), title, artist: "dawsu! project".into(), ..Self::default() };
        }
        let (name, _) = recent_map_name(&map.to_string_lossy());
        let (artist, title) = name.split_once(" - ").map_or((String::new(), name.clone()), |(artist, title)| (artist.into(), title.into()));
        Self { folder: map.parent().map(Path::to_path_buf).unwrap_or_default(), title, artist, ..Self::default() }
    }

    /// "Artist · Mapper", or what is known of it.
    pub(super) fn byline(&self, peek: Option<&MapsetPeek>) -> String {
        let read = || peek.and_then(|p| p.rows.iter().map(|row| row.creator.trim()).find(|c| !c.is_empty())).unwrap_or_default();
        let creator = if self.creator.trim().is_empty() { read() } else { self.creator.trim() };
        [self.artist.trim(), creator].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
    }

    /// How long the song is, without decoding it: a guess.
    pub(super) fn length(&self, peek: Option<&MapsetPeek>) -> Option<f64> {
        let last_hit = || peek.and_then(|p| p.rows.iter().filter_map(|row| row.hits.last()).map(|hit| hit.0).max_by(f64::total_cmp));
        self.length_ms.or_else(|| last_hit().map(|ms| ms + AFTER_LAST_HIT_MS)).filter(|ms| ms.is_finite() && *ms > 0.0)
    }

    /// The ratings by path, for the difficulties that were read. The index and the folder can
    /// spell one path in two ways, so they meet at the file name.
    pub(super) fn stars(&self, rows: &[DiffSummary]) -> HashMap<PathBuf, Option<f64>> {
        let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().to_lowercase());
        let known: HashMap<_, f64> = self.difficulties.iter().filter(|d| d.stars > 0.0).map(|d| (name(&d.path), d.stars)).collect();
        rows.iter().map(|row| (row.path.clone(), known.get(&name(&row.path)).copied())).collect()
    }

    /// osu!'s song list has this difficulty (with or without a rating).
    pub(super) fn lists(&self, map: &Path) -> bool {
        self.difficulties.iter().any(|d| same_name(&d.path, map))
    }

    /// The colors of the difficulty bars on a closed row, easiest first. `true`: a mode dawsu!
    /// cannot open.
    pub(super) fn bars(&self, peek: Option<&MapsetPeek>) -> Vec<(Tier, bool)> {
        if self.difficulties.is_empty() {
            let rows = peek.map_or(&[][..], |p| &p.rows[..]);
            return rows.iter().map(|row| (Tier::Unrated, matches!(row.status, RowStatus::UnsupportedMode { .. }))).collect();
        }
        let mut known: Vec<&Known> = self.difficulties.iter().collect();
        known.sort_by(|a, b| a.stars.total_cmp(&b.stars));
        known.iter().map(|d| (sr_tier(Some(d.stars)), !matches!(d.mode, 0 | 2))).collect()
    }
}

/// One file, as the index and the folder spell it.
fn same_name(a: &Path, b: &Path) -> bool {
    match (a.file_name(), b.file_name()) {
        (Some(a), Some(b)) => a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase(),
        _ => false,
    }
}

/// `false` once the folder is read and the file is not in it.
pub(super) fn is_there(peek: Option<&MapsetPeek>, map: &Path) -> bool {
    peek.is_none_or(|p| p.progress.state == MapState::Checking || p.rows.iter().any(|row| same_name(&row.path, map)))
}

/// The folder was read and has no difficulty: it was deleted or moved.
pub(super) fn is_gone(peek: Option<&MapsetPeek>) -> bool {
    peek.is_some_and(|p| p.progress.state != MapState::Checking && p.rows.is_empty())
}

/// The difficulty the open song's picture, waveform and preview point come from: the one that
/// "Open mapset" opens, once it is read.
pub(super) fn source(peek: Option<&MapsetPeek>, to_open: Option<&Path>) -> Option<PathBuf> {
    let peek = peek?;
    let ready = |row: &&DiffSummary| row.status == RowStatus::Ready;
    let opened = to_open.and_then(|path| peek.rows.iter().filter(ready).find(|row| same_name(&row.path, path)));
    let done = peek.progress.state != MapState::Checking;
    opened.or_else(|| peek.rows.iter().filter(|_| done).min_by_key(|row| (row.status != RowStatus::Ready, &row.path))).map(|row| row.path.clone())
}

/// The difficulties in the order the Overview shows them: the main one first.
pub(super) fn ordered(rows: &[DiffSummary], stars: &HashMap<PathBuf, Option<f64>>) -> Vec<DiffSummary> {
    let mut rows = rows.to_vec();
    order_rows(&mut rows, stars);
    if let Some(at) = main_difficulty(&rows).and_then(|main| rows.iter().position(|row| row.path == main)) {
        rows[..=at].rotate_right(1);
    }
    rows
}

/// The hitsound difficulty with hits.
pub(super) fn main_difficulty(rows: &[DiffSummary]) -> Option<PathBuf> {
    hitsound_difficulty(rows).map(|row| row.path.clone())
}

/// What "Open mapset" opens: the hitsound difficulty (also when it has no hits yet), else the
/// hardest one dawsu! can edit (by stars, then by hits). Never one that could not be read. Before the folder is read: by name and
/// stars from the index.
pub(super) fn to_open(facts: &Facts, peek: Option<&MapsetPeek>) -> Option<PathBuf> {
    if let Some(peek) = peek.filter(|p| p.progress.state != MapState::Checking) {
        let stars = facts.stars(&peek.rows);
        let rated = |row: &DiffSummary| rounded_stars(stars.get(&row.path).copied().flatten()).unwrap_or(0.0);
        let ready = peek.rows.iter().filter(|row| row.status == RowStatus::Ready);
        let empty = ready.clone().find(|row| super::is_hitsound_version(&row.version));
        let hardest = ready.max_by(|a, b| rated(a).total_cmp(&rated(b)).then(a.hits.len().cmp(&b.hits.len())).then(b.path.cmp(&a.path)));
        return main_difficulty(&peek.rows).or_else(|| empty.or(hardest).map(|row| row.path.clone()));
    }
    let standard = || facts.difficulties.iter().filter(|d| matches!(d.mode, 0 | 2));
    let named = standard().find(|d| super::is_hitsound_version(&d.version));
    named.or_else(|| standard().max_by(|a, b| a.stars.total_cmp(&b.stars))).map(|d| d.path.clone())
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/start/song.rs"]
mod tests;
