//! The sample browser's query: the Media Pool search and filters, then pack, role, slot, user tag
//! and favorite filters, with counts per filter value. Filters in different groups combine with AND,
//! picks inside one group with OR; an empty group filters nothing.

use crate::media_facets::{FacetIndex, Role, RoleSource, Slot};
use crate::media_pool::MediaSampleEntry;
use crate::media_pool_query::{MediaQuery, MediaQueryRow, SortColumn, SortDirection, query_media_pool};
use crate::sample_fingerprint::SampleFingerprintIndex;
use dawsu_foundation::{SampleSet, Sound};
use dawsu_media_pool::query::compare_names;
use std::collections::{BTreeSet, HashMap};

/// The custom index part of the slot filter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SlotIndexFilter {
    #[default]
    Any,
    /// osu!'s own name with no number (`soft-hitclap`).
    Plain,
    Two,
    ThreeUp,
}

impl SlotIndexFilter {
    pub const ALL: [Self; 4] = [Self::Any, Self::Plain, Self::Two, Self::ThreeUp];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Plain => "plain",
            Self::Two => "2",
            Self::ThreeUp => "3+",
        }
    }

    pub const fn matches(self, index: u32) -> bool {
        match self {
            Self::Any => true,
            Self::Plain => index <= 1,
            Self::Two => index == 2,
            Self::ThreeUp => index >= 3,
        }
    }
}

/// The browser's own filters on top of [`MediaQuery`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct BrowserFilters {
    /// Pack folders (`PackInfo::folder`).
    pub packs: BTreeSet<String>,
    pub roles: BTreeSet<Role>,
    /// Slot cells: sample set and sound.
    pub slots: BTreeSet<(SampleSet, Sound)>,
    pub slot_index: SlotIndexFilter,
    pub user_tags: BTreeSet<String>,
    pub favorites_only: bool,
    /// When false (default), hides dawsu!-generated `dawsu-mix-*` files from the browser list.
    pub show_generated_mixes: bool,
}

