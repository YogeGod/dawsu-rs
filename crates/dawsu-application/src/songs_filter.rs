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
}

// ---------------------------------------------------------------------------------------------
// Criteria (FilterCriteria.cs)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

/// `FilterCriteria.OptionalRange<T>`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Range<T> {
    pub min: Option<T>,
    pub max: Option<T>,
    pub lower_inclusive: bool,
    pub upper_inclusive: bool,
    pub invert: bool,
}

impl<T: PartialOrd + Copy> Range<T> {
    pub fn has_filter(&self) -> bool {
        self.min.is_some() || self.max.is_some()
    }

    pub fn is_in_range(&self, value: T) -> bool {
        let lower = self.min.is_none_or(|min| match value.partial_cmp(&min) {
            Some(Ordering::Greater) => true,
            Some(Ordering::Equal) => self.lower_inclusive,
            _ => false,
        });
        let upper = self.max.is_none_or(|max| match value.partial_cmp(&max) {
            Some(Ordering::Less) => true,
            Some(Ordering::Equal) => self.upper_inclusive,
            _ => false,
        });
        (lower && upper) != self.invert
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatchMode {
    #[default]
    Substring,
    IsolatedPhrase,
    FullPhrase,
}

/// `FilterCriteria.OptionalTextFilter`; the term is kept lowercased and matched against
/// lowercased fields, which stands in for .NET's ordinal ignore-case compare.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextFilter {
    pub term: String,
    pub mode: MatchMode,
    pub exclude: bool,
}

impl TextFilter {
    /// The `SearchTerm` setter: `"x"` is an isolated phrase, `"x"!` a full phrase.
    pub fn new(raw: &str) -> Self {
        let (term, mode) = if raw.starts_with('"') {
            if raw.ends_with("\"!") && raw.len() >= 3 {
                (raw.trim_end_matches('!').trim_matches('"'), MatchMode::FullPhrase)
            } else {
                (raw.trim_matches('"'), MatchMode::IsolatedPhrase)
            }
        } else {
            (raw, MatchMode::Substring)
        };
        Self {
            term: term.to_lowercase(),
            mode,
            exclude: false,
        }
    }

    pub fn has_filter(&self) -> bool {
        !self.term.is_empty()
    }

    /// `Matches(value)`, with `value` already lowercased.
    pub fn matches(&self, value: &str) -> bool {
        if !self.has_filter() {
            return true;
        }
        if value.is_empty() {
            return self.exclude;
        }
        let found = match self.mode {
            MatchMode::Substring => value.contains(self.term.as_str()),
            MatchMode::IsolatedPhrase => isolated_phrase(value, &self.term),
            MatchMode::FullPhrase => value == self.term,
        };
        found != self.exclude
    }
}

/// .NET `\w` for the characters that show up in osu! metadata.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `(^|\b)term($|\b)`: an occurrence of `term` with a word boundary (or the text's edge) on
/// each side.
fn isolated_phrase(value: &str, term: &str) -> bool {
    let (Some(first), Some(last)) = (term.chars().next(), term.chars().next_back()) else {
        return false;
    };
    let mut from = 0;
    while let Some(pos) = value[from..].find(term) {
        let start = from + pos;
        let end = start + term.len();
        let before = value[..start].chars().next_back();
        let after = value[end..].chars().next();
        let start_ok = before.is_none_or(|b| is_word(b) != is_word(first));
        let end_ok = after.is_none_or(|a| is_word(last) != is_word(a));
        if start_ok && end_ok {
            return true;
        }
        from = start + first.len_utf8();
    }
    false
}

/// osu!lazer's `BeatmapOnlineStatus` values, -4 LocallyModified .. 4 Loved.
const STATUS_VALUES: [i8; 9] = [-4, -3, -2, -1, 0, 1, 2, 3, 4];
/// `Enum.GetNames` order: .NET sorts by the unsigned value, so 0..4 come before -4..-1.
const STATUS_NAMES: [(&str, i8); 9] = [
    ("pending", 0),
    ("ranked", 1),
    ("approved", 2),
    ("qualified", 3),
    ("loved", 4),
    ("locallymodified", -4),
    ("none", -3),
    ("graveyard", -2),
    ("wip", -1),
];

/// `FilterCriteria.OptionalSet<BeatmapOnlineStatus>` as a bit per status (bit = value + 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusSet(u16);

impl StatusSet {
    const ALL: StatusSet = StatusSet(0x1ff);

    pub fn contains(self, status: i8) -> bool {
        (-4..=4).contains(&status) && self.0 & (1 << (status + 4)) != 0
    }

