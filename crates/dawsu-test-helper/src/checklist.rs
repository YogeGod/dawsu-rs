//! "What to test" (plan 3.6): the checklist of what changed since the last test build.
//!
//! `tools/make-test-build.ps1` runs `dawsu-helper checklist build` after the build and the copy
//! both worked. It reads the last entry of `builds.json`, collects items from three sources
//! (CHANGELOG bullets, `feat`/`fix` commit subjects, numbered steps under "manual test" headings
//! in agent run logs; see [`sources`] and [`builder`]), carries over every item the owner has not
//! ticked, writes `checklist.json`, and only then appends the build to `builds.json`.
//!
//! The app reads `checklist.json` and writes `ticks.json` (only the app writes it). A tick is
//! keyed by the item's own `(build, hash)`: `build` is the key of the test build the item first
//! came with, so a recurring step that shows up again in a later build is a new, unticked item.
//! A dirty build's key carries the working-tree fingerprint (`<sha>-dirty-<fp8>`), so two
//! different dirty builds of one commit never share ticks.

pub mod builder;
pub mod sources;

use dawsu_foundation::digest::sha256_hex;
use dawsu_foundation::safe_write;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

/// File format version of `checklist.json`, `ticks.json` and `builds.json`.
pub const VERSION: u32 = 1;
/// Ticks kept in `ticks.json` (oldest dropped first).
pub const TICKS_KEEP: usize = 5_000;
/// Entries kept in `builds.json` (oldest dropped first).
pub const BUILDS_KEEP: usize = 200;

/// Where an item came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// A bullet added to `CHANGELOG.md`.
    Changelog,
    /// A `feat` or `fix` commit subject.
    Commit,
    /// A numbered step under a "manual test" heading of an agent run log.
    RunLog,
}

impl Source {
    pub const ALL: [Source; 3] = [Source::Changelog, Source::Commit, Source::RunLog];

    /// The group title in the app.
    pub fn title(self) -> &'static str {
        match self {
            Source::Changelog => "From CHANGELOG",
            Source::Commit => "From commits",
            Source::RunLog => "From agent run logs",
        }
    }
}

/// One thing to test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// [`item_hash`] of `text`: with `build`, the key of the item's tick.
    pub hash: String,
    pub text: String,
    /// More lines (the steps under a numbered run-log item); shown on hover.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    pub source: Source,
    /// The run-log folder name, the short commit id, or `CHANGELOG.md`.
    pub label: String,
    /// The key of the test build this item first came with.
    pub build: String,
}

impl Item {
    pub fn new(source: Source, label: impl Into<String>, text: &str, detail: &str, build: &str) -> Item {
        let text = tidy(text);
        Item { hash: item_hash(&text), text, detail: detail.trim().to_owned(), source, label: label.into(), build: build.to_owned() }
    }
}

/// The list in `checklist.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checklist {
    pub v: u32,
    /// The key of the test build this list was made for.
    pub build: String,
    pub made_ms: u64,
    pub items: Vec<Item>,
    /// Run-log headings that name "manual" but gave no numbered items (`<folder>/<file>: <heading>`).
    #[serde(default)]
    pub unmatched: Vec<String>,
}

impl Checklist {
    /// True when `item` came with an earlier test build (it was carried over, unticked).
    pub fn is_earlier(&self, item: &Item) -> bool {
        item.build != self.build
    }

    /// Reads `checklist.json`. `Ok(None)` when there is none yet.
    pub fn load(path: &Path) -> Result<Option<Checklist>, String> {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|e| format!("{} is not a checklist: {e}", dawsu_foundation::display_path(path))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{} could not be read: {e}", dawsu_foundation::display_path(path))),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), dawsu_foundation::Error> {
        let json = serde_json::to_vec_pretty(self).expect("a checklist always serializes");
        safe_write::write_new(path, &json)
    }
}

/// One tick: the item's `(build, hash)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tick {
    pub build: String,
    pub hash: String,
}

/// `ticks.json`. Only the app writes it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticks {
    #[serde(default)]
    pub v: u32,
    #[serde(default)]
    pub ticks: Vec<Tick>,
}

impl Ticks {
    /// Reads `ticks.json`; a missing or broken file is no ticks.
    pub fn load(path: &Path) -> Ticks {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn is_ticked(&self, item: &Item) -> bool {
        self.ticks.iter().any(|t| t.build == item.build && t.hash == item.hash)
    }

    /// Ticks or unticks `item`. True when something changed.
    pub fn set(&mut self, item: &Item, on: bool) -> bool {
        let was = self.is_ticked(item);
        if on && !was {
            self.ticks.push(Tick { build: item.build.clone(), hash: item.hash.clone() });
            let over = self.ticks.len().saturating_sub(TICKS_KEEP);
            self.ticks.drain(..over);
        } else if !on && was {
            self.ticks.retain(|t| !(t.build == item.build && t.hash == item.hash));
        }
        on != was
    }

    pub fn save(&self, path: &Path) -> Result<(), dawsu_foundation::Error> {
        let file = Ticks { v: VERSION, ticks: self.ticks.clone() };
        safe_write::write_new(path, &serde_json::to_vec_pretty(&file).expect("ticks always serialize"))
    }
}

/// One test build in `builds.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildEntry {
    /// The build id the app shows: `<short sha>` or `<short sha>-dirty`.
    pub build: String,
    /// The full commit id (the anchor of the next list).
    pub commit: String,
    /// Working-tree fingerprint of a dirty build; empty for a clean one.
    #[serde(default)]
    pub fingerprint: String,
    pub time_ms: u64,
}

