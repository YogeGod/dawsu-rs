//! Every mapset a search found, for a list that draws only the rows on screen. The rows share the
//! index, so a search copies no mapset however many match, and no file is looked at: a difficulty
//! osu!.db still lists may be gone from disk. Whoever reads the mapset's folder finds that out.
//! `SongsIndex::search_on_disk` is the paged search that does check.

use crate::songs_filter::{Card, Collection, CollectionSummary, GroupSummary, SongsFilterOptions, aggregate_max, native_stars, now_ms};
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
    /// Its `matched` flag says nothing here: see `shown`.
    pub entry: &'a SongDiffEntry,
    pub stats: &'a DiffStats,
    /// The difficulty's own-mode star rating (0 when osu! has not rated it).
    pub stars: f64,
    /// Passes the current filters.
    pub shown: bool,
}

impl SongsList {
    pub(crate) fn new(index: Arc<SongsIndex>, query: &str, filters: &SongsFilterOptions, collections: &[Collection]) -> Self {
        let found = index.select(query, filters, collections, now_ms());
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
    use crate::songs_filter::{GroupMode, SortMode};
    use crate::songs_index::{TestSet, file_checks, test_index};
    use dawsu_test_support::Scratch;

    fn stats(mode: usize, stars: f64, bpm: f64, length_ms: f64) -> DiffStats {
        let mut stats = DiffStats { bpm, length_ms, ..DiffStats::default() };
        stats.stars[mode] = stars;
        stats
    }

    fn index() -> SongsIndex {
        test_index(
            vec![
                TestSet {
                    folder: "1 Camellia - Ghost",
                    artist: "Camellia",
                    title: "Ghost",
                    creator: "Monstrata",
                    set_id: 1,
                    diffs: vec![
                        ("Expert", 0, stats(0, 6.8, 220.0, 200_000.0)),
                        ("Oni", 1, stats(1, 4.5, 220.0, 201_000.0)),
                        ("Easy", 0, stats(0, 2.1, 110.0, 190_000.0)),
                    ],
                    ..TestSet::default()
                },
                TestSet {
                    folder: "2 xi - Freedom Dive",
                    artist: "xi",
                    title: "Freedom Dive",
                    creator: "Nakagawa-Kanon",
                    set_id: 2,
                    diffs: vec![("Four Dimensions", 0, stats(0, 7.4, 222.22, 260_000.0))],
                    ..TestSet::default()
                },
                TestSet {
                    folder: "Yoge - Local",
                    artist: "yoge",
                    title: "Local",
                    creator: "Yoge God",
                    set_id: -1,
                    diffs: vec![("Hitsounds", 0, DiffStats::default())],
                    ..TestSet::default()
                },
            ],
            "Yoge God",
        )
    }

    /// `(folder, [(version, shown, stars)])` per row.
    type Rows = Vec<(String, Vec<(String, bool, f64)>)>;

    #[test]
    fn finds_what_the_paged_search_finds_in_the_same_order() {
        let index = Arc::new(index());
        let sorts = [SortMode::Artist, SortMode::Title, SortMode::Bpm, SortMode::Length, SortMode::Difficulty];
        let groups = [GroupMode::None, GroupMode::Artist, GroupMode::Difficulty, GroupMode::MyMaps];
        for query in ["", "ghost", "stars>5", "nothing like this", "ranked>2020"] {
            for (sort, group) in sorts.iter().flat_map(|s| groups.iter().map(move |g| (*s, *g))) {
                for mode in [None, Some(0), Some(1)] {
                    let opts = SongsFilterOptions { sort, group, mode, ..SongsFilterOptions::default() };
                    let paged = index.filter(query, &opts, &[], usize::MAX);
                    let list = SongsList::new(index.clone(), query, &opts, &[]);
                    let expected: Rows =
                        paged.matches.iter().map(|m| (m.folder.clone(), m.diffs.iter().map(|d| (d.version.clone(), d.matched, d.stars)).collect())).collect();
                    let found: Rows = list
                        .rows()
                        .map(|r| (r.entry().folder.clone(), r.difficulties().map(|d| (d.entry.version.clone(), d.shown, d.stars)).collect()))
                        .collect();
                    assert_eq!(found, expected, "{query:?} {opts:?}");
                    assert_eq!(
                        (list.len(), &list.groups, &list.open_group, &list.skipped, list.needs_osu_db),
                        (paged.matching, &paged.groups, &paged.open_group, &paged.skipped, paged.needs_osu_db)
                    );
                }
            }
        }
    }

    #[test]
    fn a_row_has_length_and_bpm_from_osu_db_only() {
        let list = SongsList::new(Arc::new(index()), "", &SongsFilterOptions::default(), &[]);
        let ghost = list.row(0).unwrap();
        assert_eq!((ghost.entry().title.as_str(), ghost.length_ms(), ghost.bpm()), ("Ghost", Some(201_000.0), Some(220.0)));
        assert_eq!(ghost.folder_path(), PathBuf::from("Songs").join("1 Camellia - Ghost"));
        let local = list.rows().last().unwrap();
        assert_eq!((local.entry().title.as_str(), local.length_ms(), local.bpm()), ("Local", None, None));
        assert!(list.row(list.len()).is_none());
    }

    #[test]
    fn twenty_thousand_mapsets_are_found_without_copying_one_or_looking_at_a_file() {
        let mut index = index();
        let set = index.mapsets[0].clone();
        index.mapsets = (0..20_000)
            .map(|i| {
                let mut set = set.clone();
                set.entry.folder = format!("{i} Camellia - Ghost");
                set
            })
            .collect();
        let index = Arc::new(index);
        file_checks::COUNT.set(0);
        let list = SongsList::new(index.clone(), "ghost", &SongsFilterOptions::default(), &[]);
        assert_eq!((list.len(), file_checks::COUNT.get()), (20_000, 0), "none of these files exists");
        assert!(list.rows().zip(&index.mapsets).all(|(row, set)| std::ptr::eq(row.entry(), &set.entry)));
        // Today's paged search looks at every difficulty of its page.
        index.search_on_disk("ghost", &SongsFilterOptions::default(), &[], 50);
        assert_eq!(file_checks::COUNT.get(), 150);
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