    fn of(values: impl IntoIterator<Item = i8>) -> Self {
        StatusSet(values.into_iter().fold(0, |acc, v| acc | (1 << (v + 4))))
    }
}

/// Everything the search box and the controls ask for.
#[derive(Debug, Clone, PartialEq)]
pub struct Criteria {
    pub stars: Range<f64>,
    pub ar: Range<f32>,
    pub hp: Range<f32>,
    pub cs: Range<f32>,
    pub od: Range<f32>,
    pub length: Range<f64>,
    pub bpm: Range<f64>,
    pub status: StatusSet,
    /// Unix ms; never-played difficulties compare as [`DATE_MIN`].
    pub last_played: Range<i64>,
    pub creator: TextFilter,
    pub artist: TextFilter,
    pub title: TextFilter,
    pub diff: TextFilter,
    pub source: TextFilter,
    pub tags: Vec<TextFilter>,
    pub terms: Vec<TextFilter>,
    pub search_number: Option<i32>,
    /// Keywords osu!stable data cannot back, in the order typed.
    pub skipped: Vec<String>,
}

impl Default for Criteria {
    fn default() -> Self {
        Self {
            stars: Range::default(),
            ar: Range::default(),
            hp: Range::default(),
            cs: Range::default(),
            od: Range::default(),
            length: Range::default(),
            bpm: Range::default(),
            status: StatusSet::ALL,
            last_played: Range::default(),
            creator: TextFilter::default(),
            artist: TextFilter::default(),
            title: TextFilter::default(),
            diff: TextFilter::default(),
            source: TextFilter::default(),
            tags: Vec::new(),
            terms: Vec::new(),
            search_number: None,
            skipped: Vec::new(),
        }
    }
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

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

// ---------------------------------------------------------------------------------------------
// Parser (FilterQueryParser.cs)
// ---------------------------------------------------------------------------------------------

/// `FilterQueryParser.ApplyQueries` plus the `SearchText` setter, against "now" = `now_ms`.
pub fn parse_query(query: &str, now_ms: i64) -> Criteria {
    let mut c = Criteria::default();
    let mut remaining = query.to_string();
    for m in keyword_matches(query) {
        let key = m.key.to_lowercase();
        if try_keyword(&mut c, &key, &m.value, m.op, now_ms) {
            remaining = remaining.replace(m.text, "");
        }
    }
    apply_search_text(&mut c, &remaining);
    c
}

struct KeywordMatch<'a> {
    text: &'a str,
    key: &'a str,
    op: Operator,
    value: String,
}

/// Every match of `\b(?<key>\w+)(?<op>(!?(:|=)|(>|<)(:|=)?))(?<value>("".*?""[!]?)|(\S*))`.
/// The key starts a run of word characters and must be the whole run (the operator characters
/// are not word characters, so a shorter key can never be followed by one).
fn keyword_matches(query: &str) -> Vec<KeywordMatch<'_>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < query.len() {
        let rest = &query[pos..];
        let Some(c) = rest.chars().next() else { break };
        let prev_word = query[..pos].chars().next_back().is_some_and(is_word);
        if !is_word(c) || prev_word {
            pos += c.len_utf8();
            continue;
        }
        let key_len: usize = rest
            .char_indices()
            .find(|(_, ch)| !is_word(*ch))
            .map_or(rest.len(), |(i, _)| i);
        let after_key = &rest[key_len..];
        let Some((op, op_len)) = parse_operator(after_key) else {
            pos += key_len;
            continue;
        };
        let value_start = key_len + op_len;
        let value_text = &rest[value_start..];
        let value_len = quoted_value_len(value_text).unwrap_or_else(|| {
            value_text
                .char_indices()
                .find(|(_, ch)| ch.is_whitespace())
                .map_or(value_text.len(), |(i, _)| i)
        });
        let end = value_start + value_len;
        out.push(KeywordMatch {
            text: &rest[..end],
            key: &rest[..key_len],
            op,
            value: rest[value_start..end].to_string(),
        });
        pos += end.max(1);
    }
    out
}

fn parse_operator(s: &str) -> Option<(Operator, usize)> {
    let b = s.as_bytes();
    let eq = |i: usize| b.get(i).is_some_and(|&c| c == b':' || c == b'=');
    match b.first()? {
        b'!' if eq(1) => Some((Operator::NotEqual, 2)),
        b':' | b'=' => Some((Operator::Equal, 1)),
        b'<' if eq(1) => Some((Operator::LessOrEqual, 2)),
        b'<' => Some((Operator::Less, 1)),
        b'>' if eq(1) => Some((Operator::GreaterOrEqual, 2)),
        b'>' => Some((Operator::Greater, 1)),
        _ => None,
    }
}

/// `".*?"[!]?`: a quote, the shortest run to the next quote on the line, and an optional `!`.
fn quoted_value_len(s: &str) -> Option<usize> {
    let body = s.strip_prefix('"')?;
    let close = body.find(['"', '\n'])?;
    if body[close..].starts_with('\n') {
        return None;
    }
    let len = 1 + close + 1;
    Some(if s[len..].starts_with('!') { len + 1 } else { len })
}

fn try_keyword(c: &mut Criteria, key: &str, value: &str, op: Operator, now: i64) -> bool {
    match key {
        "star" | "stars" | "sr" => range_f64(&mut c.stars, op, value, 0.0),
        "ar" => range_f32(&mut c.ar, op, value, 0.05),
        "dr" | "hp" => range_f32(&mut c.hp, op, value, 0.05),
        "cs" => range_f32(&mut c.cs, op, value, 0.05),
        "od" => range_f32(&mut c.od, op, value, 0.05),
        "bpm" => range_f64(&mut c.bpm, op, value, 0.5),
        "length" => length_range(&mut c.length, op, value),
        "lastplayed" => date_ago_range(&mut c.last_played, op, value, now),
        "ranked" | "created" | "submitted" | "divisor" => {
            let valid = if key == "divisor" {
                parse_digits_i32(value).is_some()
            } else {
                valid_date_filter(op, value)
            };
            if valid {
                c.skipped.push(key.to_string());
            }
            valid
        }
        "played" => {
            let Some(mut played) = parse_bool(value) else {
                return false;
            };
            if op == Operator::NotEqual {
                played = !played;
            }
            let r = &mut c.last_played;
            if played {
                r.min = Some(DATE_MIN);
                r.max = Some(DATE_MAX);
                r.lower_inclusive = false;
            } else {
                r.min = Some(DATE_MIN);
                r.max = Some(DATE_MIN);
                r.lower_inclusive = true;
                r.upper_inclusive = true;
            }
            true
        }
        "status" => status_set(&mut c.status, op, value),
        "creator" | "author" | "mapper" => text(&mut c.creator, op, value),
        "artist" => text(&mut c.artist, op, value),
        "title" => text(&mut c.title, op, value),
        "diff" => text(&mut c.diff, op, value),
        "source" => text(&mut c.source, op, value),
        "tag" => {
            // lazer adds the tag filter and consumes the keyword whatever the operator.
            let mut f = TextFilter::default();
            text(&mut f, op, value);
            c.tags.push(f);
            true
        }
        _ => false,
    }
}

fn text(f: &mut TextFilter, op: Operator, value: &str) -> bool {
    match op {
        Operator::Equal | Operator::NotEqual => {
            let exclude = f.exclude || op == Operator::NotEqual;
            *f = TextFilter::new(value);
            f.exclude = exclude;
            true
        }
        _ => false,
    }
}

/// `float.TryParse(value, NumberStyles.AllowDecimalPoint, InvariantCulture)`.
fn parse_decimal(value: &str) -> Option<f64> {
    let digits = value.bytes().filter(u8::is_ascii_digit).count();
    let dots = value.bytes().filter(|&b| b == b'.').count();
    (digits > 0 && dots <= 1 && digits + dots == value.len())
        .then(|| value.parse::<f64>().ok())
        .flatten()
}

