//! osu!lazer song-select filtering for the Songs list: the search-box keyword parser
//! (`FilterQueryParser.cs`), per-difficulty matching (`BeatmapCarouselFilterMatching.cs`),
//! sorting (`BeatmapCarouselFilterSorting.cs`) and grouping (`BeatmapCarouselFilterGrouping.cs`),
//! ported from osu!lazer at `ppy-osu-131fe72` and fed by osu!stable's `osu!.db`.
//!
//! osu!stable stores no ranked or submitted dates and no beat divisor, so `ranked=`,
//! `created=`/`submitted=` and `divisor=` are checked like lazer checks them, taken out of the
//! search text and reported in [`Criteria::skipped`].

use crate::songs_index::{DiffStats, IndexedMapset, SongMapsetEntry, SongsIndex};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

mod parser;

pub use parser::{Criteria, MatchMode, Operator, Range, StatusSet, TextFilter, parse_query};

// ---------------------------------------------------------------------------------------------
// Options from the UI
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SortMode {
    #[default]
    Artist,
    Author,
    Bpm,
    DateAdded,
    Difficulty,
    LastPlayed,
    Length,
    Source,
    Title,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GroupMode {
    #[default]
    None,
    Artist,
    Author,
    Bpm,
    Collections,
    DateAdded,
    Difficulty,
    LastPlayed,
    Length,
    MyMaps,
    RankAchieved,
    RankedStatus,
    Source,
    Title,
}

/// The Songs list controls next to the search box. Every field has a default, so an older UI
/// that sends none of them gets today's list.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SongsFilterOptions {
    #[serde(deserialize_with = "lenient")]
    pub sort: SortMode,
    #[serde(deserialize_with = "lenient")]
    pub group: GroupMode,
    /// Title of the group whose cards to return; the first group when absent or gone.
    pub open_group: Option<String>,
    /// 0 osu!, 1 taiko, 2 catch, 3 mania; `None` = every mode (no ruleset check).
    pub mode: Option<u8>,
    /// With a mode picked, also list osu! difficulties (osu!lazer "Show converted maps").
    pub converts: bool,
    /// osu!stable collection name; `None` = all mapsets.
    pub collection: Option<String>,
    /// Star slider bounds, inclusive; `None` when the slider sits at its end.
    pub stars_min: Option<f64>,
    pub stars_max: Option<f64>,
    /// "Hide offline maps": the set has an online beatmap set id. (Not ranked status: osu!stable
    /// stops calling a ranked set ranked once its files change locally.)
    pub online_only: bool,
}

/// An unknown or malformed value (an older or newer UI, a hand-edited setting) becomes the
/// default instead of failing the whole search.
fn lenient<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(d)?;
    Ok(T::deserialize(value).unwrap_or_default())
}

impl Default for SongsFilterOptions {
    fn default() -> Self {
        Self {
            sort: SortMode::Artist,
            group: GroupMode::None,
            open_group: None,
            mode: None,
            converts: true,
            collection: None,
            stars_min: None,
            stars_max: None,
            online_only: false,
        }
    }
}

/// One osu!stable collection from `collection.db`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub name: String,
    pub md5s: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSummary {
    pub title: String,
    /// Cards in the group.
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionSummary {
    pub name: String,
    /// Difficulties listed in the collection (osu!stable counts it the same way).
    pub count: usize,
}

/// One page of filtered Songs cards.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FilterOutcome {
    pub matches: Vec<SongMapsetEntry>,
    /// Cards that matched, before the page limit (in the open group when grouping).
    pub matching: usize,
    pub groups: Vec<GroupSummary>,
    pub open_group: Option<String>,
    pub skipped: Vec<String>,
    /// A map stats filter leaves out 0, but the index has no stats (no osu!.db: the folder scan stores 0).
    pub needs_osu_db: bool,
}

// ---------------------------------------------------------------------------------------------
// Dates: unix ms, with .NET's DateTimeOffset range
// ---------------------------------------------------------------------------------------------

