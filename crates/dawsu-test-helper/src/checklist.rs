//! "What to test" (plan 3.6): the checklist of what changed since the last test build.
//!
//! `tools/make-test-build.ps1` runs `dawsu-helper checklist build` after the build and the copy
//! both worked. It reads the last entry of `builds.json`, collects items (see [`sources`] and
//! [`builder`]), carries over every item the owner has not ticked, writes `checklist.json`, and
//! only then appends the build to `builds.json`.
//!
//! The owner sees only plain test steps: the bullets added to `docs/testing/what-to-test.md`
//! since the last test build, grouped under their `## <Area>` heading. CHANGELOG bullets,
//! `feat`/`fix` commit subjects and numbered steps under "manual test" headings in agent run logs
//! are still collected, but only as developer notes (hidden by default), as is any step that
//! names a developer tool ([`developer_only`]).
//!
//! The app reads `checklist.json` and writes `ticks.json` (only the app writes it). A tick is
//! keyed by the item's own `(build, hash)`: `build` is the key of the test build the item first
//! came with, so a recurring step that shows up again in a later build is a new, unticked item.
//! A tick is a pass (✓) or a fail (✗, with the owner's note of what is broken); a failed item
//! carries over like an untested one. A dirty build's key carries the working-tree fingerprint (`<sha>-dirty-<fp8>`), so two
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
    /// A plain test step: a bullet added to `docs/testing/what-to-test.md`.
    Steps,
}

impl Source {
    /// The order of the developer-note groups in the app.
    pub const ALL: [Source; 4] = [Source::Steps, Source::Changelog, Source::Commit, Source::RunLog];

    /// The developer-note group title in the app.
    pub fn title(self) -> &'static str {
        match self {
            Source::Steps => "From the test steps file",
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
    /// The `## <Area>` heading a plain step sits under; empty for other items.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub area: String,
}

impl Item {
    pub fn new(source: Source, label: impl Into<String>, text: &str, detail: &str, build: &str) -> Item {
        let text = tidy(text);
        Item { hash: item_hash(&text), text, detail: detail.trim().to_owned(), source, label: label.into(), build: build.to_owned(), area: String::new() }
    }

    /// A plain test step from the steps file, under `area`. The area is not part of the hash.
    pub fn step(area: &str, text: &str, build: &str) -> Item {
        Item { area: area.trim().to_owned(), ..Item::new(Source::Steps, STEPS_LABEL, text, "", build) }
    }

    /// True for an item the owner does not see by default: everything but a plain step, and a
    /// plain step that names a developer tool.
    pub fn is_developer_note(&self) -> bool {
        self.source != Source::Steps || developer_only(&self.text)
    }
}

/// The label of a plain step.
pub const STEPS_LABEL: &str = "what-to-test.md";

/// Words that mark a developer-only step (case-insensitive). "Actions" (GitHub Actions) is
/// matched with its capital only, so "undo two actions" stays a plain step.
const DEVELOPER_WORDS: [&str; 5] = ["github", "pwsh", "cargo", "ravenseat", ".ps1"];

/// True for text only a developer can follow: it names GitHub, Actions, pwsh, cargo, ravenseat
/// or a `.ps1` script, or holds a backticked command.
pub fn developer_only(text: &str) -> bool {
    let lower = text.to_lowercase();
    text.contains('`') || DEVELOPER_WORDS.iter().any(|w| lower.contains(w)) || text.split(|c: char| !c.is_alphanumeric()).any(|w| w == "Actions")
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
    /// The `## <Area>` headings of the steps file in file order: the order of the groups.
    #[serde(default)]
    pub areas: Vec<String>,
}

impl Checklist {
    /// The plain steps by area: steps with no area first, then [`Checklist::areas`] in order,
    /// then areas the file no longer has (carried steps) in list order. Empty areas are left out.
    pub fn plain_groups(&self) -> Vec<(&str, Vec<&Item>)> {
        let plain: Vec<&Item> = self.items.iter().filter(|i| !i.is_developer_note()).collect();
        let mut order: Vec<&str> = vec![""];
        order.extend(self.areas.iter().map(String::as_str));
        for item in &plain {
            if !order.contains(&item.area.as_str()) {
                order.push(&item.area);
            }
        }
        order
            .into_iter()
            .map(|area| (area, plain.iter().copied().filter(|i| i.area == area).collect::<Vec<_>>()))
            .filter(|(_, items)| !items.is_empty())
            .collect()
    }