/// `int.TryParse(value, NumberStyles.None)`.
fn parse_digits_i32(value: &str) -> Option<i32> {
    (!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
        .then(|| value.parse().ok())
        .flatten()
}

fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "1" | "yes" => Some(true),
        "0" | "no" => Some(false),
        v if v.trim().eq_ignore_ascii_case("true") => Some(true),
        v if v.trim().eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

fn range_f32(r: &mut Range<f32>, op: Operator, value: &str, tolerance: f32) -> bool {
    let Some(v) = parse_decimal(value).map(|v| v as f32) else {
        return false;
    };
    r.invert = false;
    match op {
        Operator::NotEqual | Operator::Equal => {
            r.invert = op == Operator::NotEqual;
            r.min = Some(v - tolerance);
            r.max = Some(v + tolerance);
            if tolerance == 0.0 {
                r.lower_inclusive = true;
                r.upper_inclusive = true;
            }
        }
        Operator::Greater => r.min = Some(v + tolerance),
        Operator::GreaterOrEqual => r.min = Some(v - tolerance),
        Operator::Less => r.max = Some(v - tolerance),
        Operator::LessOrEqual => r.max = Some(v + tolerance),
    }
    true
}

fn range_f64(r: &mut Range<f64>, op: Operator, value: &str, tolerance: f64) -> bool {
    parse_decimal(value).is_some_and(|v| set_range_f64(r, op, v, tolerance))
}

fn set_range_f64(r: &mut Range<f64>, op: Operator, v: f64, tolerance: f64) -> bool {
    r.invert = false;
    match op {
        Operator::NotEqual | Operator::Equal => {
            r.invert = op == Operator::NotEqual;
            r.min = Some(v - tolerance);
            r.max = Some(v + tolerance);
            if tolerance == 0.0 {
                r.lower_inclusive = true;
                r.upper_inclusive = true;
            }
        }
        Operator::Greater => r.min = Some(v + tolerance),
        Operator::GreaterOrEqual => {
            r.min = Some(v - tolerance);
            if tolerance == 0.0 {
                r.lower_inclusive = true;
            }
        }
        Operator::Less => r.max = Some(v - tolerance),
        Operator::LessOrEqual => {
            r.max = Some(v + tolerance);
            if tolerance == 0.0 {
                r.upper_inclusive = true;
            }
        }
    }
    true
}

/// The generic `tryUpdateCriteriaRange<T>` (used for dates): no tolerance, keeps `invert`.
fn set_range_exact<T: Copy>(r: &mut Range<T>, op: Operator, v: T) {
    match op {
        Operator::NotEqual | Operator::Equal => {
            if op == Operator::NotEqual {
                r.invert = true;
            }
            r.lower_inclusive = true;
            r.upper_inclusive = true;
            r.min = Some(v);
            r.max = Some(v);
        }
        Operator::Greater => {
            r.lower_inclusive = false;
            r.min = Some(v);
        }
        Operator::GreaterOrEqual => {
            r.lower_inclusive = true;
            r.min = Some(v);
        }
        Operator::Less => {
            r.upper_inclusive = false;
            r.max = Some(v);
        }
        Operator::LessOrEqual => {
            r.upper_inclusive = true;
            r.max = Some(v);
        }
    }
}

/// Splits `s` into `<number><unit>` parts in the order `units` allows, each at most once;
/// `int_units` take whole numbers only. `None` when anything is left over.
fn unit_parts<'a>(s: &'a str, units: &[char], int_units: &[char]) -> Option<Vec<(char, &'a str)>> {
    let mut parts = Vec::new();
    let mut rest = s;
    let mut next_unit = 0;
    while !rest.is_empty() {
        let int_len = rest.bytes().take_while(u8::is_ascii_digit).count();
        if int_len == 0 {
            return None;
        }
        let mut len = int_len;
        if rest[len..].starts_with('.') {
            let frac = rest[len + 1..].bytes().take_while(u8::is_ascii_digit).count();
            if frac > 0 {
                len += 1 + frac;
            }
        }
        let unit = rest[len..].chars().next()?;
        let idx = units[next_unit..].iter().position(|&u| u == unit)? + next_unit;
        if len != int_len && int_units.contains(&unit) {
            return None;
        }
        parts.push((unit, &rest[..len]));
        rest = &rest[len + unit.len_utf8()..];
        next_unit = idx + 1;
    }
    Some(parts)
}