/// `DateTimeOffset.MinValue` (0001-01-01) as unix ms.
pub const DATE_MIN: i64 = -62_135_596_800_000;
/// `DateTimeOffset.MaxValue` (9999-12-31 23:59:59.999) as unix ms.
pub const DATE_MAX: i64 = 253_402_300_799_999;
const DAY_MS: i64 = 86_400_000;

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `DateTimeOffset.AddMonths`: the day is clamped to the new month's length. `None` when the
/// result leaves years 1..9999.
fn add_months(ms: i64, months: i64) -> Option<i64> {
    let days = ms.div_euclid(DAY_MS);
    let time = ms.rem_euclid(DAY_MS);
    let (y, m, d) = civil_from_days(days);
    let total = y * 12 + i64::from(m) - 1 + months;
    let (ny, nm) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    if !(1..=9999).contains(&ny) {
        return None;
    }
    let nd = d.min(days_in_month(ny, nm));
    Some(days_from_civil(ny, nm, nd) * DAY_MS + time)
}

fn add_ms(ms: i64, delta: f64) -> Option<i64> {
    let r = ms as f64 + delta;
    (r >= DATE_MIN as f64 && r <= DATE_MAX as f64).then_some(r.round() as i64)
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

// ---------------------------------------------------------------------------------------------
// Matching (BeatmapCarouselFilterMatching.cs)
// ---------------------------------------------------------------------------------------------

/// Native star rating of a difficulty (lazer filters and sorts converts by it too).
pub fn native_stars(mode: u8, stats: &DiffStats) -> f64 {
    stats.stars[usize::from(mode.min(3))]
}

/// True when a stats filter (stars, AR, HP, CS, OD, length, BPM, or the stars slider) leaves out
/// 0, the only value a folder-scan index (no osu!.db) stores.
fn stats_filter_excludes_zero(c: &Criteria, opts: &SongsFilterOptions) -> bool {
    fn excludes<T: PartialOrd + Copy + Default>(r: &Range<T>) -> bool {
        r.has_filter() && !r.is_in_range(T::default())
    }
    excludes(&c.stars)
        || [&c.ar, &c.hp, &c.cs, &c.od].into_iter().any(excludes)
        || excludes(&c.length)
        || excludes(&c.bpm)
        || opts.stars_min.is_some_and(|min| min > 0.0)
        || opts.stars_max.is_some_and(|max| max < 0.0)
}

fn floor2(v: f64) -> f64 {
    (v * 100.0).floor() / 100.0
}

struct MatchContext<'a> {
    c: &'a Criteria,
    opts: &'a SongsFilterOptions,
    collection: Option<&'a Collection>,
}

impl MatchContext<'_> {
    fn diff_matches(&self, set: &IndexedMapset, i: usize) -> bool {
        let (c, opts) = (self.c, self.opts);
        let diff = &set.entry.diffs[i];
        let stats = &set.diff_stats[i];
        let lower = &set.lower;
        let name = lower.diffs[i].as_str();

        if let Some(mode) = opts.mode
            && diff.mode != mode
            && !(opts.converts && diff.mode == 0 && mode != 0)
        {
            return false;
        }
        if !c.terms.is_empty() {
            let text_match = c.terms.iter().all(|t| {
                [name, &lower.creator, &lower.artist, &lower.artist_unicode, &lower.title, &lower.title_unicode, &lower.source, &lower.tags, &lower.folder]
                    .iter()
                    .any(|field| t.matches(field))
            });
            let number_match = !text_match && c.search_number.is_some_and(|n| (stats.beatmap_id != 0 && stats.beatmap_id == n) || set.entry.set_id == n);
            if !text_match && !number_match {
                return false;
            }
        }
        let stars = native_stars(diff.mode, stats);
        if c.stars.has_filter() && !c.stars.is_in_range(floor2(stars)) {
            return false;
        }
        for (range, v) in [(&c.ar, stats.ar), (&c.hp, stats.hp), (&c.cs, stats.cs), (&c.od, stats.od)] {
            if range.has_filter() && !range.is_in_range(v) {
                return false;
            }
        }
        if c.length.has_filter() && !c.length.is_in_range(stats.length_ms) {
            return false;
        }
        if c.last_played.has_filter() && !c.last_played.is_in_range(stats.last_played_ms.unwrap_or(DATE_MIN)) {
            return false;
        }
        if c.bpm.has_filter() && !c.bpm.is_in_range(stats.bpm) {
            return false;
        }
        if !c.status.contains(stats.status) {
            return false;
        }
        if !c.creator.matches(&lower.creator) {
            return false;
        }
        for (f, a, b) in [(&c.artist, &lower.artist, &lower.artist_unicode), (&c.title, &lower.title, &lower.title_unicode)] {
            if f.has_filter() {
                let ok = if f.exclude { f.matches(a) && f.matches(b) } else { f.matches(a) || f.matches(b) };
                if !ok {
                    return false;
                }
            }
        }
        if !c.diff.matches(name) || !c.source.matches(&lower.source) {
            return false;
        }
        // osu!stable has no user tags: the mapper's tags stand in, one word per tag.
        for f in &c.tags {
            let mut tags = lower.tags.split_whitespace();
            let ok = if f.exclude { tags.all(|t| f.matches(t)) } else { tags.any(|t| f.matches(t)) };
            if !ok {
                return false;
            }
        }
        if opts.stars_min.is_some_and(|min| stars < min) || opts.stars_max.is_some_and(|max| stars > max) {
            return false;
        }
        if let Some(col) = self.collection
            && !col.md5s.contains(&stats.md5)
        {
            return false;
        }
        true
    }
}

