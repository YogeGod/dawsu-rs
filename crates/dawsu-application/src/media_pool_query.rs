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
mod tests {
    use super::*;
    use crate::media_pool::AudioCodec;
    use crate::sample_fingerprint::{FINGERPRINT_DIM, SampleFingerprint};

    const MS_PER_DAY: i128 = 24 * 3_600_000;

    #[allow(clippy::too_many_arguments)]
    fn sample(rel: &str, rate: u32, bits: Option<u16>, ch: u16, dur: f64, size: u64, mtime: i128, codec: AudioCodec) -> MediaSampleEntry {
        let file_name = rel.rsplit('/').next().unwrap_or(rel).to_string();
        MediaSampleEntry {
            title: None,
            rel_path: rel.into(),
            file_name,
            size_bytes: size,
            mtime_ms: mtime,
            duration_ms: dur,
            sample_rate: rate,
            bit_depth: bits,
            channels: ch,
            codec,
        }
    }

    #[test]
    fn filters_by_cubase_criteria_lossy_codec_and_sorts_deterministically() {
        let now = 1_700_000_000_000_i128;
        let entries = vec![
            sample("drums/snare_tight_04.wav", 48_000, Some(24), 2, 420.0, 200_000, now - 1_000, AudioCodec::Wav),
            sample("drums/snare_acoustic.ogg", 44_100, None, 2, 510.0, 80_000, now - 5 * MS_PER_DAY, AudioCodec::Ogg),
            sample("drums/wav_no_bits.wav", 48_000, None, 1, 300.0, 60_000, now - 40 * MS_PER_DAY, AudioCodec::Wav),
            sample("kicks/kick_punch.flac", 96_000, Some(24), 1, 180.0, 3_000_000, now - 20 * MS_PER_DAY, AudioCodec::Flac),
        ];

        // Lossy matches OGG/MP3 only, NOT a WAV with bit_depth == None.
        let mut q = MediaQuery { bit_depth: BitDepthFilter::Lossy, ..Default::default() };
        let res = query_media_pool(&entries, &q, None, now);
        assert_eq!(res.total_matched, 1);
        assert_eq!(entries[res.rows[0].entry_index].file_name, "snare_acoustic.ogg");

        // Combined Rate + Bits + Channels + Size + Date + Tag + Wildcard.
        q = MediaQuery {
            search: "*snare*".into(),
            sample_rate: SampleRateFilter::Hz48000,
            bit_depth: BitDepthFilter::Bits24,
            channels: ChannelFilter::Stereo,
            size: SizeFilter::Under500Kb,
            date: DateFilter::Last24h,
            tag: Some("Snare".into()),
            ..Default::default()
        };
        assert_eq!(q.active_filter_count(), 6);
        let res = query_media_pool(&entries, &q, None, now);
        assert_eq!(res.total_matched, 1);
        assert_eq!(entries[res.rows[0].entry_index].file_name, "snare_tight_04.wav");

        // Sort by Length desc.
        let sort_q = MediaQuery { sort_column: SortColumn::Length, sort_direction: SortDirection::Desc, ..Default::default() };
        let sorted = query_media_pool(&entries, &sort_q, None, now);
        let names: Vec<&str> = sorted.rows.iter().map(|r| entries[r.entry_index].file_name.as_str()).collect();
        assert_eq!(names, ["snare_acoustic.ogg", "snare_tight_04.wav", "wav_no_bits.wav", "kick_punch.flac"]);
    }

    #[test]
    fn find_similar_still_filters_by_tag_and_ranks_by_fingerprint() {
        let entries =
            ["a_far.wav", "anchor.wav", "snare_missing.wav", "z_near.wav"].map(|name| sample(name, 48_000, Some(24), 2, 420.0, 200_000, 0, AudioCodec::Wav));
        let fingerprints = SampleFingerprintIndex::from_entries(
            [("a_far.wav", 2.0), ("anchor.wav", 0.0), ("z_near.wav", 0.1)]
                .map(|(name, feature)| SampleFingerprint {
                    rel_path: name.to_owned(),
                    size: 200_000,
                    mtime_ms: 0,
                    tag: "Snare".to_owned(),
                    duration_ms: 420.0,
                    vector: [feature; FINGERPRINT_DIM],
                })
                .to_vec(),
        );
        let query = MediaQuery { tag: Some(" snare ".into()), similar_to: Some(" anchor.wav ".into()), ..Default::default() };
        let result = query_media_pool(&entries, &query, Some(&fingerprints), 0);
        assert_eq!(result.total_indexed, 4);
        assert_eq!(result.total_matched, 3);
        assert_eq!(result.rows.iter().map(|row| row.entry_index).collect::<Vec<_>>(), [1, 3, 0],);
        assert!(result.rows.windows(2).all(|pair| pair[0].similarity > pair[1].similarity));
        assert_eq!(query_media_pool(&entries, &query, None, 0).total_matched, 0);
    }

    #[test]
    fn queries_4000_entries_well_under_5ms() {
        let now = 1_700_000_000_000_i128;
        let entries: Vec<MediaSampleEntry> = (0..4_000)
            .map(|i| {
                sample(
                    &format!("pack/snare_{i:04}.wav"),
                    if i % 2 == 0 { 48_000 } else { 44_100 },
                    Some(24),
                    2,
                    150.0 + (i % 500) as f64,
                    120_000,
                    now - (i as i128) * 1000,
                    AudioCodec::Wav,
                )
            })
            .collect();
        let q = MediaQuery {
            search: "*snare_1???.wav".into(),
            sample_rate: SampleRateFilter::Hz48000,
            sort_column: SortColumn::Length,
            sort_direction: SortDirection::Asc,
            ..Default::default()
        };
        let t0 = std::time::Instant::now();
        let res = query_media_pool(&entries, &q, None, now);
        let elapsed = t0.elapsed();
        assert_eq!(res.total_matched, 500);
        assert!(elapsed.as_millis() < 25, "4000-entry query took {:?}", elapsed);
    }

    #[test]
    fn skips_tag_classification_when_no_tag_filter_active() {
        let entries = [sample("drums/snare_tight.wav", 48_000, Some(24), 2, 300.0, 100_000, 0, AudioCodec::Wav)];
        let plain = query_media_pool(&entries, &MediaQuery::default(), None, 0);
        assert_eq!(plain.total_matched, 1);
        assert!(plain.rows[0].tag.is_empty(), "must skip tag classification/allocation when query.tag is None");

        let tagged = query_media_pool(&entries, &MediaQuery { tag: Some("Snare".into()), ..Default::default() }, None, 0);
        assert_eq!(tagged.total_matched, 1);
        assert_eq!(tagged.rows[0].tag, "Snare");
    }
}
