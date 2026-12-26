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
mod tests {
    use super::*;
    use crate::SongsIndexCache;
    use crate::songs_filter::filter_tests::fixture;
    use crate::songs_filter::{GroupMode, SortMode};
    use dawsu_test_support::Scratch;

    #[test]
    fn every_sort_group_and_mode_lists_the_selected_cards() {
        let index = fixture();
        let sorts = [SortMode::Artist, SortMode::Title, SortMode::Bpm, SortMode::Length, SortMode::Difficulty];
        let groups = [GroupMode::None, GroupMode::Artist, GroupMode::Difficulty, GroupMode::MyMaps];
        for query in ["", "ghost", "stars>5", "nothing like this", "ranked>2020"] {
            for (sort, group) in sorts.iter().flat_map(|s| groups.iter().map(move |g| (*s, *g))) {
                for mode in [None, Some(0), Some(1)] {
                    let opts = SongsFilterOptions { sort, group, mode, ..SongsFilterOptions::default() };
                    let selected = index.select(query, &opts, &[], 0);
                    let list = SongsList::new(index.clone(), query, &opts, &[], 0);
                    // Each row: its folder, then (version, shown, stars), the shown ones first.
                    let expected = selected.cards.iter().map(|card| {
                        let set = &index.mapsets[card.set];
                        let hidden = (0..set.entry.diffs.len()).filter(|i| !card.diffs.contains(i)).map(|i| (i, false));
                        let diffs = card.diffs.iter().map(|&i| (i, true)).chain(hidden).map(|(i, shown)| {
                            let diff = &set.entry.diffs[i];
                            (diff.version.as_str(), shown, set.diff_stats[i].stars[usize::from(diff.mode)])
                        });
                        (set.entry.folder.as_str(), diffs.collect::<Vec<_>>())
                    });
                    let found = list
                        .rows()
                        .map(|row| (row.entry().folder.as_str(), row.difficulties().map(|d| (d.entry.version.as_str(), d.shown, d.stars)).collect::<Vec<_>>()));
                    assert_eq!(found.collect::<Vec<_>>(), expected.collect::<Vec<_>>(), "{query:?} {opts:?}");
                    assert_eq!(
                        (list.len(), &list.groups, &list.open_group, &list.skipped, list.needs_osu_db),
                        (selected.cards.len(), &selected.groups, &selected.open_group, &selected.skipped, selected.needs_osu_db),
                        "{query:?} {opts:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_row_has_length_and_bpm_from_osu_db_only() {
        let mut index = fixture();
        // Its first difficulty is the shorter one (120,000 ms), and slower here.
        let set = &mut Arc::make_mut(&mut index).mapsets[1];
        assert_eq!(set.entry.diffs[0].version, "7K Another");
        set.diff_stats[0].bpm = 111.11;
        let list = SongsList::new(index, "", &SongsFilterOptions::default(), &[], 0);
        let dive = list.row(1).unwrap();
        assert_eq!((dive.entry().title.as_str(), dive.length_ms(), dive.bpm()), ("Freedom Dive", Some(260_000.0), Some(222.22)));
        assert_eq!(dive.folder_path(), PathBuf::from("Songs").join("42000 xi - Freedom Dive"));
        let local = list.rows().last().unwrap();
        assert_eq!((local.entry().title.as_str(), local.length_ms(), local.bpm()), ("Local", None, None));
        assert!(list.row(list.len()).is_none());
    }

    #[test]
    fn twenty_thousand_mapsets_are_found_without_copying_one_or_looking_at_a_file() {
        let mut index = fixture();
        let set = index.mapsets[0].clone();
        Arc::make_mut(&mut index).mapsets = (0..20_000)
            .map(|i| {
                let mut set = set.clone();
                set.entry.folder = format!("{i} Camellia - Ghost");
                set
            })
            .collect();
        let list = SongsList::new(index.clone(), "ghost", &SongsFilterOptions::default(), &[], 0);
        assert_eq!(list.len(), 20_000, "none of these files exists");
        assert!(list.rows().zip(&index.mapsets).all(|(row, set)| std::ptr::eq(row.entry(), &set.entry)));
    }

    #[test]
    fn the_cache_shares_one_index_between_searches() {
        let scratch = Scratch::new("songs-list-cache");
        let songs = scratch.path("Songs");
        std::fs::create_dir_all(songs.join("1 A - T")).unwrap();
        std::fs::write(songs.join("1 A - T").join("Map.osu"), "[Metadata]\nArtist:A\nTitle:T\nVersion:Hard\n").unwrap();
        let cache = SongsIndexCache::new(scratch.path("data"));
        let all = cache.list(&songs, "", false, &SongsFilterOptions::default());
        let one = cache.list(&songs, "title=t", false, &SongsFilterOptions::default());
        assert_eq!((all.len(), one.len()), (1, 1));
        assert!(std::ptr::eq(all.index(), one.index()));
        assert_eq!(all.row(0).unwrap().folder_path(), songs.join("1 A - T"));
        assert_eq!((all.index().mapsets.len(), all.index().total_diffs), (1, 1));
    }
}