    /// The items the app hides behind "Show developer notes", in list order.
    pub fn developer_notes(&self) -> Vec<&Item> {
        self.items.iter().filter(|i| i.is_developer_note()).collect()
    }

    /// True when `item` came with an earlier test build (it was carried over: untested or failed).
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

/// What the owner found when testing an item.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    /// It works (the ✓ box). Every tick of an older `ticks.json` is a pass.
    #[default]
    Passed,
    /// It is broken (the ✗ box).
    Failed,
}

/// One tick, keyed by the item's `(build, hash)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tick {
    pub build: String,
    pub hash: String,
    #[serde(default)]
    pub state: Mark,
    /// What is broken, in the owner's words (a fail only).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The key of the list the mark was set in. A fail set in an earlier list does not show as a
    /// fail now: the step is tested again and shows "failed in an earlier build".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub at: String,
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

    /// The tick of `item`, whatever list it was set in.
    pub fn get(&self, item: &Item) -> Option<&Tick> {
        self.ticks.iter().find(|t| t.build == item.build && t.hash == item.hash)
    }

    /// The mark `item` shows in the list made for build key `now`. A pass shows in every list;
    /// a fail only in the list it was set in (in a later list the step is tested again).
    pub fn mark(&self, item: &Item, now: &str) -> Option<Mark> {
        self.get(item).and_then(|t| (t.state == Mark::Passed || t.at == now).then_some(t.state))
    }

    /// The note of a fail set in an earlier list than `now` (empty when the owner wrote none).
    pub fn failed_earlier(&self, item: &Item, now: &str) -> Option<&str> {
        self.get(item).filter(|t| t.state == Mark::Failed && t.at != now).map(|t| t.note.as_str())
    }

    /// True when `item` passed: it does not carry over to the next build.
    pub fn is_passed(&self, item: &Item) -> bool {
        self.get(item).is_some_and(|t| t.state == Mark::Passed)
    }

    /// Sets the mark of `item` in the list for build key `now`, or clears it (`None`, which also
    /// drops the note). `note` is kept for a fail only, trimmed. True when something changed.
    pub fn set_mark(&mut self, item: &Item, mark: Option<Mark>, note: &str, now: &str) -> bool {
        let at = self.ticks.iter().position(|t| t.build == item.build && t.hash == item.hash);
        let Some(state) = mark else {
            return at.map(|i| self.ticks.remove(i)).is_some();
        };
        let note = if state == Mark::Failed { note.trim().to_owned() } else { String::new() };
        let tick = Tick { build: item.build.clone(), hash: item.hash.clone(), state, note, at: now.to_owned() };
        match at {
            Some(i) if self.ticks[i] == tick => false,
            Some(i) => {
                self.ticks[i] = tick;
                true
            }
            None => {
                self.ticks.push(tick);
                let over = self.ticks.len().saturating_sub(TICKS_KEEP);
                self.ticks.drain(..over);
                true
            }
        }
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
/// - Another build: the new items (deduplicated), then every item of the current list that did
///   not pass and is not new again, keeping its own build key ("from an earlier build"). A failed
///   item carries over too, so it is tested again; its tick keeps the note ("failed in an
///   earlier build"). Passed items drop off.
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
                items.extend(list.items.iter().filter(|i| !ticks.is_passed(i) && !new.contains(&i.hash)).cloned());
            }
        }
    }
    for heading in unmatched {
        if !all_unmatched.contains(&heading) {
            all_unmatched.push(heading);
        }
    }
    Checklist { v: VERSION, build: key.to_owned(), made_ms, items, unmatched: all_unmatched, areas: Vec::new() }
}

#[cfg(test)]
mod tests;
