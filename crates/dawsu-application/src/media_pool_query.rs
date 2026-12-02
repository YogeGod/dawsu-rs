//! Pure, zero-I/O wildcard glob and Cubase metadata query/sort engine for the Media Pool.

use crate::drum_classify::classify_sample_tag;
use crate::media_pool::{AudioCodec, MediaSampleEntry};
use crate::sample_fingerprint::SampleFingerprintIndex;
use std::cmp::Ordering;

const MS_PER_HOUR: i128 = 3_600_000;
const MS_PER_DAY: i128 = 24 * MS_PER_HOUR;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SampleRateFilter {
    #[default]
    Any,
    Hz44100,
    Hz48000,
    Hz88200,
    Hz96000,
    Other,
}

impl SampleRateFilter {
    pub const ALL: [Self; 6] = [
        Self::Any,
        Self::Hz44100,
        Self::Hz48000,
        Self::Hz88200,
        Self::Hz96000,
        Self::Other,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Any => "Any",
            Self::Hz44100 => "44.1 kHz",
            Self::Hz48000 => "48 kHz",
            Self::Hz88200 => "88.2 kHz",
            Self::Hz96000 => "96 kHz",
            Self::Other => "Other",
        }
    }

    pub const fn matches(self, rate: u32) -> bool {
        match self {
            Self::Any => true,
            Self::Hz44100 => rate == 44_100,
            Self::Hz48000 => rate == 48_000,
            Self::Hz88200 => rate == 88_200,
            Self::Hz96000 => rate == 96_000,
            Self::Other => !matches!(rate, 44_100 | 48_000 | 88_200 | 96_000),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BitDepthFilter {
    #[default]
    Any,
    Bits16,
    Bits24,
    Bits32,
    Lossy,
}

impl BitDepthFilter {
    pub const ALL: [Self; 5] = [
        Self::Any,
        Self::Bits16,
        Self::Bits24,
        Self::Bits32,
        Self::Lossy,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Any => "Any",
            Self::Bits16 => "16-bit",
            Self::Bits24 => "24-bit",
            Self::Bits32 => "32-bit",
            Self::Lossy => "Lossy",
        }
    }

    pub const fn matches(self, bit_depth: Option<u16>, codec: AudioCodec) -> bool {
        match self {
            Self::Any => true,
            Self::Bits16 => matches!(bit_depth, Some(16)),
            Self::Bits24 => matches!(bit_depth, Some(24)),
            Self::Bits32 => matches!(bit_depth, Some(32)),
            Self::Lossy => codec.is_lossy(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChannelFilter {
    #[default]
    Any,
    Mono,
    Stereo,
    Multi,
}

impl ChannelFilter {
    pub const ALL: [Self; 4] = [Self::Any, Self::Mono, Self::Stereo, Self::Multi];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Any => "Any",
            Self::Mono => "Mono",
            Self::Stereo => "Stereo",
            Self::Multi => "Multi",
        }
    }

    pub const fn matches(self, channels: u16) -> bool {
        match self {
            Self::Any => true,
            Self::Mono => channels == 1,
            Self::Stereo => channels == 2,
            Self::Multi => channels > 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SizeFilter {
    #[default]
    Any,
    Under100Kb,
    Under500Kb,
    Under2Mb,
    From2To10Mb,
    Over10Mb,
}

impl SizeFilter {
    pub const ALL: [Self; 6] = [
        Self::Any,
        Self::Under100Kb,
        Self::Under500Kb,
        Self::Under2Mb,
        Self::From2To10Mb,
        Self::Over10Mb,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Any => "Any",
            Self::Under100Kb => "< 100 KB",
            Self::Under500Kb => "< 500 KB",
            Self::Under2Mb => "< 2 MB",
            Self::From2To10Mb => "2–10 MB",
            Self::Over10Mb => "> 10 MB",
        }
    }

    pub const fn matches(self, size_bytes: u64) -> bool {
        const KB: u64 = 1024;
        const MB: u64 = 1024 * 1024;
        match self {
            Self::Any => true,
            Self::Under100Kb => size_bytes < 100 * KB,
            Self::Under500Kb => size_bytes < 500 * KB,
            Self::Under2Mb => size_bytes < 2 * MB,
            Self::From2To10Mb => size_bytes >= 2 * MB && size_bytes <= 10 * MB,
            Self::Over10Mb => size_bytes > 10 * MB,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateFilter {
    #[default]
    Any,
    Last24h,
    Last7d,
    Last30d,
    LastYear,
}

impl DateFilter {
    pub const ALL: [Self; 5] = [
        Self::Any,
        Self::Last24h,
        Self::Last7d,
        Self::Last30d,
        Self::LastYear,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Any => "Any",
            Self::Last24h => "Last 24h",
            Self::Last7d => "Last 7d",
            Self::Last30d => "Last 30d",
            Self::LastYear => "Last year",
        }
    }

    pub const fn matches(self, mtime_ms: i128, now_ms: i128) -> bool {
        let cutoff = match self {
            Self::Any => return true,
            Self::Last24h => now_ms - MS_PER_DAY,
            Self::Last7d => now_ms - 7 * MS_PER_DAY,
            Self::Last30d => now_ms - 30 * MS_PER_DAY,
            Self::LastYear => now_ms - 365 * MS_PER_DAY,
        };
        mtime_ms >= cutoff
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortColumn {
    #[default]
    Name,
    Length,
    Rate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortDirection {
    #[default]
    Asc,
    Desc,
}

impl SortDirection {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaQuery {
    pub search: String,
    pub sample_rate: SampleRateFilter,
    pub bit_depth: BitDepthFilter,
    pub channels: ChannelFilter,
    pub size: SizeFilter,
    pub date: DateFilter,
    pub tag: Option<String>,
    pub similar_to: Option<String>,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
}

impl MediaQuery {
    pub fn active_filter_count(&self) -> usize {
        usize::from(self.sample_rate != SampleRateFilter::Any)
            + usize::from(self.bit_depth != BitDepthFilter::Any)
            + usize::from(self.channels != ChannelFilter::Any)
            + usize::from(self.size != SizeFilter::Any)
            + usize::from(self.date != DateFilter::Any)
            + usize::from(self.tag.is_some())
            + usize::from(self.similar_to.is_some())
    }

    pub fn reset_filters(&mut self) {
        self.sample_rate = SampleRateFilter::Any;
        self.bit_depth = BitDepthFilter::Any;
        self.channels = ChannelFilter::Any;
        self.size = SizeFilter::Any;
        self.date = DateFilter::Any;
        self.tag = None;
        self.similar_to = None;
    }

    pub fn toggle_sort(&mut self, col: SortColumn) {
        if self.sort_column == col {
            self.sort_direction = self.sort_direction.toggle();
        } else {
            self.sort_column = col;
            self.sort_direction = SortDirection::Asc;
        }
    }
}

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

/// Iterative O(N*M) case-insensitive wildcard glob matcher (`*` = 0+ chars, `?` = 1 char).
/// Plain patterns without `*` or `?` match as case-insensitive substrings (equivalent to `*pat*`).
pub fn wildcard_match(pattern: &str, candidate: &str) -> bool {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return true;
    }
    let pat: Vec<char> = trimmed.chars().flat_map(char::to_lowercase).collect();
    let text: Vec<char> = candidate.chars().flat_map(char::to_lowercase).collect();
    if !pat.contains(&'*') && !pat.contains(&'?') {
        if pat.len() > text.len() {
            return false;
        }
        return text.windows(pat.len()).any(|w| w == pat.as_slice());
    }
    glob_match_chars(&pat, &text)
}

fn glob_match_chars(pat: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0usize, 0usize);
    let mut star_p: Option<usize> = None;
    let mut star_t = 0usize;

    while t < text.len() {
        if p < pat.len() && (pat[p] == '?' || pat[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pat.len() && pat[p] == '*' {
            star_p = Some(p);
            star_t = t;
            p += 1;
        } else if let Some(sp) = star_p {
            p = sp + 1;
            star_t += 1;
            t = star_t;
        } else {
            return false;
        }
    }
    while p < pat.len() && pat[p] == '*' {
        p += 1;
    }
    p == pat.len()
}

pub fn query_media_pool(
    entries: &[MediaSampleEntry],
    query: &MediaQuery,
    fingerprints: Option<&SampleFingerprintIndex>,
    now_ms: i128,
) -> MediaQueryResult {
    let search = query.search.trim();
    let match_rel_path = search.contains('/') || search.contains('\\');
    let normalized_search = if match_rel_path {
        search.replace('\\', "/")
    } else {
        search.to_string()
    };
    let tag_wanted = query.tag.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let anchor = query
        .similar_to
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut rows: Vec<MediaQueryRow> = entries
        .iter()
        .enumerate()
        .filter_map(|(idx, entry)| {
            if !query.sample_rate.matches(entry.sample_rate)
                || !query.bit_depth.matches(entry.bit_depth, entry.codec)
                || !query.channels.matches(entry.channels)
                || !query.size.matches(entry.size_bytes)
                || !query.date.matches(entry.mtime_ms, now_ms)
            {
                return None;
            }
            if !normalized_search.is_empty() {
                let target = if match_rel_path {
                    entry.rel_path.as_str()
                } else if !normalized_search.contains('*') && !normalized_search.contains('?') {
                    // Plain substring matches either filename or folder path.
                    if wildcard_match(&normalized_search, &entry.file_name)
                        || wildcard_match(&normalized_search, &entry.rel_path)
                    {
                        ""
                    } else {
                        return None;
                    }
                } else {
                    entry.file_name.as_str()
                };
                if !target.is_empty() && !wildcard_match(&normalized_search, target) {
                    return None;
                }
            }

            let tag = fingerprints
                .and_then(|fp| fp.entry(&entry.rel_path))
                .map(|f| f.tag.clone())
                .unwrap_or_else(|| classify_sample_tag(&entry.rel_path, None).to_owned());

            if let Some(wanted) = tag_wanted
                && !tag.eq_ignore_ascii_case(wanted)
            {
                return None;
            }

            let similarity = if let Some(anchor_rel) = anchor {
                fingerprints?.similarity_between(anchor_rel, &entry.rel_path)
            } else {
                None
            };
            if anchor.is_some() && similarity.is_none() {
                return None;
            }

            Some(MediaQueryRow {
                entry_index: idx,
                tag,
                similarity,
            })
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
        rows.sort_by(|a, b| {
            let ea = &entries[a.entry_index];
            let eb = &entries[b.entry_index];
            let ord = match query.sort_column {
                SortColumn::Name => compare_names(&ea.file_name, &eb.file_name)
                    .then_with(|| ea.rel_path.cmp(&eb.rel_path)),
                SortColumn::Length => ea
                    .duration_ms
                    .total_cmp(&eb.duration_ms)
                    .then_with(|| compare_names(&ea.file_name, &eb.file_name)),
                SortColumn::Rate => ea
                    .sample_rate
                    .cmp(&eb.sample_rate)
                    .then_with(|| compare_names(&ea.file_name, &eb.file_name)),
            };
            match query.sort_direction {
                SortDirection::Asc => ord,
                SortDirection::Desc => ord.reverse(),
            }
        });
    }

    let total_matched = rows.len();
    MediaQueryResult {
        total_indexed: entries.len(),
        total_matched,
        rows,
    }
}

fn compare_names(a: &str, b: &str) -> Ordering {
    let mut ac = a.chars().flat_map(char::to_lowercase);
    let mut bc = b.chars().flat_map(char::to_lowercase);
    loop {
        match (ac.next(), bc.next()) {
            (Some(x), Some(y)) if x != y => return x.cmp(&y),
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
            (None, None) => return a.cmp(b),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn sample(
        rel: &str,
        rate: u32,
        bits: Option<u16>,
        ch: u16,
        dur: f64,
        size: u64,
        mtime: i128,
        codec: AudioCodec,
    ) -> MediaSampleEntry {
        let file_name = rel.rsplit('/').next().unwrap_or(rel).to_string();
        MediaSampleEntry {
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
    fn wildcard_glob_handles_stars_questions_plain_substrings_and_adversarial_input() {
        assert!(wildcard_match("*snare*", "snare_tight_04.wav"));
        assert!(wildcard_match("*SNARE*", "Acoustic_Snare.ogg"));
        assert!(!wildcard_match("*snare*", "kick_01.wav"));
        assert!(wildcard_match("kick_??.wav", "kick_04.wav"));
        assert!(!wildcard_match("kick_??.wav", "kick_4.wav"));
        assert!(wildcard_match("soft-*clap*", "soft-hitclap2.wav"));
        assert!(wildcard_match("snare", "tight_snare_04.wav"));
        // Adversarial repeated stars must finish in microseconds, never exponential.
        let pat = "*a*a*a*a*a*a*a*a*a*a*b";
        let cand = "a".repeat(200);
        assert!(!wildcard_match(pat, &cand));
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
        let mut q = MediaQuery {
            bit_depth: BitDepthFilter::Lossy,
            ..Default::default()
        };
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
        let sort_q = MediaQuery {
            sort_column: SortColumn::Length,
            sort_direction: SortDirection::Desc,
            ..Default::default()
        };
        let sorted = query_media_pool(&entries, &sort_q, None, now);
        let names: Vec<&str> = sorted
            .rows
            .iter()
            .map(|r| entries[r.entry_index].file_name.as_str())
            .collect();
        assert_eq!(
            names,
            ["snare_acoustic.ogg", "snare_tight_04.wav", "wav_no_bits.wav", "kick_punch.flac"]
        );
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
}
