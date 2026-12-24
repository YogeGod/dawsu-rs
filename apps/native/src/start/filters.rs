//! The song list's filters: the search box, stars, sort order, mode, group and collection, as the
//! Songs index takes them, and the words for them.

use super::grouped;
use dawsu_application::songs_filter::{GroupMode, SongsFilterOptions, SortMode};

/// What the toolbar is set to.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Filters {
    pub(super) query: String,
    pub(super) hide_offline: bool,
    pub(super) sort: SortMode,
    pub(super) mode: Option<u8>,
    pub(super) converts: bool,
    pub(super) group: GroupMode,
    /// The group title last clicked (sent with the search; the result says which one opened).
    pub(super) wanted_group: String,
    pub(super) collection: String,
    pub(super) stars: (f64, f64),
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            query: String::new(),
            hide_offline: false,
            sort: SortMode::DateAdded,
            mode: None,
            converts: true,
            group: GroupMode::None,
            wanted_group: String::new(),
            collection: String::new(),
            stars: (0.0, STARS_MAX),
        }
    }
}

impl Filters {
    /// `songsFilterRequest`: the search's filters; a star slider at its end sends no bound.
    pub(super) fn request(&self) -> SongsFilterOptions {
        let (min, max) = star_bounds(self.stars.0, self.stars.1);
        SongsFilterOptions {
            sort: self.sort,
            group: self.group,
            open_group: Some(self.wanted_group.clone()).filter(|g| self.group != GroupMode::None && !g.is_empty()),
            mode: self.mode,
            converts: self.converts,
            collection: Some(self.collection.clone()).filter(|c| !c.is_empty()),
            stars_min: (min > 0.0).then_some(min),
            stars_max: (max < STARS_MAX).then_some(max),
            online_only: self.hide_offline,
        }
    }

    /// The filters that narrow the list, in words.
    pub(super) fn names(&self) -> Vec<String> {
        active_songs_filters(self.mode, self.stars.0, self.stars.1, &self.collection, self.group == GroupMode::MyMaps)
    }

    /// Nothing narrows or groups the list: it is the whole library.
    pub(super) fn is_plain(&self) -> bool {
        self.query.trim().is_empty() && self.names().is_empty() && self.group == GroupMode::None && !self.hide_offline
    }

    /// Back to every mapset; the search box keeps its text.
    pub(super) fn clear(&mut self) {
        *self = Self { query: std::mem::take(&mut self.query), hide_offline: self.hide_offline, ..Self::default() };
    }
}

/// "1,284 mapsets".
pub(super) fn grouped_label(total: usize) -> String {
    format!("{} mapset{}", grouped(total), if total == 1 { "" } else { "s" })
}

/// `songsCountLabel`.
pub fn songs_count_label(total: usize, online: usize, hide_offline: bool) -> String {
    let all = format!("{} mapsets", grouped(total));
    if hide_offline { format!("{} online of {all}", grouped(online)) } else { all }
}

/// The star slider's top stop: "no limit" (10.1, as in osu!lazer).
pub const STARS_MAX: f64 = 10.1;

/// `starValue`: a star bound clamped to the slider and rounded to tenths.
pub fn star_value(v: f64) -> f64 {
    ((v.clamp(0.0, STARS_MAX) * 10.0) + 0.5).floor() / 10.0
}

/// The star bounds as `normalizeSongsFilters` keeps them: tenths, and the defaults when they
/// cross or touch.
pub fn star_bounds(min: f64, max: f64) -> (f64, f64) {
    let (min, max) = (star_value(min), star_value(max));
    if ((max - min) * 10.0 + 0.5).floor() < 1.0 { (0.0, STARS_MAX) } else { (min, max) }
}

/// `starsRangeLabel`.
pub fn stars_range_label(min: f64, max: f64) -> String {
    let fixed = crate::colour::fixed;
    format!("{} to {}", fixed(min, 1), if max >= STARS_MAX { "no limit".to_string() } else { fixed(max, 1) })
}

/// `activeSongsFilters`: the filters that narrow the list, in words.
pub fn active_songs_filters(mode: Option<u8>, min: f64, max: f64, collection: &str, my_maps: bool) -> Vec<String> {
    let (min, max) = star_bounds(min, max);
    let mut names = Vec::new();
    if let Some(label) = MODES.iter().find(|m| m.0 == mode && mode.is_some()).map(|m| m.1) {
        names.push(label.to_string());
    }
    if min > 0.0 || max < STARS_MAX {
        names.push(format!("stars {}", stars_range_label(min, max)));
    }
    if !collection.is_empty() {
        names.push(format!("collection \"{collection}\""));
    }
    if my_maps {
        names.push("My maps".into());
    }
    names
}

/// `skippedKeywordsNote`: search keywords osu!stable cannot back, as one sentence.
pub fn skipped_keywords_note(skipped: &[String]) -> String {
    let why = |k: &str| match k {
        "ranked" => Some("ranked dates"),
        "created" | "submitted" => Some("submitted dates"),
        "divisor" => Some("the beat divisor"),
        _ => None,
    };
    let mut keys: Vec<&str> = Vec::new();
    for k in skipped.iter().map(String::as_str).filter(|k| why(k).is_some()) {
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    if keys.is_empty() {
        return String::new();
    }
    let mut what: Vec<&str> = Vec::new();
    for w in keys.iter().filter_map(|k| why(k)) {
        if !what.contains(&w) {
            what.push(w);
        }
    }
    format!("Skipped {}: osu!stable does not store {}.", keys.iter().map(|k| format!("{k}=")).collect::<Vec<_>>().join(", "), what.join(" or "))
}

pub(super) const GROUPS: [(GroupMode, &str); 14] = [
    (GroupMode::None, "No groups"),
    (GroupMode::Artist, "Artist"),
    (GroupMode::Author, "Mapper"),
    (GroupMode::Bpm, "BPM"),
    (GroupMode::Collections, "Collections"),
    (GroupMode::DateAdded, "Date added"),
    (GroupMode::Difficulty, "Difficulty"),
    (GroupMode::LastPlayed, "Last played"),
    (GroupMode::Length, "Length"),
    (GroupMode::MyMaps, "My maps"),
    (GroupMode::RankAchieved, "Rank achieved"),
    (GroupMode::RankedStatus, "Ranked status"),
    (GroupMode::Source, "Source"),
    (GroupMode::Title, "Title"),
];

pub(super) const SORTS: [(SortMode, &str); 9] = [
    (SortMode::Artist, "Artist"),
    (SortMode::Author, "Mapper"),
    (SortMode::Bpm, "BPM"),
    (SortMode::DateAdded, "Date added"),
    (SortMode::Difficulty, "Difficulty"),
    (SortMode::LastPlayed, "Last played"),
    (SortMode::Length, "Length"),
    (SortMode::Source, "Source"),
    (SortMode::Title, "Title"),
];
pub(super) const MODES: [(Option<u8>, &str); 5] =
    [(None, "All modes"), (Some(0), "osu!"), (Some(1), "osu!taiko"), (Some(2), "osu!catch"), (Some(3), "osu!mania")];