// ---------------------------------------------------------------------------------------------
// Sorting (BeatmapCarouselFilterSorting.cs)
// ---------------------------------------------------------------------------------------------

/// `OrdinalSortByCaseStringComparer`: ordinal ignore-case, then lowercase before uppercase.
fn compare_text(a: &str, b: &str) -> Ordering {
    a.chars().flat_map(char::to_uppercase).cmp(b.chars().flat_map(char::to_uppercase)).then_with(|| b.cmp(a))
}

/// `ShouldGroupBeatmapsTogether` inverted: these show one card per difficulty.
pub fn splits_difficulties(opts: &SongsFilterOptions) -> bool {
    opts.sort == SortMode::Difficulty
        || opts.group == GroupMode::Difficulty
        || (opts.sort == SortMode::LastPlayed && opts.group == GroupMode::LastPlayed)
        || opts.group == GroupMode::RankAchieved
}

/// A card: one set and the difficulties it shows (all matched ones, or one when split).
#[derive(Clone)]
pub(crate) struct Card {
    pub(crate) set: usize,
    pub(crate) diffs: Vec<usize>,
}

/// Every card a search found, in the open group when grouping.
pub(crate) struct Selection {
    pub(crate) cards: Vec<Card>,
    pub(crate) groups: Vec<GroupSummary>,
    pub(crate) open_group: Option<String>,
    pub(crate) skipped: Vec<String>,
    pub(crate) needs_osu_db: bool,
}

pub(crate) fn aggregate_max(set: &IndexedMapset, f: impl Fn(&DiffStats) -> f64) -> Option<f64> {
    set.diff_stats.iter().map(f).reduce(f64::max)
}

fn compare_cards(index: &SongsIndex, a: &Card, b: &Card, sort: SortMode, split: bool) -> Ordering {
    let (sa, sb) = (&index.mapsets[a.set], &index.mapsets[b.set]);
    let (ea, eb) = (&sa.entry, &sb.entry);
    fn one<'s>(set: &'s IndexedMapset, card: &Card) -> &'s DiffStats {
        &set.diff_stats[card.diffs[0]]
    }
    let cmp_f = |x: f64, y: f64| x.partial_cmp(&y).unwrap_or(Ordering::Equal);
    let agg = |x: Option<f64>, y: Option<f64>| match (x, y) {
        (None, None) => Ordering::Equal,
        (None, _) => Ordering::Less,
        (_, None) => Ordering::Greater,
        (Some(x), Some(y)) => cmp_f(x, y),
    };
    let played = |s: &DiffStats| s.last_played_ms.unwrap_or(DATE_MIN) as f64;
    let ordering = match sort {
        SortMode::Artist => compare_text(&ea.artist, &eb.artist).then_with(|| compare_text(&ea.title, &eb.title)),
        SortMode::Title => compare_text(&ea.title, &eb.title),
        SortMode::Author => compare_text(&ea.creator, &eb.creator),
        SortMode::Source => compare_text(&sa.source, &sb.source),
        SortMode::Difficulty => cmp_f(native_stars(ea.diffs[a.diffs[0]].mode, one(sa, a)), native_stars(eb.diffs[b.diffs[0]].mode, one(sb, b))),
        SortMode::DateAdded => sb.added_ms.cmp(&sa.added_ms),
        SortMode::LastPlayed if split => one(sb, b).last_played_ms.cmp(&one(sa, a).last_played_ms),
        SortMode::LastPlayed => agg(aggregate_max(sb, played), aggregate_max(sa, played)),
        SortMode::Bpm if split => cmp_f(one(sa, a).bpm, one(sb, b).bpm),
        SortMode::Bpm => agg(aggregate_max(sa, |s| s.bpm), aggregate_max(sb, |s| s.bpm)),
        SortMode::Length if split => cmp_f(one(sa, a).length_ms, one(sb, b).length_ms),
        SortMode::Length => agg(aggregate_max(sa, |s| s.length_ms), aggregate_max(sb, |s| s.length_ms)),
    };
    ordering
        .then_with(|| compare_text(&ea.title, &eb.title))
        .then_with(|| sb.added_ms.cmp(&sa.added_ms))
        // dawsu's stand-in for lazer's set GUID: a stable order by folder name.
        .then_with(|| sa.lower.folder.cmp(&sb.lower.folder))
}