fn is_number(s: &str, allow_fraction: bool) -> bool {
    let mut it = s.splitn(2, '.');
    let int = it.next().unwrap_or("");
    let frac = it.next();
    !int.is_empty()
        && int.bytes().all(|b| b.is_ascii_digit())
        && frac.is_none_or(|f| allow_fraction && !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
}

/// `tryUpdateLengthRange`: `h:m:s` / `m:s`, `1h2m3s` style, or bare seconds.
fn length_range(r: &mut Range<f64>, op: Operator, value: &str) -> bool {
    // (value, unit) from the smallest unit up, as lazer lists them.
    let parts: Vec<(&str, char)> = if let Some(colon) = colon_parts(value) {
        colon
    } else if let Some(units) = unit_parts(value, &['h', 'm', 's'], &[]) {
        units.into_iter().rev().map(|(u, v)| (v, u)).collect()
    } else if is_number(value, true) {
        vec![(value, 's')]
    } else {
        return false;
    };
    let mut total = 0.0;
    let mut min_scale = 3_600_000.0f64;
    for (i, (num, unit)) in parts.iter().enumerate() {
        let Some(len) = parse_decimal(num) else {
            return false;
        };
        if i != parts.len() - 1 && len >= 60.0 {
            return false;
        }
        if i != 0 && num.contains('.') {
            return false;
        }
        let scale = match unit {
            's' => 1000.0,
            'm' => 60_000.0,
            _ => 3_600_000.0,
        };
        total += len * scale;
        min_scale = min_scale.min(scale);
    }
    set_range_f64(r, op, total, min_scale / 2.0)
}

/// `^((?<hours>\d+):)?(?<minutes>\d+):(?<seconds>\d+)$`, smallest unit first.
fn colon_parts(value: &str) -> Option<Vec<(&str, char)>> {
    let pieces: Vec<&str> = value.split(':').collect();
    if !(2..=3).contains(&pieces.len()) || !pieces.iter().all(|p| is_number(p, false)) {
        return None;
    }
    let units = ['s', 'm', 'h'];
    Some(pieces.iter().rev().zip(units).map(|(p, u)| (*p, u)).collect())
}

/// `tryUpdateDateAgoRange`: `5d`, `1y6M`, `48h120s`, bare days; `=`/`!=` are refused and the
/// operator flips (`>5d` = before five days ago).
fn date_ago_range(r: &mut Range<i64>, op: Operator, value: &str, now: i64) -> bool {
    let op = match op {
        Operator::Equal | Operator::NotEqual => return false,
        Operator::Less => Operator::Greater,
        Operator::LessOrEqual => Operator::GreaterOrEqual,
        Operator::Greater => Operator::Less,
        Operator::GreaterOrEqual => Operator::LessOrEqual,
    };
    let parts = match unit_parts(value, &['y', 'M', 'd', 'h', 'm', 's'], &['y', 'M']) {
        Some(p) if !p.is_empty() => p,
        Some(_) => return false,
        None if is_number(value, true) => vec![('d', value)],
        None => return false,
    };
    let mut at = now;
    // lazer applies seconds first, then minutes, hours, days, months, years.
    for unit in ['s', 'm', 'h', 'd', 'M', 'y'] {
        let Some((_, num)) = parts.iter().find(|(u, _)| *u == unit) else {
            continue;
        };
        let Some(len) = parse_decimal(num) else {
            return false;
        };
        let next = match unit {
            's' => add_ms(at, -len * 1000.0),
            'm' => add_ms(at, -len * 60_000.0),
            'h' => add_ms(at, -len * 3_600_000.0),
            'd' => add_ms(at, -len * DAY_MS as f64),
            'M' => add_months(at, -(len as i64)),
            _ => add_months(at, -(len as i64).saturating_mul(12)),
        };
        match next {
            Some(v) => at = v,
            None => {
                at = DATE_MIN + 1;
                break;
            }
        }
    }
    set_range_exact(r, op, at);
    true
}

/// `tryUpdateRankedDateRange`'s checks: `yyyy`, `yyyy-mm`, `yyyy-mm-dd` (`-`, `/` or `.`), a
/// real date, and no step past year 9999.
fn valid_date_filter(op: Operator, value: &str) -> bool {
    let pieces: Vec<&str> = value.split(['-', '/', '.']).collect();
    if pieces.len() > 3 || !pieces.iter().all(|p| is_number(p, false)) {
        return false;
    }
    let num = |i: usize| pieces.get(i).map(|p| p.parse::<i64>().unwrap_or(i64::MAX));
    let (year, month, day) = (num(0).unwrap_or(0), num(1), num(2));
    if !(1..=9999).contains(&year) {
        return false;
    }
    let m = month.unwrap_or(1);
    if !(1..=12).contains(&m) {
        return false;
    }
    let d = day.unwrap_or(1);
    if d < 1 || d > i64::from(days_in_month(year, m as u32)) {
        return false;
    }
    // `<=`, `>`, `=` and `!=` step one year / month / day past the given date.
    let steps = !matches!(op, Operator::Less | Operator::GreaterOrEqual);
    let last_day = year == 9999
        && (month.is_none() || (m == 12 && (day.is_none() || d == 31)));
    !(steps && last_day)
}

/// `TryUpdateCriteriaSet<BeatmapOnlineStatus>`.
fn status_set(set: &mut StatusSet, op: Operator, value: &str) -> bool {
    let matching = if value.contains(',') {
        let mut parsed = Vec::new();
        for piece in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let Some(v) = parse_status(piece) else {
                return false;
            };
            parsed.push(v);
        }
        match op {
            Operator::Equal => StatusSet::of(parsed.into_iter().filter(|v| (-4..=4).contains(v)).map(|v| v as i8)),
            Operator::NotEqual => StatusSet::of(
                STATUS_VALUES.into_iter().filter(|v| !parsed.contains(&i32::from(*v))),
            ),
            _ => return false,
        }
    } else {
        let Some(pivot) = parse_status(value) else {
            return false;
        };
        StatusSet::of(STATUS_VALUES.into_iter().filter(|&v| {
            let v = i32::from(v);
            match op {
                Operator::Less => v < pivot,
                Operator::LessOrEqual => v <= pivot,
                Operator::Equal => v == pivot,
                Operator::GreaterOrEqual => v >= pivot,
                Operator::Greater => v > pivot,
                Operator::NotEqual => v != pivot,
            }
        }))
    };
    set.0 &= matching.0;
    true
}

/// `tryParseEnum`: exact name or number (`Enum.TryParse`), else the first name it prefixes.
fn parse_status(value: &str) -> Option<i32> {
    let lower = value.trim().to_lowercase();
    if let Some((_, v)) = STATUS_NAMES.iter().find(|(n, _)| *n == lower) {
        return Some(i32::from(*v));
    }
    if let Ok(n) = value.trim().parse::<i32>() {
        return Some(n);
    }
    let lower = value.to_lowercase();
    STATUS_NAMES
        .iter()
        .find(|(n, _)| n.starts_with(lower.as_str()))
        .map(|(_, v)| i32::from(*v))
}

