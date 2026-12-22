//! Text and metadata search for Media Pool entries.

use crate::index::{AudioCodec, MediaSampleEntry};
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
    pub const ALL: [Self; 6] = [Self::Any, Self::Hz44100, Self::Hz48000, Self::Hz88200, Self::Hz96000, Self::Other];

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
    pub const ALL: [Self; 5] = [Self::Any, Self::Bits16, Self::Bits24, Self::Bits32, Self::Lossy];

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
    pub const ALL: [Self; 6] = [Self::Any, Self::Under100Kb, Self::Under500Kb, Self::Under2Mb, Self::From2To10Mb, Self::Over10Mb];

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
    pub const ALL: [Self; 5] = [Self::Any, Self::Last24h, Self::Last7d, Self::Last30d, Self::LastYear];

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
    /// The top folder under the library (P2-02 S4), then the name.
    Folder,
    Length,
    /// The file's modified time, then the name.
    Date,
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
    /// The browser's folder: only samples under this library-relative folder (`/` separators).
    /// `None` or empty is the whole place. Navigation, not a filter: `active_filter_count` and
    /// `reset_filters` leave it alone.
    pub folder: Option<String>,
    /// With `folder` set: only the folder's own files, not its subfolders' files.
    pub folder_only: bool,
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

// Match abbreviations as whole words so "SD" never expands part of a kit name.
fn drum_words(text: &str) -> String {
    text.to_lowercase().replace("hi-hat", "hihat").replace("hi hat", "hihat").replace("bass drum", "kick")
}

fn drum_alias(word: &str) -> &str {
    match word {
        "bd" | "bassdrum" => "kick",
        "sd" | "snr" => "snare",
        "hh" | "hat" | "hats" | "hihats" => "hihat",
        "rimshot" => "rim",
        _ => word,
    }
}

fn matches_drum_words(terms: &[String], path: &str) -> bool {
    if terms.is_empty() {
        return false;
    }
    let path = drum_words(path);
    terms.iter().all(|term| path.split(|c: char| !c.is_alphanumeric()).any(|word| drum_alias(word) == *term))
}

/// Returns matching entries in source order so the caller can refine them with sample analysis.
pub fn matching_media_entries<'a>(entries: &'a [MediaSampleEntry], query: &MediaQuery, now_ms: i128) -> impl Iterator<Item = (usize, &'a MediaSampleEntry)> {
    let search = query.search.trim();
    let match_rel_path = search.contains('/') || search.contains('\\');
    let normalized_search = if match_rel_path { search.replace('\\', "/") } else { search.to_string() };
    let words = drum_words(search);
    let mut terms: Vec<_> = words.split_whitespace().map(|word| drum_alias(word).to_owned()).collect();
    if match_rel_path
        || search.contains(['*', '?'])
        || !terms.iter().any(|t| matches!(t.as_str(), "kick" | "snare" | "hihat" | "rim" | "ride" | "crash" | "tom"))
    {
        terms.clear();
    }
    let folder = query.folder.as_deref().map(|f| f.trim_matches(['/', '\\']).replace('\\', "/")).filter(|f| !f.is_empty());
    entries.iter().enumerate().filter_map(move |(idx, entry)| {
        if let Some(folder) = folder.as_deref()
            && !in_folder(&entry.rel_path, folder, query.folder_only)
        {
            return None;
        }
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
                    || matches_drum_words(&terms, &entry.rel_path)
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

        Some((idx, entry))
    })
}

/// Whether `rel_path` is inside `folder` (no leading or trailing `/`): directly when `only`, else
/// at any depth. ASCII case is ignored, as Windows folder names are.
pub fn in_folder(rel_path: &str, folder: &str, only: bool) -> bool {
    let rel = rel_path.replace('\\', "/");
    let Some(head) = rel.get(..folder.len()) else {
        return false;
    };
    if !head.eq_ignore_ascii_case(folder) || rel.as_bytes().get(folder.len()) != Some(&b'/') {
        return false;
    }
    !only || !rel[folder.len() + 1..].contains('/')
}

/// Compares two entries using the selected metadata column and direction.
pub fn compare_media_entries(query: &MediaQuery, a: &MediaSampleEntry, b: &MediaSampleEntry) -> Ordering {
    let order = match query.sort_column {
        SortColumn::Name => compare_names(&a.file_name, &b.file_name).then_with(|| a.rel_path.cmp(&b.rel_path)),
        SortColumn::Length => a.duration_ms.total_cmp(&b.duration_ms).then_with(|| compare_names(&a.file_name, &b.file_name)),
        SortColumn::Folder => compare_names(top_folder(&a.rel_path), top_folder(&b.rel_path))
            .then_with(|| compare_names(&a.file_name, &b.file_name))
            .then_with(|| a.rel_path.cmp(&b.rel_path)),
        SortColumn::Date => a.mtime_ms.cmp(&b.mtime_ms).then_with(|| compare_names(&a.file_name, &b.file_name)),
    };
    match query.sort_direction {
        SortDirection::Asc => order,
        SortDirection::Desc => order.reverse(),
    }
}

/// The top folder of a library-relative path: `Drums` for `Drums/Kicks/kick.wav`, empty for a file
/// directly in the library. Splits on `/` (what the index writes) and on `\`.
pub fn top_folder(rel_path: &str) -> &str {
    rel_path.find(['/', '\\']).map_or("", |i| &rel_path[..i])
}