// ---------------------------------------------------------------------------------------------
// Grouping (BeatmapCarouselFilterGrouping.cs)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct GroupDef {
    order: i64,
    title: String,
}

fn group(order: i64, title: impl Into<String>) -> GroupDef {
    GroupDef { order, title: title.into() }
}

fn plural(n: i64, one: &str, many: &str) -> String {
    if n == 1 { one.replace("{0}", "1") } else { many.replace("{0}", &n.to_string()) }
}

fn alphabetical(name: &str) -> GroupDef {
    match name.chars().next() {
        Some(c) if c.is_ascii_digit() => group(i64::from(i32::MIN), "0-9"),
        Some(c) if c.is_ascii_alphabetic() => {
            let up = c.to_ascii_uppercase();
            group(i64::from(up as u8 - b'A'), up.to_string())
        }
        _ => group(i64::from(i32::MAX), "Other"),
    }
}

fn by_date(date_ms: i64, now: i64) -> GroupDef {
    let days = (now - date_ms) as f64 / DAY_MS as f64;
    if days < 1.0 {
        return group(0, "Today");
    }
    if days < 2.0 {
        return group(1, "Yesterday");
    }
    if days < 7.0 {
        return group(2, "Last week");
    }
    if days < 30.0 {
        return group(3, "Last month");
    }
    for i in (60..=150).step_by(30) {
        if days < f64::from(i) {
            let n = i64::from(i / 30 - 1);
            return group(i64::from(i), plural(n, "{0} month ago", "{0} months ago"));
        }
    }
    group(151, "Over 5 months ago")
}

fn by_status(status: i8) -> GroupDef {
    match status {
        1 | 2 => group(0, "Ranked"),
        3 => group(1, "Qualified"),
        -1 => group(2, "WIP"),
        0 => group(3, "Pending"),
        -2 => group(4, "Graveyard"),
        -4 => group(5, "Local"),
        4 => group(7, "Loved"),
        _ => group(6, "Unknown"),
    }
}

fn by_bpm(bpm: f64) -> GroupDef {
    let bpm = bpm.round_ties_even();
    if bpm < 60.0 {
        return group(60, "Under 60 BPM");
    }
    for i in (70..=300).step_by(10) {
        if bpm < f64::from(i) {
            return group(i64::from(i), format!("{} - {i} BPM", i - 10));
        }
    }
    group(301, "Over 300 BPM")
}

fn by_stars(stars: f64) -> GroupDef {
    let n = stars as i64;
    if n == 0 {
        group(0, "Below 1 star")
    } else if n < 15 {
        group(n, plural(n, "{0} star", "{0} stars"))
    } else {
        group(15, "Over 15 stars")
    }
}

fn by_length(ms: f64) -> GroupDef {
    for i in 1..6 {
        if ms <= f64::from(i) * 60_000.0 {
            return group(i64::from(i), plural(i64::from(i), "{0} minute or less", "{0} minutes or less"));
        }
    }
    if ms <= 600_000.0 {
        return group(10, "10 minutes or less");
    }
    group(11, "Over 10 minutes")
}

/// osu!stable grade byte as osu!lazer's `ScoreRank` group (`-(int)rank` order).
fn by_rank(grade: u8) -> GroupDef {
    let (rank, title) = match grade {
        0 => (7, "Silver SS"),
        2 => (6, "SS"),
        1 => (5, "Silver S"),
        3 => (4, "S"),
        4 => (3, "A"),
        5 => (2, "B"),
        6 => (1, "C"),
        7 => (0, "D"),
        8 => (-1, "F"),
        _ => return group(i64::from(i32::MAX), "Unplayed"),
    };
    group(-rank, title)
}