/// The `SearchText` setter: `[diff name]`, quoted phrases, then words split on spaces.
fn apply_search_text(c: &mut Criteria, value: &str) {
    let mut remaining = value.to_string();
    // `(^|\s)\[(.*)(\]\s|$)`: `.*` is greedy, so the match runs from the bracket to the end.
    let bracket = value
        .char_indices()
        .find(|&(i, ch)| ch == '[' && (i == 0 || value[..i].chars().next_back().is_some_and(char::is_whitespace)));
    if let Some((i, _)) = bracket {
        let start = if i == 0 { 0 } else { i - value[..i].chars().next_back().map_or(0, char::len_utf8) };
        let line_end = value[i..].find('\n').map_or(value.len(), |n| i + n);
        c.diff = TextFilter::new(value[i + 1..line_end].trim_matches(']'));
        remaining = remaining.replace(&value[start..line_end], "");
    }
    // `("[^"]+"[!]?)` over the whole text.
    let mut pos = 0;
    while let Some(open) = value[pos..].find('"').map(|o| pos + o) {
        let Some(close) = value[open + 1..].find('"').map(|c| open + 1 + c) else {
            break;
        };
        if close == open + 1 {
            pos = open + 1;
            continue;
        }
        let end = if value[close + 1..].starts_with('!') { close + 2 } else { close + 1 };
        let segment = &value[open..end];
        c.terms.push(TextFilter::new(segment));
        remaining = remaining.replace(segment, "");
        pos = end;
    }
    c.terms.extend(remaining.split(' ').filter(|w| !w.is_empty()).map(TextFilter::new));
    c.search_number = match c.terms.as_slice() {
        [only] => only.term.trim().parse().ok(),
        _ => None,
    };
}

// ---------------------------------------------------------------------------------------------
// Matching (BeatmapCarouselFilterMatching.cs)
// ---------------------------------------------------------------------------------------------