/// Case-insensitive natural file name order (`"clap2.wav"` < `"clap10.wav"`), also used to break similarity score ties.
pub fn compare_names(a: &str, b: &str) -> Ordering {
    dawsu_foundation::natural_cmp(a, b).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_folder_is_the_first_path_component() {
        assert_eq!(top_folder("Drums/Kicks/kick.wav"), "Drums");
        assert_eq!(top_folder("Drums\\Kicks\\kick.wav"), "Drums");
        assert_eq!(top_folder("snare.wav"), "");
        assert_eq!(top_folder("Ü-Pack/ä.wav"), "Ü-Pack");
    }

    #[test]
    fn folder_sort_orders_by_top_folder_then_name() {
        let entry = |rel: &str| MediaSampleEntry {
            title: None,
            rel_path: rel.into(),
            file_name: rel.rsplit('/').next().unwrap().into(),
            size_bytes: 0,
            mtime_ms: 0,
            duration_ms: 0.0,
            sample_rate: 44_100,
            bit_depth: None,
            channels: 1,
            codec: crate::AudioCodec::Wav,
        };
        let mut entries = [entry("b-pack/a.wav"), entry("root.wav"), entry("A-pack/z.wav"), entry("A-pack/sub/b.wav")];
        let query = MediaQuery { sort_column: SortColumn::Folder, ..MediaQuery::default() };
        entries.sort_by(|a, b| compare_media_entries(&query, a, b));
        let order: Vec<&str> = entries.iter().map(|e| e.rel_path.as_str()).collect();
        assert_eq!(order, ["root.wav", "A-pack/sub/b.wav", "A-pack/z.wav", "b-pack/a.wav"]);
    }

    fn dated(rel: &str, mtime_ms: i128) -> MediaSampleEntry {
        MediaSampleEntry {
            title: None,
            rel_path: rel.into(),
            file_name: rel.rsplit('/').next().unwrap().into(),
            size_bytes: 0,
            mtime_ms,
            duration_ms: 0.0,
            sample_rate: 44_100,
            bit_depth: None,
            channels: 1,
            codec: crate::AudioCodec::Wav,
        }
    }

    #[test]
    fn drum_aliases_match_across_kit_and_articulation_without_expanding_globs() {
        let entries = [
            dated("Studio/BD_R.wav", 0),
            dated("Studio/HH-Closed-Tip.wav", 0),
            dated("Studio/SD_Rim.wav", 0),
            dated("Other/kick.wav", 0),
            dated("Studio/shh.wav", 0),
        ];
        let search = |s: &str| {
            let q = MediaQuery { search: s.into(), ..Default::default() };
            matching_media_entries(&entries, &q, 0).map(|(i, _)| i).collect::<Vec<_>>()
        };
        assert_eq!(search("studio kick"), [0]);
        assert_eq!(search("studio hi-hat tip"), [1]);
        assert_eq!(search("snare rim"), [2]);
        assert_eq!(search("bd"), [0, 3]);
        assert_eq!(search("*kick*"), [3]);
        assert!(search("Studio/kick").is_empty());
    }

    #[test]
    fn date_sort_orders_by_modified_time_both_ways_then_name() {
        let entries = [dated("c.wav", 30), dated("b.wav", 10), dated("a.wav", 30)];
        let mut q = MediaQuery { sort_column: SortColumn::Date, ..MediaQuery::default() };
        let mut sorted = entries.clone();
        sorted.sort_by(|a, b| compare_media_entries(&q, a, b));
        assert_eq!(sorted.iter().map(|e| e.file_name.as_str()).collect::<Vec<_>>(), ["b.wav", "a.wav", "c.wav"]);
        q.sort_direction = SortDirection::Desc;
        sorted.sort_by(|a, b| compare_media_entries(&q, a, b));
        assert_eq!(sorted.iter().map(|e| e.file_name.as_str()).collect::<Vec<_>>(), ["c.wav", "a.wav", "b.wav"]);
    }

    #[test]
    fn folder_scope_keeps_the_folder_with_or_without_subfolders() {
        let entries = [dated("Kit/kick.wav", 0), dated("Kit/Sub/snare.wav", 0), dated("Kitchen/pan.wav", 0), dated("root.wav", 0), dated("kit/hat.wav", 0)];
        let names = |q: &MediaQuery| matching_media_entries(&entries, q, 0).map(|(_, e)| e.rel_path.clone()).collect::<Vec<_>>();
        let mut q = MediaQuery { folder: Some("Kit".into()), ..MediaQuery::default() };
        assert_eq!(names(&q), ["Kit/kick.wav", "Kit/Sub/snare.wav", "kit/hat.wav"], "a prefix of another folder name is not inside it");
        q.folder_only = true;
        assert_eq!(names(&q), ["Kit/kick.wav", "kit/hat.wav"]);
        q.folder = Some("/Kit/Sub/".into());
        assert_eq!(names(&q), ["Kit/Sub/snare.wav"], "slashes around the folder are ignored");
        q.folder = Some(String::new());
        assert_eq!(names(&q).len(), 5, "an empty folder is the whole place");
        assert_eq!(q.active_filter_count(), 0, "the folder is navigation, not a filter");
        assert!(in_folder("Ü-Pack\\ä.wav", "Ü-Pack", true), "backslashes and non-ASCII names");
        assert!(!in_folder("Ü", "Ü-Pack", false), "a shorter path never panics");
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
}