impl BuildEntry {
    /// The tick key of this build: the build id, plus the fingerprint for a dirty build.
    pub fn key(&self) -> String {
        build_key(&self.build, &self.fingerprint)
    }
}

/// See [`BuildEntry::key`].
pub fn build_key(build: &str, fingerprint: &str) -> String {
    if fingerprint.is_empty() { build.to_owned() } else { format!("{build}-{}", &fingerprint[..fingerprint.len().min(8)]) }
}

/// `builds.json`. Only `dawsu-helper checklist build` writes it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Builds {
    #[serde(default)]
    pub v: u32,
    #[serde(default)]
    pub builds: Vec<BuildEntry>,
}

impl Builds {
    /// Reads `builds.json`. A missing file is no builds; a broken one is an error (it is the anchor).
    pub fn load(path: &Path) -> Result<Builds, String> {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{} is broken: {e}", dawsu_foundation::display_path(path))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Builds::default()),
            Err(e) => Err(format!("{} could not be read: {e}", dawsu_foundation::display_path(path))),
        }
    }

    pub fn last(&self) -> Option<&BuildEntry> {
        self.builds.last()
    }

    /// Appends `entry` and writes the file.
    pub fn append(mut self, entry: BuildEntry, path: &Path) -> Result<(), dawsu_foundation::Error> {
        self.v = VERSION;
        self.builds.push(entry);
        let over = self.builds.len().saturating_sub(BUILDS_KEEP);
        self.builds.drain(..over);
        safe_write::write_new(path, &serde_json::to_vec_pretty(&self).expect("builds always serialize"))
    }
}

/// The text the hash is taken of: lower case, no `*`, `` ` `` or `_`, single spaces, no
/// trailing `.` or `:`. Two bullets that differ only in these are the same item.
pub fn normalise(text: &str) -> String {
    let lower: String = text.to_lowercase().chars().filter(|c| !matches!(c, '*' | '`' | '_')).collect();
    let words: Vec<&str> = lower.split_whitespace().collect();
    words.join(" ").trim_end_matches(['.', ':', ' ']).to_owned()
}

/// The first 16 hex digits of the SHA-256 of [`normalise`]d `text` (stable across builds).
pub fn item_hash(text: &str) -> String {
    sha256_hex(normalise(text).as_bytes())[..16].to_owned()
}

/// Display text: no `**` bold marks, single spaces.
fn tidy(text: &str) -> String {
    text.replace("**", "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Keeps the first item of each hash.
pub fn dedupe(items: Vec<Item>) -> Vec<Item> {
    let mut seen = HashSet::new();
    items.into_iter().filter(|i| seen.insert(i.hash.clone())).collect()
}

/// The next list (owner decision Q-B).
///
/// - Same build (`same_build` and the current list is this build's): the current list is kept
///   as it is, ticked items included, and only items it does not have yet are added.
/// - Another build: the new items (deduplicated), then every item of the current list that is
///   not ticked and not new again, keeping its own build key ("from an earlier build").
///   Ticked items drop off.
pub fn merge(current: Option<&Checklist>, ticks: &Ticks, fresh: Vec<Item>, key: &str, same_build: bool, unmatched: Vec<String>, made_ms: u64) -> Checklist {
    let fresh = dedupe(fresh);
    let mut items = Vec::new();
    let mut all_unmatched = Vec::new();
    match current {
        Some(list) if same_build && list.build == key => {
            items = list.items.clone();
            all_unmatched = list.unmatched.clone();
            let have: HashSet<String> = items.iter().map(|i| i.hash.clone()).collect();
            items.extend(fresh.into_iter().filter(|i| !have.contains(&i.hash)));
        }
        _ => {
            let new: HashSet<String> = fresh.iter().map(|i| i.hash.clone()).collect();
            items.extend(fresh);
            if let Some(list) = current {
                items.extend(list.items.iter().filter(|i| !ticks.is_ticked(i) && !new.contains(&i.hash)).cloned());
            }
        }
    }
    for heading in unmatched {
        if !all_unmatched.contains(&heading) {
            all_unmatched.push(heading);
        }
    }
    Checklist { v: VERSION, build: key.to_owned(), made_ms, items, unmatched: all_unmatched }
}

#[cfg(test)]
mod tests;
