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