/// Native star rating of a difficulty (lazer filters and sorts converts by it too).
pub fn native_stars(mode: u8, stats: &DiffStats) -> f64 {
    stats.stars[usize::from(mode.min(3))]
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
                [
                    name,
                    &lower.creator,
                    &lower.artist,
                    &lower.artist_unicode,
                    &lower.title,
                    &lower.title_unicode,
                    &lower.source,
                    &lower.tags,
                    &lower.folder,
                ]
                .iter()
                .any(|field| t.matches(field))
            });
            let number_match = !text_match
                && c.search_number.is_some_and(|n| {
                    (stats.beatmap_id != 0 && stats.beatmap_id == n) || set.entry.set_id == n
                });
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
        if c.last_played.has_filter()
            && !c.last_played.is_in_range(stats.last_played_ms.unwrap_or(DATE_MIN))
        {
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
        for (f, a, b) in [
            (&c.artist, &lower.artist, &lower.artist_unicode),
            (&c.title, &lower.title, &lower.title_unicode),
        ] {
            if f.has_filter() {
                let ok = if f.exclude {
                    f.matches(a) && f.matches(b)
                } else {
                    f.matches(a) || f.matches(b)
                };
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
            let ok = if f.exclude {
                tags.all(|t| f.matches(t))
            } else {
                tags.any(|t| f.matches(t))
            };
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
    a.chars()
        .flat_map(char::to_uppercase)
        .cmp(b.chars().flat_map(char::to_uppercase))
        .then_with(|| b.cmp(a))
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
struct Card {
    set: usize,
    diffs: Vec<usize>,
}

fn aggregate_max(set: &IndexedMapset, f: impl Fn(&DiffStats) -> f64) -> Option<f64> {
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
        SortMode::Artist => compare_text(&ea.artist, &eb.artist)
            .then_with(|| compare_text(&ea.title, &eb.title)),
        SortMode::Title => compare_text(&ea.title, &eb.title),
        SortMode::Author => compare_text(&ea.creator, &eb.creator),
        SortMode::Source => compare_text(&sa.source, &sb.source),
        SortMode::Difficulty => cmp_f(
            native_stars(ea.diffs[a.diffs[0]].mode, one(sa, a)),
            native_stars(eb.diffs[b.diffs[0]].mode, one(sb, b)),
        ),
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
        GroupMode::RankedStatus => vec![by_status(
            set.diff_stats.iter().map(|d| d.status).max().unwrap_or(crate::songs_index::STATUS_UNKNOWN),
        )],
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
            let found: Vec<GroupDef> = g
                .collections
                .iter()
                .enumerate()
                .filter(|(_, c)| c.md5s.contains(&s.md5))
                .map(|(n, c)| group(n as i64, c.name.clone()))
                .collect();
            if found.is_empty() {
                vec![group(i64::from(i32::MAX), "Not in collection")]
            } else {
                found
            }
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
    pub fn filter(
        &self,
        query: &str,
        opts: &SongsFilterOptions,
        collections: &[Collection],
        limit: usize,
    ) -> FilterOutcome {
        self.filter_at(query, opts, collections, limit, now_ms())
    }

    /// [`filter`](Self::filter) against a given "now" (unix ms) for `lastplayed` and date groups.
    pub fn filter_at(
        &self,
        query: &str,
        opts: &SongsFilterOptions,
        collections: &[Collection],
        limit: usize,
        now: i64,
    ) -> FilterOutcome {
        let criteria = parse_query(query, now);
        let ctx = MatchContext {
            c: &criteria,
            opts,
            collection: opts
                .collection
                .as_ref()
                .and_then(|name| collections.iter().find(|c| &c.name == name)),
        };
        let split = splits_difficulties(opts);

        let mut cards = Vec::new();
        for (set_idx, set) in self.mapsets.iter().enumerate() {
            if opts.online_only && set.entry.set_id <= 0 {
                continue;
            }
            let mut matched: Vec<usize> =
                (0..set.entry.diffs.len()).filter(|&i| ctx.diff_matches(set, i)).collect();
            if matched.is_empty() {
                continue;
            }
            // `compareDifficulty`: inside a set, by mode then stars.
            matched.sort_by(|&x, &y| {
                let (dx, dy) = (&set.entry.diffs[x], &set.entry.diffs[y]);
                dx.mode.cmp(&dy.mode).then_with(|| {
                    native_stars(dx.mode, &set.diff_stats[x])
                        .partial_cmp(&native_stars(dy.mode, &set.diff_stats[y]))
                        .unwrap_or(Ordering::Equal)
                })
            });
            if split {
                cards.extend(matched.into_iter().map(|i| Card { set: set_idx, diffs: vec![i] }));
            } else {
                cards.push(Card { set: set_idx, diffs: matched });
            }
        }
        cards.sort_by(|a, b| compare_cards(self, a, b, opts.sort, split));

        let inputs = GroupInputs {
            opts,
            collections,
            player_name: &self.player_name,
            now,
        };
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
        let groups: Vec<GroupSummary> = if grouped {
            buckets
                .iter()
                .map(|(d, list)| GroupSummary { title: d.title.clone(), count: list.len() })
                .collect()
        } else {
            Vec::new()
        };
        let open = if grouped {
            opts.open_group
                .as_ref()
                .and_then(|t| buckets.iter().position(|(d, _)| &d.title == t))
                .or((!buckets.is_empty()).then_some(0))
        } else {
            (!buckets.is_empty()).then_some(0)
        };
        let open_cards: &[Card] = open.map_or(&[], |i| &buckets[i].1);
        let matches = open_cards
            .iter()
            .take(limit)
            .map(|card| self.card_entry(card))
            .collect();
        FilterOutcome {
            matches,
            matching: open_cards.len(),
            groups,
            open_group: if grouped { open.map(|i| buckets[i].0.title.clone()) } else { None },
            skipped: criteria.skipped,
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
mod tests {
    //! Cases mirror osu!lazer's `osu.Game.Tests/NonVisual/Filtering/FilterQueryParserTest.cs`
    //! and `FilterMatchingTest.cs` at `ppy-osu-131fe72`.
    use super::*;

    /// 2026-03-31 12:00 UTC.
    const NOW: i64 = 1_774_958_400_000;

    fn p(q: &str) -> Criteria {
        parse_query(q, NOW)
    }

    fn term_list(c: &Criteria) -> Vec<(&str, MatchMode)> {
        c.terms.iter().map(|t| (t.term.as_str(), t.mode)).collect()
    }

    #[test]
    fn bare_words_quotes_and_full_phrases() {
        assert_eq!(p("looking for a beatmap").terms.len(), 4);
        let c = p("looking for \"a beatmap\"! like \"this\"");
        assert_eq!(term_list(&c), [
            ("a beatmap", MatchMode::FullPhrase),
            ("this", MatchMode::IsolatedPhrase),
            ("looking", MatchMode::Substring),
            ("for", MatchMode::Substring),
            ("like", MatchMode::Substring),
        ]);
        let c = p("looking for \"circles!\"!");
        assert_eq!(term_list(&c)[0], ("circles!", MatchMode::FullPhrase));
        assert_eq!(c.terms.len(), 3);
        let c = p("\"!");
        assert_eq!(term_list(&c), [("!", MatchMode::IsolatedPhrase)]);
    }

    #[test]
    fn star_ar_hp_od_bpm_ranges() {
        for k in ["star", "stars", "sr"] {
            let c = p(&format!("{k}<4 easy"));
            assert_eq!(c.stars.max, Some(4.0));
            assert_eq!(c.stars.min, None);
            assert_eq!(term_list(&c), [("easy", MatchMode::Substring)]);
        }
        let c = p("stars>=6");
        assert_eq!(c.stars.min, Some(6.0));
        assert!(c.stars.lower_inclusive);
        let c = p("ar>=9 difficult");
        let min = c.ar.min.unwrap();
        assert!(min > 8.9 && min < 9.0 && c.ar.max.is_none());
        for q in ["dr>2 quite specific dr<:6", "hp>2 quite specific hp<=6"] {
            let c = p(q);
            assert_eq!(c.terms.len(), 2);
            assert!(c.hp.min.unwrap() > 2.0 && c.hp.min.unwrap() < 2.1);
            assert!(c.hp.max.unwrap() > 6.0 && c.hp.max.unwrap() < 6.1);
        }
        let c = p("od>4 easy od<8");
        assert!(c.od.min.unwrap() > 4.0 && c.od.max.unwrap() < 8.0 && c.od.max.unwrap() > 7.9);
        let c = p("bpm=200");
        assert_eq!((c.bpm.min, c.bpm.max), (Some(199.5), Some(200.5)));
        let c = p("bpm>:200 gotta go fast");
        assert_eq!((c.bpm.min, c.bpm.max), (Some(199.5), None));
        assert_eq!(c.terms.len(), 3);
        let c = p("cs!=4");
        assert!(c.cs.invert && !c.cs.is_in_range(4.0) && c.cs.is_in_range(5.0));
    }

    #[test]
    fn length_formats_and_tolerance() {
        let ok = [
            ("23s", 23_000.0, 1000.0),
            ("9m", 540_000.0, 60_000.0),
            ("0.25h", 900_000.0, 3_600_000.0),
            ("70", 70_000.0, 1000.0),
            ("7m27s", 447_000.0, 1000.0),
            ("7:27", 447_000.0, 1000.0),
            ("1h2m3s", 3_723_000.0, 1000.0),
            ("1h2m3.5s", 3_723_500.0, 1000.0),
            ("1:2:3", 3_723_000.0, 1000.0),
            ("1:02:03", 3_723_000.0, 1000.0),
            ("6", 6000.0, 1000.0),
            ("6.5", 6500.0, 1000.0),
            ("6.5s", 6500.0, 1000.0),
            ("6.5m", 390_000.0, 60_000.0),
            ("6h5m", 21_900_000.0, 60_000.0),
            ("65m", 3_900_000.0, 60_000.0),
            ("90s", 90_000.0, 1000.0),
            ("80m20s", 4_820_000.0, 1000.0),
            ("1h20s", 3_620_000.0, 1000.0),
        ];
        for (q, ms, scale) in ok {
            let c = p(&format!("length={q} time"));
            assert_eq!(term_list(&c), [("time", MatchMode::Substring)], "{q}");
            assert_eq!(c.length.min, Some(ms - scale / 2.0), "{q}");
            assert_eq!(c.length.max, Some(ms + scale / 2.0), "{q}");
        }
        for q in ["7.5m27s", "7m27", "7m7m7m", "7m70s", "5s6m", "0:", ":0", "0:3:", "3:15.5"] {
            assert!(!p(&format!("length={q} time")).length.has_filter(), "{q}");
        }
        // lazer quirk: an empty value reads as 0 within half an hour.
        let c = p("length:");
        assert_eq!((c.length.min, c.length.max), (Some(-1_800_000.0), Some(1_800_000.0)));
        let c = p("length<3:00");
        assert_eq!(c.length.max, Some(179_500.0));
    }

    #[test]
    fn divisor_ranked_and_submitted_are_checked_then_skipped() {
        let c = p("that's a time signature alright! divisor:12");
        assert_eq!(c.terms.len(), 5);
        assert_eq!(c.skipped, ["divisor"]);
        for q in [
            "ranked<2012", "ranked<2012.03", "ranked<2012/03/05", "ranked<2012-3-5", "ranked<=2012",
            "ranked>2012-3-5", "ranked>=2012", "ranked=2012-03", "ranked=2012-03-05",
            "submitted<2012", "created<2012-3-5", "submitted>=2012/03/05",
        ] {
            let c = p(q);
            assert_eq!(c.skipped.len(), 1, "{q}");
            assert!(c.terms.is_empty(), "{q}");
        }
        for q in [
            "ranked<0", "ranked=99999", "ranked>=2012-03-05-04", "submitted>=2012/03.05-04",
            "created<0", "ranked=2012-13", "ranked=2011-02-29", "ranked<=9999", "divisor<nah",
        ] {
            let c = p(q);
            assert!(c.skipped.is_empty(), "{q}");
            assert_eq!(c.terms.len(), 1, "{q} stays search text");
        }
        assert_eq!(p("ranked<9999").skipped, ["ranked"]);
    }

    #[test]
    fn status_sets_follow_enum_order_and_prefixes() {
        let has = |c: &Criteria, v: i8| c.status.contains(v);
        assert!(has(&p("status=r"), 1));
        let c = p("I want the pp status=ranked");
        assert_eq!(c.terms.len(), 4);
        assert!(has(&c, 1) && !has(&c, 2));
        assert_eq!(p("status=ranked status=loved").status, StatusSet(0));
        let c = p("status!=r");
        assert!(!has(&c, 1) && has(&c, 4));
        let c = p("status=ranked,loved");
        assert!(has(&c, 1) && has(&c, 4) && !has(&c, 2));
        let c = p("status>=r");
        assert_eq!(STATUS_VALUES.iter().filter(|&&v| has(&c, v)).count(), 4);
        // Comma lists take only = and !=: not consumed, every status kept.
        assert_eq!(p("status>=r,l").status, StatusSet::ALL);
        // "l" is Loved: .NET lists names by unsigned value, so Loved comes before LocallyModified.
        let c = p("status>r status<l");
        assert_eq!(STATUS_VALUES.iter().filter(|&&v| has(&c, v)).copied().collect::<Vec<_>>(), [2, 3]);
        let c = p("status>r status=loved");
        assert!(has(&c, 4));
        assert_eq!(p("status=noidea").terms.len(), 1);
        assert!(has(&p("status=1"), 1) && !has(&p("status=1"), 2));
    }

    #[test]
    fn text_keywords() {
        for k in ["creator", "author", "mapper"] {
            let c = p(&format!("beatmap specifically by {k}=my_fav"));
            assert_eq!(c.terms.len(), 3);
            assert_eq!(c.creator.term, "my_fav");
        }
        let c = p("find me songs with title=\"a certain title\" please");
        assert_eq!(c.terms.len(), 5);
        assert_eq!((c.title.term.as_str(), c.title.mode), ("a certain title", MatchMode::IsolatedPhrase));
        let c = p("find me songs by artist=singer please");
        assert_eq!((c.artist.term.as_str(), c.artist.mode), ("singer", MatchMode::Substring));
        let c = p("really like artist=\"name with space\" yes");
        assert_eq!(c.terms.len(), 3);
        assert_eq!(c.artist.term, "name with space");
        let c = p("artist=\"The Only One\"!");
        assert!(c.terms.is_empty());
        assert_eq!((c.artist.term.as_str(), c.artist.mode), ("the only one", MatchMode::FullPhrase));
        let c = p("weird artist=double\"quote");
        assert_eq!(c.terms.len(), 1);
        assert_eq!(c.artist.term, "double\"quote");
        assert_eq!(p("artist=><something").artist.term, "><something");
        assert_eq!(p("unrecognised=keyword").terms.len(), 1);
        for q in ["cs=nope", "bpm>=bad"] {
            assert_eq!(p(q).terms.len(), 1, "{q}");
        }
        let c = p("find me songs with source=\"unit tests\" please");
        assert_eq!((c.source.term.as_str(), c.source.mode), ("unit tests", MatchMode::IsolatedPhrase));
        let c = p("tag=\"simple\" tag=\"clean\"!");
        assert_eq!(c.tags.iter().map(|t| (t.term.as_str(), t.mode)).collect::<Vec<_>>(), [
            ("simple", MatchMode::IsolatedPhrase),
            ("clean", MatchMode::FullPhrase),
        ]);
        // Unicode words are keys too, and every copy of a consumed keyword leaves the text.
        assert_eq!(p("ar>5 x ar>5").terms.len(), 1);
        assert_eq!(p("ゴースト=1").terms.len(), 1);
    }

    #[test]
    fn played_and_lastplayed() {
        for (v, played_match, never_match) in [
            ("0", false, true), ("false", false, true), ("no", false, true),
            ("1", true, false), ("true", true, false), ("yes", true, false),
        ] {
            let c = p(&format!("played={v}"));
            assert!(c.last_played.has_filter());
            assert_eq!(c.last_played.is_in_range(NOW), played_match, "{v}");
            assert_eq!(c.last_played.is_in_range(DATE_MIN), never_match, "{v}");
        }
        assert!(p("played!=1").last_played.is_in_range(DATE_MIN));
        for q in ["600", "0.5s", "120m", "48h120s", "10y24M", "10y60d120s", "0y0M2d", "1y1M2d"] {
            assert!(p(&format!("lastplayed<{q} time")).last_played.has_filter(), "{q}");
        }
        for q in [".5s", "7m27", "7m7m7m", "5s6m", "7d7y", "0:3:6", "0:3:", "\"three days\"", "0.1y0.1M2d", "0.99y0.99M2d", ""] {
            assert!(!p(&format!("played<{q} time")).last_played.has_filter(), "played<{q}");
            if !q.is_empty() && !q.starts_with('"') {
                assert!(!p(&format!("lastplayed<{q} time")).last_played.has_filter(), "lastplayed<{q}");
            }
        }
        let c = p("lastplayed>50");
        assert_eq!((c.last_played.min, c.last_played.max), (None, Some(NOW - 50 * DAY_MS)));
        let c = p("lastplayed<50");
        assert_eq!((c.last_played.min, c.last_played.max), (Some(NOW - 50 * DAY_MS), None));
        // 2026-03-31 minus 1 month is 2026-02-28 (the day clamps); then minus 1 year.
        let c = p("lastplayed>1M lastplayed<1y1M");
        let feb28 = days_from_civil(2026, 2, 28) * DAY_MS + 12 * 3_600_000;
        assert_eq!(c.last_played.max, Some(feb28));
        assert_eq!(c.last_played.min, Some(feb28 - 365 * DAY_MS));
        assert!(!p("lastplayed=50").last_played.has_filter());
        assert_eq!(p("lastplayed<10000y").last_played.min, Some(DATE_MIN + 1));
        // Leap day minus a year lands on the 28th.
        let leap = days_from_civil(2024, 2, 29) * DAY_MS;
        assert_eq!(add_months(leap, -12), Some(days_from_civil(2023, 2, 28) * DAY_MS));
        // lazer quirk: a never-played map counts as played long ago.
        assert!(p("lastplayed>5d").last_played.is_in_range(DATE_MIN));
    }

    #[test]
    fn diff_brackets_follow_lazer() {
        let maps = [
            ("Title1", "Diff1"),
            ("Title1", "Diff2"),
            ("My[Favourite]Song", "Expert"),
            ("Title", "My Favourite Diff"),
            ("Another One", "diff ]with [[ brackets]]]"),
            ("Diff in title", "a"),
            ("a", "Diff in diff"),
        ];
        let visible = |q: &str| -> Vec<usize> {
            let c = p(q);
            maps.iter()
                .enumerate()
                .filter(|(_, (title, diff))| {
                    let (t, d) = (title.to_lowercase(), diff.to_lowercase());
                    c.terms.iter().all(|f| f.matches(&d) || f.matches(&t)) && c.diff.matches(&d)
                })
                .map(|(i, _)| i)
                .collect()
        };
        let cases: [(&str, &[usize]); 19] = [
            ("[1]", &[0]),
            ("[1", &[0]),
            ("My[Favourite", &[2]),
            ("My[Favourite]", &[2]),
            ("My[Favourite]Song", &[2]),
            ("Favourite]", &[2]),
            ("[Diff", &[0, 1, 3, 4, 6]),
            ("[Diff]", &[0, 1, 3, 4, 6]),
            ("[Favourite]", &[3]),
            ("Title1 [Diff]", &[0, 1]),
            ("Title1[Diff]", &[]),
            ("[diff ]with]", &[4]),
            ("[diff ]with [[ brackets]]]]", &[4]),
            ("[Diff in title]", &[]),
            ("[Diff in diff]", &[6]),
            ("diff=Diff", &[0, 1, 3, 4, 6]),
            ("diff=Diff1", &[0]),
            ("diff=\"Diff\"", &[3, 4, 6]),
            ("diff=!\"Diff\"", &[]),
        ];
        for (q, want) in cases {
            assert_eq!(visible(q), want, "{q}");
        }
    }

    #[test]
    fn text_filter_matching_like_lazer() {
        // FilterMatchingTest's example beatmap, lowercased fields.
        let fields = ["the artist", "check unicode too", "title goes here", "titleunicode goes here", "the author", "unit tests", "look for tags too", "version as well"];
        let shown = |q: &str| {
            let c = p(q);
            c.terms.iter().all(|t| fields.iter().any(|f| t.matches(f)))
        };
        for (q, filtered) in [
            ("artist", false), ("artist title author", false), ("an artist", true), ("tags too", false),
            ("version", false), ("an auteur", true), ("unit", false),
            ("\"artist\"", false), ("\"arti\"", true), ("\"artist title author\"", true),
            ("\"artist\" \"title\" \"author\"", false), ("\"an artist\"", true), ("\"tags too\"", false),
            ("\"tags to\"", true), ("\"version\"", false), ("\"an auteur\"", true), ("\"Artist\"!", true),
            ("\"The Artist\"!", false), ("\"the artist\"!", false), ("\"unit tests\"!", false), ("\"\\\"", true),
        ] {
            assert_eq!(!shown(q), filtered, "{q}");
        }
        let title = "the artist \"quoted words\"";
        for (q, filtered) in [("\"quoted words\"", false), ("\"the artist\"", false), ("\"unknown\"", true)] {
            assert_eq!(!p(q).terms.iter().all(|t| t.matches(title)), filtered, "{q}");
        }
        let mut f = TextFilter::new("artist");
        f.exclude = true;
        assert!(!f.matches("the artist"));
        assert!(f.matches(""));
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
                    diffs: vec![
                        ("Expert", 0, ranked(st(0, 6.8, 150.0, "a2"))),
                        ("Oni", 1, ranked(st(1, 4.5, 150.0, "a3"))),
                        ("Easy", 0, easy),
                    ],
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

    #[test]
    fn default_filter_lists_every_set_with_diffs_by_mode_then_stars() {
        let idx = fixture();
        let out = run(&idx, "", &opts());
        assert_eq!(cards(&out), [
            "Ghost: Easy, Expert, Oni",
            "Freedom Dive: Four Dimensions, 7K Another",
            "Local: Hitsounds",
        ]);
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
        assert_eq!(cards(&run(&idx, "played=no", &opts())), [
            "Ghost: Expert, Oni",
            "Freedom Dive: 7K Another",
            "Local: Hitsounds",
        ]);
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
        assert_eq!(cards(&run(&idx, "", &taiko)), [
            "Ghost: Easy, Expert, Oni",
            "Freedom Dive: Four Dimensions",
            "Local: Hitsounds",
        ]);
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
        let order = |sort: SortMode| -> Vec<String> {
            run(&idx, "", &SongsFilterOptions { sort, ..opts() }).matches.into_iter().map(|e| e.title).collect()
        };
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
        assert_eq!(cards(&out), [
            "Local: Hitsounds",
            "Ghost: Easy",
            "Ghost: Oni",
            "Freedom Dive: 7K Another",
            "Ghost: Expert",
            "Freedom Dive: Four Dimensions",
        ]);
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
