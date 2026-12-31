//! Every mapset a search found, for a list that draws only the rows on screen. The rows share the
//! index, so a search copies no mapset however many match, and no file is looked at: a difficulty
//! osu!.db still lists may be gone from disk. Whoever reads the mapset's folder finds that out.

use crate::songs_filter::{Card, Collection, CollectionSummary, GroupSummary, SongsFilterOptions, aggregate_max, native_stars};
use crate::songs_index::{DiffStats, IndexedMapset, SongDiffEntry, SongMapsetEntry, SongsIndex};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone)]
pub struct SongsList {
    index: Arc<SongsIndex>,
    cards: Vec<Card>,
    pub groups: Vec<GroupSummary>,
    pub open_group: Option<String>,
    pub collections: Vec<CollectionSummary>,
    /// Search keywords osu!stable cannot back.
    pub skipped: Vec<String>,
    /// A map stats filter leaves out 0, but no osu!.db was found, so every stats value is 0.
    pub needs_osu_db: bool,
}

/// One mapset of the list, in the open group when grouping.
#[derive(Clone, Copy)]
pub struct SongRow<'a> {
    index: &'a SongsIndex,
    set: &'a IndexedMapset,
    shown: &'a [usize],
}

/// One difficulty of a row.
#[derive(Clone, Copy)]
pub struct SongRowDiff<'a> {
    pub entry: &'a SongDiffEntry,
    pub stats: &'a DiffStats,
    /// The difficulty's own-mode star rating (0 when osu! has not rated it).
    pub stars: f64,
    /// Passes the current filters.
    pub shown: bool,
}

impl SongsList {
    /// `now` (unix ms) is for `lastplayed` and the date groups.
    pub(crate) fn new(index: Arc<SongsIndex>, query: &str, filters: &SongsFilterOptions, collections: &[Collection], now: i64) -> Self {
        let found = index.select(query, filters, collections, now);
        Self {
            cards: found.cards,
            groups: found.groups,
            open_group: found.open_group,
            collections: collections.iter().map(|c| CollectionSummary { name: c.name.clone(), count: c.md5s.len() }).collect(),
            skipped: found.skipped,
            needs_osu_db: found.needs_osu_db,
            index,
        }
    }

    pub fn len(&self) -> usize {
        self.cards.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    pub fn row(&self, at: usize) -> Option<SongRow<'_>> {
        let card = self.cards.get(at)?;
        Some(SongRow { index: &self.index, set: self.index.mapsets.get(card.set)?, shown: &card.diffs })
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = SongRow<'_>> {
        self.cards.iter().map(|card| SongRow { index: &self.index, set: &self.index.mapsets[card.set], shown: &card.diffs })
    }

    /// The whole index the rows share: totals, source and player name.
    pub fn index(&self) -> &SongsIndex {
        &self.index
    }
}

impl<'a> SongRow<'a> {
    /// Title, artist, creator and the rest of what the index knows of the set.
    pub fn entry(&self) -> &'a SongMapsetEntry {
        &self.set.entry
    }

    pub fn folder_path(&self) -> PathBuf {
        self.index.songs_dir.join(&self.set.entry.folder)
    }

    /// The shown difficulties in card order (by mode, then stars), then the set's other ones.
    pub fn difficulties(&self) -> impl Iterator<Item = SongRowDiff<'a>> {
        let (set, shown) = (self.set, self.shown);
        let others = (0..set.entry.diffs.len()).filter(move |i| !shown.contains(i));
        shown.iter().map(|&i| (i, true)).chain(others.map(|i| (i, false))).map(move |(i, shown)| {
            let (entry, stats) = (&set.entry.diffs[i], &set.diff_stats[i]);
            SongRowDiff { entry, stats, stars: native_stars(entry.mode, stats), shown }
        })
    }

    /// The set's longest difficulty, as the Length sort takes it. `None` without osu!.db.
    pub fn length_ms(&self) -> Option<f64> {
        aggregate_max(self.set, |stats| stats.length_ms).filter(|ms| ms.is_finite() && *ms > 0.0)
    }

    /// The set's highest BPM, as the BPM sort takes it. `None` without osu!.db.
    pub fn bpm(&self) -> Option<f64> {
        aggregate_max(self.set, |stats| stats.bpm).filter(|bpm| bpm.is_finite() && *bpm > 0.0)
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-songs/unit/songs_list.rs"]
mod tests;
