use super::*;
use crate::songs_index::{TestSet, test_index};
use crate::songs_list::SongsList;
use std::sync::Arc;

const NOW: i64 = 1_774_958_400_000;

fn st(mode: u8, stars: f64, bpm: f64, md5: &str) -> DiffStats {
    let mut s = DiffStats { bpm, md5: md5.into(), length_ms: 120_000.0, ..DiffStats::default() };
    s.stars[usize::from(mode)] = stars;
    s
}

pub(crate) fn fixture() -> Arc<SongsIndex> {
    let ranked = |mut s: DiffStats| {
        s.status = 1;
        s.added_ms = 1_000;
        s
    };
    let pending = |mut s: DiffStats| {
        s.status = 0;
        s.added_ms = 2_000;
        s
    };
    let mut easy = ranked(st(0, 2.1, 150.0, "a1"));
    easy.last_played_ms = Some(NOW - DAY_MS / 2);
    easy.grades = [4, 9, 9, 9];
    let mut fd = pending(st(0, 7.4, 222.22, "b1"));
    fd.last_played_ms = Some(NOW - 40 * DAY_MS);
    fd.length_ms = 260_000.0;
    let mut seven_k = pending(st(3, 5.0, 222.22, "b2"));
    seven_k.cs = 7.0;
    Arc::new(test_index(
        vec![
            TestSet {
                folder: "123456 Camellia - Ghost",
                artist: "Camellia",
                artist_unicode: "かめりあ",
                title: "Ghost",
                creator: "Monstrata",
                tags: "edm bass tech",
                set_id: 123456,
                ranked: true,
                diffs: vec![("Expert", 0, ranked(st(0, 6.8, 150.0, "a2"))), ("Oni", 1, ranked(st(1, 4.5, 150.0, "a3"))), ("Easy", 0, easy)],
                ..TestSet::default()
            },
            TestSet {
                folder: "42000 xi - Freedom Dive",
                artist: "xi",
                title: "Freedom Dive",
                creator: "Nakagawa-Kanon",
                tags: "bms stream",
                source: "BMS",
                set_id: 42000,
                diffs: vec![("Four Dimensions", 0, fd), ("7K Another", 3, seven_k)],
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
    ))
}

fn run(idx: &Arc<SongsIndex>, q: &str, opts: &SongsFilterOptions) -> SongsList {
    SongsList::new(idx.clone(), q, opts, &[], NOW)
}

/// Each card as "Title: shown diffs".
fn cards(out: &SongsList) -> Vec<String> {
    out.rows()
        .map(|row| {
            let shown: Vec<&str> = row.difficulties().filter(|d| d.shown).map(|d| d.entry.version.as_str()).collect();
            format!("{}: {}", row.entry().title, shown.join(", "))
        })
        .collect()
}

fn opts() -> SongsFilterOptions {
    SongsFilterOptions::default()
}

/// Finding 1: without osu!.db the folder scan stores BPM and stars as 0, so a BPM or stars
/// filter showed an empty list with no reason.
#[test]
fn bpm_and_stars_filters_say_they_need_osu_db_when_the_index_has_no_stats() {
    let mut idx = fixture();
    assert!(!run(&idx, "bpm>200", &opts()).needs_osu_db, "an osu!.db index has stats");
    Arc::make_mut(&mut idx).source_kind = crate::songs_index::SOURCE_FOLDER_SCAN;
    assert!(run(&idx, "bpm>200", &opts()).needs_osu_db);
    assert!(run(&idx, "stars>5", &opts()).needs_osu_db);
    assert!(run(&idx, "", &SongsFilterOptions { stars_min: Some(4.5), ..opts() }).needs_osu_db);
    assert!(!run(&idx, "camellia", &opts()).needs_osu_db, "a text search needs no stats");
    for q in ["ar>9", "hp>=5", "cs=4", "od>8", "length>60"] {
        assert!(run(&idx, q, &opts()).needs_osu_db, "{q}");
    }
    // A range that keeps 0 matches folder-scan maps: an empty list then is a text miss.
    let slider_max = SongsFilterOptions { stars_max: Some(6.0), ..opts() };
    assert!(!run(&idx, "zzz", &slider_max).needs_osu_db, "slider max keeps 0 stars");
    assert!(!run(&idx, "bpm<200 zzz", &opts()).needs_osu_db, "bpm<200 keeps 0 BPM");
}

#[test]
fn default_filter_lists_every_set_with_diffs_by_mode_then_stars() {
    let idx = fixture();
    let out = run(&idx, "", &opts());
    assert_eq!(cards(&out), ["Ghost: Easy, Expert, Oni", "Freedom Dive: Four Dimensions, 7K Another", "Local: Hitsounds",]);
    assert_eq!(out.len(), 3);
    assert!(out.groups.is_empty() && out.open_group.is_none());
    let stars: Vec<f64> = out.row(0).unwrap().difficulties().map(|d| d.stars).collect();
    assert_eq!(stars, [2.1, 6.8, 4.5], "each in its own mode");
}

#[test]
fn keyword_and_text_matching_runs_per_difficulty_but_cards_keep_every_diff() {
    let idx = fixture();
    let out = run(&idx, "stars>5", &opts());
    assert_eq!(cards(&out), ["Ghost: Expert", "Freedom Dive: Four Dimensions"]);
    // The mapset panel still gets every difficulty with its stars, the shown ones first.
    let all: Vec<_> = out.row(0).unwrap().difficulties().map(|d| (d.entry.version.as_str(), d.shown, d.stars)).collect();
    assert_eq!(all, [("Expert", true, 6.8), ("Easy", false, 2.1), ("Oni", false, 4.5)]);
    assert_eq!(cards(&run(&idx, "camellia expert", &opts())), ["Ghost: Expert"]);
    assert_eq!(cards(&run(&idx, "かめりあ", &opts())), ["Ghost: Easy, Expert, Oni"]);
    assert_eq!(cards(&run(&idx, "42000", &opts())), ["Freedom Dive: Four Dimensions, 7K Another"]);
    assert_eq!(cards(&run(&idx, "status=pending", &opts())), ["Freedom Dive: Four Dimensions, 7K Another"]);
    assert_eq!(cards(&run(&idx, "played=no", &opts())), ["Ghost: Expert, Oni", "Freedom Dive: 7K Another", "Local: Hitsounds",]);
    assert_eq!(cards(&run(&idx, "lastplayed<1d", &opts())), ["Ghost: Easy"]);
    assert_eq!(cards(&run(&idx, "cs=7", &opts())), ["Freedom Dive: 7K Another"]);
    assert_eq!(cards(&run(&idx, "bpm>200 length>4:00", &opts())), ["Freedom Dive: Four Dimensions"]);
    assert_eq!(cards(&run(&idx, "artist=かめりあ", &opts())), ["Ghost: Easy, Expert, Oni"]);
    assert_eq!(cards(&run(&idx, "source=bms", &opts())), ["Freedom Dive: Four Dimensions, 7K Another"]);
    assert_eq!(cards(&run(&idx, "tag=bass", &opts())), ["Ghost: Easy, Expert, Oni"]);
    assert_eq!(cards(&run(&idx, "mapper!=monstrata diff=7k", &opts())), ["Freedom Dive: 7K Another"]);
    let out = run(&idx, "ranked>2020 ghost", &opts());
    assert_eq!(out.skipped, ["ranked"]);
    assert_eq!(cards(&out), ["Ghost: Easy, Expert, Oni"]);
}

#[test]
fn mode_converts_hide_offline_and_star_slider() {
    let idx = fixture();
    let taiko = SongsFilterOptions { mode: Some(1), ..opts() };
    assert_eq!(cards(&run(&idx, "", &taiko)), ["Ghost: Easy, Expert, Oni", "Freedom Dive: Four Dimensions", "Local: Hitsounds",]);
    let no_converts = SongsFilterOptions { mode: Some(1), converts: false, ..opts() };
    assert_eq!(cards(&run(&idx, "", &no_converts)), ["Ghost: Oni"]);
    let osu = SongsFilterOptions { mode: Some(0), ..opts() };
    assert_eq!(cards(&run(&idx, "", &osu)), ["Ghost: Easy, Expert", "Freedom Dive: Four Dimensions", "Local: Hitsounds"]);
    let online = SongsFilterOptions { online_only: true, ..opts() };
    assert_eq!(cards(&run(&idx, "", &online)), ["Ghost: Easy, Expert, Oni", "Freedom Dive: Four Dimensions, 7K Another"]);
    // The slider is inclusive on the raw rating; unrated diffs drop out under a minimum.
    let slider = SongsFilterOptions { stars_min: Some(4.5), stars_max: Some(6.8), ..opts() };
    assert_eq!(cards(&run(&idx, "", &slider)), ["Ghost: Expert, Oni", "Freedom Dive: 7K Another"]);
}

#[test]
fn sort_orders_follow_lazer() {
    let idx = fixture();
    let order = |sort: SortMode| -> Vec<String> { run(&idx, "", &SongsFilterOptions { sort, ..opts() }).rows().map(|row| row.entry().title.clone()).collect() };
    assert_eq!(order(SortMode::Artist), ["Ghost", "Freedom Dive", "Local"]);
    assert_eq!(order(SortMode::Title), ["Freedom Dive", "Ghost", "Local"]);
    assert_eq!(order(SortMode::Author), ["Ghost", "Freedom Dive", "Local"]);
    // Newest first; the folder-scan set has no osu!.db date.
    assert_eq!(order(SortMode::DateAdded), ["Freedom Dive", "Ghost", "Local"]);
    // Highest BPM / longest diff of each set, ascending.
    assert_eq!(order(SortMode::Bpm), ["Local", "Ghost", "Freedom Dive"]);
    assert_eq!(order(SortMode::Length), ["Local", "Ghost", "Freedom Dive"]);
    // Most recently played first, never played last.
    assert_eq!(order(SortMode::LastPlayed), ["Ghost", "Freedom Dive", "Local"]);
    assert_eq!(order(SortMode::Source), ["Ghost", "Local", "Freedom Dive"]);
    // Difficulty splits the sets into one card per difficulty.
    let out = run(&idx, "", &SongsFilterOptions { sort: SortMode::Difficulty, ..opts() });
    assert_eq!(cards(&out), ["Local: Hitsounds", "Ghost: Easy", "Ghost: Oni", "Freedom Dive: 7K Another", "Ghost: Expert", "Freedom Dive: Four Dimensions",]);
    assert_eq!(compare_text("abc", "ABC"), Ordering::Less, "lowercase first");
    // .NET ordinal ignore-case compares upper case: '_' (95) sorts after 'B' (66).
    assert_eq!(compare_text("_a", "b"), Ordering::Greater);
}

fn grouped(idx: &Arc<SongsIndex>, group: GroupMode, open: Option<&str>, collections: &[Collection]) -> SongsList {
    let o = SongsFilterOptions { group, open_group: open.map(String::from), ..opts() };
    SongsList::new(idx.clone(), "", &o, collections, NOW)
}

fn titles(out: &SongsList) -> Vec<(String, usize)> {
    out.groups.iter().map(|g| (g.title.clone(), g.count)).collect()
}

fn t(list: &[(&str, usize)]) -> Vec<(String, usize)> {
    list.iter().map(|(s, n)| (s.to_string(), *n)).collect()
}

#[test]
fn groups_follow_lazer_and_one_group_is_open() {
    let idx = fixture();
    let out = grouped(&idx, GroupMode::Artist, None, &[]);
    assert_eq!(titles(&out), t(&[("C", 1), ("X", 1), ("Y", 1)]));
    assert_eq!(out.open_group.as_deref(), Some("C"));
    assert_eq!(cards(&out), ["Ghost: Easy, Expert, Oni"]);
    let out = grouped(&idx, GroupMode::Artist, Some("Y"), &[]);
    assert_eq!(cards(&out), ["Local: Hitsounds"]);
    // A group that is gone opens the first one.
    assert_eq!(grouped(&idx, GroupMode::Artist, Some("Q"), &[]).open_group.as_deref(), Some("C"));

    let out = grouped(&idx, GroupMode::Difficulty, None, &[]);
    assert_eq!(titles(&out), t(&[("Below 1 star", 1), ("2 stars", 1), ("4 stars", 1), ("5 stars", 1), ("6 stars", 1), ("7 stars", 1)]));
    assert_eq!(titles(&grouped(&idx, GroupMode::RankedStatus, None, &[])), t(&[("Ranked", 1), ("Pending", 1), ("Unknown", 1)]));
    assert_eq!(titles(&grouped(&idx, GroupMode::Bpm, None, &[])), t(&[("Under 60 BPM", 1), ("150 - 160 BPM", 1), ("220 - 230 BPM", 1)]));
    assert_eq!(titles(&grouped(&idx, GroupMode::Length, None, &[])), t(&[("1 minute or less", 1), ("2 minutes or less", 2), ("5 minutes or less", 1)]));
    assert_eq!(titles(&grouped(&idx, GroupMode::Source, None, &[])), t(&[("BMS", 1), ("Unsourced", 2)]));
    let out = grouped(&idx, GroupMode::MyMaps, None, &[]);
    assert_eq!((titles(&out), cards(&out)), (t(&[("My maps", 1)]), vec!["Local: Hitsounds".to_string()]));
    // Grouped by last played: the set's diffs split over the groups they fall in.
    let out = grouped(&idx, GroupMode::LastPlayed, None, &[]);
    assert_eq!(titles(&out), t(&[("Today", 1), ("1 month ago", 1), ("Never", 3)]));
    let out = grouped(&idx, GroupMode::LastPlayed, Some("Never"), &[]);
    assert_eq!(cards(&out), ["Ghost: Expert, Oni", "Freedom Dive: 7K Another", "Local: Hitsounds"]);
    // Rank achieved: one card per difficulty, by osu!.db grade.
    let out = grouped(&idx, GroupMode::RankAchieved, None, &[]);
    assert_eq!(titles(&out), t(&[("A", 1), ("Unplayed", 5)]));
    assert_eq!(titles(&grouped(&idx, GroupMode::DateAdded, None, &[])), t(&[("Over 5 months ago", 3)]));
}

#[test]
fn collections_filter_and_group() {
    let idx = fixture();
    let col = |name: &str, md5s: &[&str]| Collection { name: name.into(), md5s: md5s.iter().map(|s| s.to_string()).collect() };
    let cols = [col("favs", &["a2", "b1", "zz"]), col("empty", &[]), col("taiko", &["a3"])];
    let out = grouped(&idx, GroupMode::Collections, None, &cols);
    // File order, empty collections dropped, md5-less diffs left out, "Not in collection" last.
    assert_eq!(titles(&out), t(&[("favs", 2), ("taiko", 1), ("Not in collection", 2)]));
    assert_eq!(cards(&out), ["Ghost: Expert", "Freedom Dive: Four Dimensions"]);
    let pick = SongsFilterOptions { collection: Some("favs".into()), ..opts() };
    assert_eq!(cards(&SongsList::new(idx.clone(), "", &pick, &cols, NOW)), ["Ghost: Expert", "Freedom Dive: Four Dimensions"]);
    // A collection that no longer exists filters nothing (lazer does the same).
    let gone = SongsFilterOptions { collection: Some("renamed".into()), ..opts() };
    assert_eq!(SongsList::new(idx.clone(), "", &gone, &cols, NOW).len(), 3);
}
