//! osu!lazer song-select filtering for the Songs list: the search-box keyword parser
//! (`FilterQueryParser.cs`), per-difficulty matching (`BeatmapCarouselFilterMatching.cs`),
//! sorting (`BeatmapCarouselFilterSorting.cs`) and grouping (`BeatmapCarouselFilterGrouping.cs`),
//! ported from osu!lazer at `ppy-osu-131fe72` and fed by osu!stable's `osu!.db`.
//!
//! osu!stable stores no ranked or submitted dates and no beat divisor, so `ranked=`,
//! `created=`/`submitted=` and `divisor=` are checked like lazer checks them, taken out of the
//! search text and reported in [`Criteria::skipped`].

use crate::songs_index::{DiffStats, IndexedMapset, SongsIndex};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

mod parser;

pub use parser::{Criteria, MatchMode, Operator, Range, StatusSet, TextFilter, parse_query};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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

/// The Songs list controls next to the search box.
#[derive(Debug, Clone, PartialEq)]
pub struct SongsFilterOptions {
    pub sort: SortMode,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupSummary {
    pub title: String,
    /// Cards in the group.
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionSummary {
    pub name: String,
    /// Difficulties listed in the collection (osu!stable counts it the same way).
    pub count: usize,
}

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

impl SongsIndex {
    /// osu!lazer song-select filtering: matches difficulties, sorts and groups cards and returns
    /// the cards of the open group, without copying their sets. `now` (unix ms) is for
    /// `lastplayed` and date groups.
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
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-songs/unit/songs_filter_filter_tests.rs"]
pub(crate) mod filter_tests;