struct GroupInputs<'a> {
    opts: &'a SongsFilterOptions,
    collections: &'a [Collection],
    player_name: &'a str,
    now: i64,
}

/// The groups one difficulty belongs to (none = left out, as lazer's "My maps" does).
fn groups_of(g: &GroupInputs, set: &IndexedMapset, i: usize) -> Vec<GroupDef> {
    let e = &set.entry;
    let s = &set.diff_stats[i];
    match g.opts.group {
        GroupMode::None => vec![group(0, "")],
        GroupMode::Artist => vec![alphabetical(&e.artist)],
        GroupMode::Author => vec![alphabetical(&e.creator)],
        GroupMode::Title => vec![alphabetical(&e.title)],
        GroupMode::DateAdded => vec![by_date(set.added_ms, g.now)],
        GroupMode::LastPlayed => vec![match s.last_played_ms {
            Some(ms) => by_date(ms, g.now),
            None => group(i64::from(i32::MAX), "Never"),
        }],
        // lazer groups by the set's status; osu!stable stores one per difficulty, so take the
        // highest (Loved > Qualified > Approved > Ranked > Pending > Unknown).
        GroupMode::RankedStatus => vec![by_status(set.diff_stats.iter().map(|d| d.status).max().unwrap_or(crate::songs_index::STATUS_UNKNOWN))],
        GroupMode::Bpm => vec![by_bpm(s.bpm)],
        GroupMode::Difficulty => vec![by_stars(native_stars(e.diffs[i].mode, s))],
        GroupMode::Length => vec![by_length(s.length_ms)],
        GroupMode::Source if set.source.is_empty() => vec![group(1, "Unsourced")],
        GroupMode::Source => vec![group(0, set.source.clone())],
        GroupMode::MyMaps if !g.player_name.is_empty() && e.creator == g.player_name => {
            vec![group(0, "My maps")]
        }
        GroupMode::MyMaps => Vec::new(),
        GroupMode::RankAchieved => {
            let mode = g.opts.mode.unwrap_or(e.diffs[i].mode).min(3);
            vec![by_rank(s.grades[usize::from(mode)])]
        }
        GroupMode::Collections => {
            if s.md5.is_empty() {
                return Vec::new();
            }
            let found: Vec<GroupDef> =
                g.collections.iter().enumerate().filter(|(_, c)| c.md5s.contains(&s.md5)).map(|(n, c)| group(n as i64, c.name.clone())).collect();
            if found.is_empty() { vec![group(i64::from(i32::MAX), "Not in collection")] } else { found }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------------------------

impl SongsIndex {
    /// osu!lazer song-select filtering: matches difficulties, sorts and groups cards and returns
    /// up to `limit` cards of the open group. Each card lists every difficulty of its set (the
    /// mapset panel needs them all) with `matched` set on the ones it shows.
    pub fn filter(&self, query: &str, opts: &SongsFilterOptions, collections: &[Collection], limit: usize) -> FilterOutcome {
        self.filter_at(query, opts, collections, limit, now_ms())
    }

    /// [`filter`](Self::filter) against a given "now" (unix ms) for `lastplayed` and date groups.
    pub fn filter_at(&self, query: &str, opts: &SongsFilterOptions, collections: &[Collection], limit: usize, now: i64) -> FilterOutcome {
        let found = self.select(query, opts, collections, now);
        FilterOutcome {
            matches: found.cards.iter().take(limit).map(|card| self.card_entry(card)).collect(),
            matching: found.cards.len(),
            groups: found.groups,
            open_group: found.open_group,
            skipped: found.skipped,
            needs_osu_db: found.needs_osu_db,
        }
    }

    /// The cards behind [`filter_at`](Self::filter_at), without copying their sets.
    pub(crate) fn select(&self, query: &str, opts: &SongsFilterOptions, collections: &[Collection], now: i64) -> Selection {
        let criteria = parse_query(query, now);
        let ctx = MatchContext { c: &criteria, opts, collection: opts.collection.as_ref().and_then(|name| collections.iter().find(|c| &c.name == name)) };
        let split = splits_difficulties(opts);

        let mut cards = Vec::new();
        for (set_idx, set) in self.mapsets.iter().enumerate() {
            if opts.online_only && set.entry.set_id <= 0 {
                continue;
            }
            let mut matched: Vec<usize> = (0..set.entry.diffs.len()).filter(|&i| ctx.diff_matches(set, i)).collect();
            if matched.is_empty() {
                continue;
            }
            // `compareDifficulty`: inside a set, by mode then stars.
            matched.sort_by(|&x, &y| {
                let (dx, dy) = (&set.entry.diffs[x], &set.entry.diffs[y]);
                dx.mode
                    .cmp(&dy.mode)
                    .then_with(|| native_stars(dx.mode, &set.diff_stats[x]).partial_cmp(&native_stars(dy.mode, &set.diff_stats[y])).unwrap_or(Ordering::Equal))
            });
            if split {
                cards.extend(matched.into_iter().map(|i| Card { set: set_idx, diffs: vec![i] }));
            } else {
                cards.push(Card { set: set_idx, diffs: matched });
            }
        }
        cards.sort_by(|a, b| compare_cards(self, a, b, opts.sort, split));

        let inputs = GroupInputs { opts, collections, player_name: &self.player_name, now };
        // Bucket each card's difficulties by group, keeping the sorted order inside a group.
        let mut buckets: Vec<(GroupDef, Vec<Card>)> = Vec::new();
        let mut slot: HashMap<GroupDef, usize> = HashMap::new();
        for card in &cards {
            let mut per_group: Vec<(GroupDef, Vec<usize>)> = Vec::new();
            for &i in &card.diffs {
                for def in groups_of(&inputs, &self.mapsets[card.set], i) {
                    match per_group.iter_mut().find(|(d, _)| *d == def) {
                        Some((_, list)) => list.push(i),
                        None => per_group.push((def, vec![i])),
                    }
                }
            }
            for (def, diffs) in per_group {
                let at = *slot.entry(def.clone()).or_insert_with(|| {
                    buckets.push((def, Vec::new()));
                    buckets.len() - 1
                });
                buckets[at].1.push(Card { set: card.set, diffs });
            }
        }
        if opts.group == GroupMode::Collections {
            buckets.sort_by_key(|(d, _)| d.order);
        } else {
            buckets.sort_by(|(a, _), (b, _)| a.order.cmp(&b.order).then_with(|| a.title.cmp(&b.title)));
        }

        let grouped = opts.group != GroupMode::None;
        let groups: Vec<GroupSummary> =
            if grouped { buckets.iter().map(|(d, list)| GroupSummary { title: d.title.clone(), count: list.len() }).collect() } else { Vec::new() };
        let open = if grouped {
            opts.open_group.as_ref().and_then(|t| buckets.iter().position(|(d, _)| &d.title == t)).or((!buckets.is_empty()).then_some(0))
        } else {
            (!buckets.is_empty()).then_some(0)
        };
        let needs_osu_db = self.source_kind != crate::songs_index::SOURCE_OSU_DB && stats_filter_excludes_zero(&criteria, opts);
        let (open, cards) = open.map(|i| buckets.swap_remove(i)).unzip();
        Selection {
            cards: cards.unwrap_or_default(),
            groups,
            open_group: open.filter(|_| grouped).map(|def: GroupDef| def.title),
            skipped: criteria.skipped,
            needs_osu_db,
        }
    }

    /// The card's set with every difficulty, its shown ones first in card order, flagged.
    fn card_entry(&self, card: &Card) -> SongMapsetEntry {
        let set = &self.mapsets[card.set];
        let mut entry = set.entry.clone();
        let mut order: Vec<usize> = card.diffs.clone();
        order.extend((0..entry.diffs.len()).filter(|i| !card.diffs.contains(i)));
        let all = std::mem::take(&mut entry.diffs);
        entry.diffs = order
            .into_iter()
            .map(|i| {
                let mut d = all[i].clone();
                d.matched = card.diffs.contains(&i);
                d.stars = native_stars(d.mode, &set.diff_stats[i]);
                d
            })
            .collect();
        entry
    }
}

#[cfg(test)]
mod filter_tests {
    use super::*;
    use crate::songs_index::{TestSet, test_index};

    const NOW: i64 = 1_774_958_400_000;

    fn st(mode: u8, stars: f64, bpm: f64, md5: &str) -> DiffStats {
        let mut s = DiffStats { bpm, md5: md5.into(), length_ms: 120_000.0, ..DiffStats::default() };
        s.stars[usize::from(mode)] = stars;
        s
    }

    fn fixture() -> SongsIndex {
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
        test_index(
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
        )
    }

    fn run(idx: &SongsIndex, q: &str, opts: &SongsFilterOptions) -> FilterOutcome {
        idx.filter_at(q, opts, &[], 50, NOW)
    }

    /// Each card as "Title: shown diffs".
    fn cards(out: &FilterOutcome) -> Vec<String> {
        out.matches
            .iter()
            .map(|e| {
                let shown: Vec<&str> = e.diffs.iter().filter(|d| d.matched).map(|d| d.version.as_str()).collect();
                format!("{}: {}", e.title, shown.join(", "))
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
        idx.source_kind = crate::songs_index::SOURCE_FOLDER_SCAN;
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
        assert_eq!(out.matching, 3);
        assert!(out.groups.is_empty() && out.open_group.is_none());
        assert_eq!(out.matches[0].diffs[1].stars, 6.8);
    }

    #[test]
    fn keyword_and_text_matching_runs_per_difficulty_but_cards_keep_every_diff() {
        let idx = fixture();
        let out = run(&idx, "stars>5", &opts());
        assert_eq!(cards(&out), ["Ghost: Expert", "Freedom Dive: Four Dimensions"]);
        // The mapset panel still gets every difficulty, the shown ones first.
        let all: Vec<&str> = out.matches[0].diffs.iter().map(|d| d.version.as_str()).collect();
        assert_eq!(all, ["Expert", "Easy", "Oni"]);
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
    fn mode_converts_hide_offline_star_slider_and_limit() {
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
        let out = idx.filter_at("", &opts(), &[], 1, NOW);
        assert_eq!((out.matches.len(), out.matching), (1, 3));
    }

    #[test]
    fn sort_orders_follow_lazer() {
        let idx = fixture();
        let order = |sort: SortMode| -> Vec<String> { run(&idx, "", &SongsFilterOptions { sort, ..opts() }).matches.into_iter().map(|e| e.title).collect() };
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
        assert_eq!(
            cards(&out),
            ["Local: Hitsounds", "Ghost: Easy", "Ghost: Oni", "Freedom Dive: 7K Another", "Ghost: Expert", "Freedom Dive: Four Dimensions",]
        );
        assert_eq!(compare_text("abc", "ABC"), Ordering::Less, "lowercase first");
        // .NET ordinal ignore-case compares upper case: '_' (95) sorts after 'B' (66).
        assert_eq!(compare_text("_a", "b"), Ordering::Greater);
    }

    fn grouped(idx: &SongsIndex, group: GroupMode, open: Option<&str>, collections: &[Collection]) -> FilterOutcome {
        let o = SongsFilterOptions { group, open_group: open.map(String::from), ..opts() };
        idx.filter_at("", &o, collections, 50, NOW)
    }

    fn titles(out: &FilterOutcome) -> Vec<(String, usize)> {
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
        assert_eq!(cards(&idx.filter_at("", &pick, &cols, 50, NOW)), ["Ghost: Expert", "Freedom Dive: Four Dimensions"]);
        // A collection that no longer exists filters nothing (lazer does the same).
        let gone = SongsFilterOptions { collection: Some("renamed".into()), ..opts() };
        assert_eq!(idx.filter_at("", &gone, &cols, 50, NOW).matching, 3);
    }

    #[test]
    fn unknown_option_values_fall_back_to_defaults() {
        let o: SongsFilterOptions = serde_json::from_str(r#"{"sort":"bogus","group":"title","converts":false,"starsMin":2.5}"#).unwrap();
        assert_eq!((o.sort, o.group, o.converts, o.stars_min), (SortMode::Artist, GroupMode::Title, false, Some(2.5)));
        let o: SongsFilterOptions = serde_json::from_str("{}").unwrap();
        assert_eq!(o, SongsFilterOptions::default());
        assert!(o.converts);
        let o: SongsFilterOptions = serde_json::from_str(r#"{"sort":"dateAdded","group":"rankAchieved","openGroup":"A"}"#).unwrap();
        assert_eq!((o.sort, o.group, o.open_group.as_deref()), (SortMode::DateAdded, GroupMode::RankAchieved, Some("A")));
    }
}