impl BrowserFilters {
    pub fn active_count(&self) -> usize {
        usize::from(!self.packs.is_empty())
            + usize::from(!self.roles.is_empty())
            + usize::from(!self.slots.is_empty() || self.slot_index != SlotIndexFilter::Any)
            + usize::from(!self.user_tags.is_empty())
            + usize::from(self.favorites_only)
            + usize::from(self.show_generated_mixes)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// A file's favorite and user tags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTags {
    pub favorite: bool,
    pub tags: BTreeSet<String>,
}

/// How many rows each filter value would give, with the other groups' filters on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FacetCounts {
    /// By pack index (`FacetIndex::packs`).
    pub packs: Vec<usize>,
    pub roles: HashMap<Role, usize>,
    pub slots: HashMap<(SampleSet, Sound), usize>,
    pub slot_index: HashMap<SlotIndexFilter, usize>,
    pub user_tags: HashMap<String, usize>,
    pub favorites: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserResult {
    pub rows: Vec<MediaQueryRow>,
    pub counts: FacetCounts,
    /// The role each searched sample was filtered by, by entry index: the list, its colors and
    /// the preview show this one, so they always agree with the Role filter.
    pub roles: HashMap<usize, Role>,
    /// Rows the Media Pool search and filters let through, before the browser's own filters.
    pub base_matched: usize,
    pub total_indexed: usize,
}

/// A sample's role: the pack's, then the sound-analysis tag when the place was analyzed, then the
/// file-name guess.
pub fn sample_role(facets: &FacetIndex, entry_index: usize, entry: &MediaSampleEntry, fingerprints: Option<&SampleFingerprintIndex>) -> Role {
    let Some(f) = facets.samples.get(entry_index) else { return Role::Other };
    if f.role_source == RoleSource::FileName
        && let Some(fp) = fingerprints.and_then(|fp| fp.entry(&entry.rel_path))
    {
        return Role::from_text(&fp.tag);
    }
    f.role
}

const PACK: usize = 0;
const ROLE: usize = 1;
const SLOT: usize = 2;
const TAG: usize = 3;
const FAV: usize = 4;

/// Runs the query. `tags` holds this place's favorites and user tags by `rel_path`.
pub fn query_browser(
    entries: &[MediaSampleEntry],
    facets: &FacetIndex,
    media: &MediaQuery,
    filters: &BrowserFilters,
    tags: &HashMap<String, FileTags>,
    fingerprints: Option<&SampleFingerprintIndex>,
    now_ms: i128,
) -> BrowserResult {
    let base = query_media_pool(entries, media, fingerprints, now_ms);
    let no_tags = FileTags::default();
    let mut counts = FacetCounts { packs: vec![0; facets.packs.len()], ..FacetCounts::default() };
    let mut rows = Vec::with_capacity(base.rows.len());
    let mut roles = HashMap::with_capacity(base.rows.len());
    let wanted_packs: Vec<bool> = facets.packs.iter().map(|p| filters.packs.contains(&p.folder)).collect();
    for row in &base.rows {
        let entry = &entries[row.entry_index];
        if !filters.show_generated_mixes && entry.file_name.to_ascii_lowercase().starts_with("dawsu-mix-") {
            continue;
        }
        let Some(f) = facets.samples.get(row.entry_index) else { continue };
        let role = sample_role(facets, row.entry_index, entry, fingerprints);
        roles.insert(row.entry_index, role);
        let file_tags = tags.get(&entry.rel_path).unwrap_or(&no_tags);
        let cell = f.slot.and_then(|s: Slot| matches!(s.sound, Sound::Hit(_)).then_some((s.set, s.sound)));
        let pass = [
            filters.packs.is_empty() || wanted_packs.get(f.pack).copied().unwrap_or(false),
            filters.roles.is_empty() || filters.roles.contains(&role),
            (filters.slots.is_empty() || cell.is_some_and(|c| filters.slots.contains(&c)))
                && (filters.slot_index == SlotIndexFilter::Any || f.slot.is_some_and(|s| filters.slot_index.matches(s.index))),
            filters.user_tags.is_empty() || file_tags.tags.iter().any(|t| filters.user_tags.contains(t)),
            !filters.favorites_only || file_tags.favorite,
        ];
        let others = |skip: usize| pass.iter().enumerate().all(|(i, p)| i == skip || *p);
        if others(PACK)
            && let Some(c) = counts.packs.get_mut(f.pack)
        {
            *c += 1;
        }
        if others(ROLE) {
            *counts.roles.entry(role).or_default() += 1;
        }
        if others(SLOT) {
            if let Some(c) = cell {
                *counts.slots.entry(c).or_default() += 1;
            }
            if let Some(s) = f.slot {
                for idx in SlotIndexFilter::ALL.into_iter().filter(|i| i.matches(s.index)) {
                    *counts.slot_index.entry(idx).or_default() += 1;
                }
            }
        }
        if others(TAG) {
            for t in &file_tags.tags {
                *counts.user_tags.entry(t.clone()).or_default() += 1;
            }
        }
        if others(FAV) && file_tags.favorite {
            counts.favorites += 1;
        }
        if pass.iter().all(|p| *p) {
            rows.push(row.clone());
        }
    }
    // "Pack" sort: the pack's shown name, then the file name.
    if media.sort_column == SortColumn::Folder && media.similar_to.is_none() {
        let pack_name = |r: &MediaQueryRow| facets.samples.get(r.entry_index).and_then(|f| facets.packs.get(f.pack)).map_or("", |p| p.name.as_str());
        rows.sort_by(|a, b| {
            let o = compare_names(pack_name(a), pack_name(b)).then_with(|| compare_names(&entries[a.entry_index].file_name, &entries[b.entry_index].file_name));
            if media.sort_direction == SortDirection::Desc { o.reverse() } else { o }
        });
    }
    BrowserResult { rows, counts, roles, base_matched: base.total_matched, total_indexed: base.total_indexed }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/browser_query/tests.rs"]
pub(crate) mod tests;
