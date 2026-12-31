//! Adds Application-owned tags and acoustic similarity to Media Pool search results.

use crate::drum_classify::sample_tag;
use crate::media_pool::MediaSampleEntry;
use crate::sample_fingerprint::SampleFingerprintIndex;
use dawsu_media_pool::query::{compare_names, matching_media_entries};

pub use dawsu_media_pool::query::{
    BitDepthFilter, ChannelFilter, DateFilter, MediaQuery, SampleRateFilter, SizeFilter, SortColumn, SortDirection, compare_media_entries, top_folder,
    wildcard_match,
};

#[derive(Clone, Debug, PartialEq)]
pub struct MediaQueryRow {
    pub entry_index: usize,
    pub tag: String,
    pub similarity: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaQueryResult {
    pub total_indexed: usize,
    pub total_matched: usize,
    pub rows: Vec<MediaQueryRow>,
}

/// How well a sample's name fits a plain search: 0 its whole file name, with or without the
/// extension, 1 the start of it, 2 anywhere in the shown name, 3 only its folder or a drum alias.
fn name_rank(search: &str, entry: &MediaSampleEntry) -> u8 {
    let file = entry.rel_path.rsplit(['/', '\\']).next().unwrap_or(&entry.rel_path).to_lowercase();
    let stem = file.rsplit_once('.').map_or(file.as_str(), |(stem, _)| stem);
    if file == search || stem == search {
        0
    } else if file.starts_with(search) {
        1
    } else if file.contains(search) || entry.file_name.to_lowercase().contains(search) {
        2
    } else {
        3
    }
}

/// The text to rank names by: only a plain search in the list's normal order. A picked order, a
/// path and a wildcard keep their own.
fn ranked_search(query: &MediaQuery) -> Option<String> {
    let search = query.search.trim();
    let normal_order = query.sort_column == SortColumn::Name && query.sort_direction == SortDirection::Asc;
    (normal_order && !search.is_empty() && !search.contains(['*', '?', '/', '\\'])).then(|| search.to_lowercase())
}

pub fn query_media_pool(entries: &[MediaSampleEntry], query: &MediaQuery, fingerprints: Option<&SampleFingerprintIndex>, now_ms: i128) -> MediaQueryResult {
    let tag_wanted = query.tag.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let anchor = query.similar_to.as_deref().map(str::trim).filter(|s| !s.is_empty());

    let mut rows: Vec<MediaQueryRow> = matching_media_entries(entries, query, now_ms)
        .filter_map(|(idx, entry)| {
            let tag = if let Some(wanted) = tag_wanted {
                let resolved = fingerprints
                    .and_then(|fp| fp.entry(&entry.rel_path))
                    .map(|f| f.tag.clone())
                    .unwrap_or_else(|| sample_tag(entry.title.as_deref(), &entry.rel_path, None).to_owned());
                if !resolved.eq_ignore_ascii_case(wanted) {
                    return None;
                }
                resolved
            } else {
                String::new()
            };

            let similarity = if let Some(anchor_rel) = anchor { fingerprints?.similarity_between(anchor_rel, &entry.rel_path) } else { None };
            if anchor.is_some() && similarity.is_none() {
                return None;
            }

            Some(MediaQueryRow { entry_index: idx, tag, similarity })
        })
        .collect();

    if anchor.is_some() {
        rows.sort_by(|a, b| {
            b.similarity
                .unwrap_or(0.0)
                .total_cmp(&a.similarity.unwrap_or(0.0))
                .then_with(|| compare_names(&entries[a.entry_index].file_name, &entries[b.entry_index].file_name))
        });
    } else {
        rows.sort_by(|a, b| compare_media_entries(query, &entries[a.entry_index], &entries[b.entry_index]));
        if let Some(search) = ranked_search(query) {
            // Stable: names of one rank stay in name order.
            rows.sort_by_cached_key(|row| name_rank(&search, &entries[row.entry_index]));
        }
    }

    let total_matched = rows.len();
    MediaQueryResult { total_indexed: entries.len(), total_matched, rows }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/media_pool_query.rs"]
mod tests;
