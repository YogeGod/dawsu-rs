//! Fast Songs folder index: discovers osu!'s binary `osu!.db` (beside `Songs/` or via
//! `osu!.*.cfg` `BeatmapDirectory`), persists a compact `.sidx` cache under `data_root`,
//! reconciles newly added or locally modified folders, and falls back to a bounded parallel
//! header-only `.osu` scan when `osu!.db` is absent or unreadable.

use dawsu_foundation::safe_write;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

mod binary;
mod build;
mod scan;

pub use binary::{parse_collection_db, parse_osu_db, parse_osu_db_with_folders};
pub use build::{
    build_songs_index, build_songs_index_from_cache, build_songs_index_with_source,
    collection_db_stamp, discover_osu_db, discover_osu_db_with_candidates, load_or_build_songs_index,
    read_collection_db, read_file_with_share_retry, system_time_stamp,
};
pub use scan::scan_songs_folder_fallback;
use binary::{cache_file_path, encode_cache_bytes};
use build::{clean_path_for_compare, folder_mtime, is_safe_folder_name, is_safe_osu_filename, stat_osu_db};
use scan::scan_single_folder;
#[cfg(test)]
use build::finalize_songs_index;

const CACHE_MAGIC: &[u8; 8] = b"DWSIDX01";
const CACHE_VERSION: u32 = 3;
pub const SOURCE_OSU_DB: u8 = 1;
pub const SOURCE_FOLDER_SCAN: u8 = 2;

const MAX_LOCAL_NEWER_RESCAN: usize = 256;
const PARALLEL_THRESHOLD: usize = 16;
const MAX_SCAN_WORKERS: usize = 8;
const HEADER_MAX_LINES: usize = 512;
const HEADER_MAX_BYTES: usize = 65_536;
const MIN_OSU_DB_ENTRY_BYTES: usize = 50;
const MIN_SIDX_RECORD_BYTES: usize = 49;
const MIN_SIDX_DIFF_BYTES: usize = 102;

/// One `.osu` difficulty inside a mapset.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongDiffEntry {
    pub version: String,
    pub path: String,
    pub mode: u8,
    /// The difficulty's own-mode star rating (0 when osu! has not rated it).
    pub stars: f64,
    /// Passes the current filters; a card shows only these, the mapset panel shows all.
    pub matched: bool,
}

/// What osu!.db knows about one difficulty; zeros for a difficulty found only by a folder scan.
#[derive(Debug, Clone, PartialEq)]
pub struct DiffStats {
    pub md5: String,
    pub beatmap_id: i32,
    /// osu!lazer `BeatmapOnlineStatus` value (-3 Unknown .. 4 Loved).
    pub status: i8,
    /// Nomod star rating per mode (osu!, taiko, catch, mania).
    pub stars: [f64; 4],
    pub ar: f32,
    pub cs: f32,
    pub hp: f32,
    pub od: f32,
    pub length_ms: f64,
    pub bpm: f64,
    /// Unix ms; `None` when never played.
    pub last_played_ms: Option<i64>,
    /// Unix ms of osu!.db's last-modified time (0 when unknown).
    pub added_ms: i64,
    /// osu!stable grade per mode (0 Silver SS .. 7 D, 8 F, 9 none).
    pub grades: [u8; 4],
}

pub const STATUS_UNKNOWN: i8 = -3;
pub const GRADE_NONE: u8 = 9;

impl Default for DiffStats {
    fn default() -> Self {
        Self {
            md5: String::new(),
            beatmap_id: 0,
            status: STATUS_UNKNOWN,
            stars: [0.0; 4],
            ar: 0.0,
            cs: 0.0,
            hp: 0.0,
            od: 0.0,
            length_ms: 0.0,
            bpm: 0.0,
            last_played_ms: None,
            added_ms: 0,
            grades: [GRADE_NONE; 4],
        }
    }
}

/// osu!stable's ranked-status byte as an osu!lazer `BeatmapOnlineStatus` value.
/// osu!stable lumps pending, WIP and graveyard together as 2.
pub fn status_from_stable(byte: u8) -> i8 {
    match byte {
        2 => 0,
        4 => 1,
        5 => 2,
        6 => 3,
        7 => 4,
        _ => STATUS_UNKNOWN,
    }
}

const DOTNET_UNIX_EPOCH_TICKS: i64 = 621_355_968_000_000_000;

/// .NET ticks (100 ns since 0001-01-01) as unix ms; `None` for 0 or a negative value.
fn ticks_to_unix_ms(ticks: i64) -> Option<i64> {
    (ticks > 0).then(|| (ticks - DOTNET_UNIX_EPOCH_TICKS).div_euclid(10_000))
}

/// osu!lazer `Beatmap.GetMostCommonBeatLength` as BPM over `(beat_length, time)` red lines:
/// the first line counts from 0, the last runs to `last_time`, beat lengths group at 1e-3 ms.
pub fn most_common_bpm(points: &[(f64, f64)], last_time: f64) -> f64 {
    const DEFAULT_BEAT_LENGTH: f64 = 1000.0;
    let points: Vec<(f64, f64)> = points
        .iter()
        .map(|&(len, t)| (len.clamp(6.0, 60_000.0), t))
        .collect();
    let last_time = if last_time > 0.0 {
        last_time
    } else {
        points.last().map_or(0.0, |p| p.1)
    };
    let mut groups: Vec<(f64, f64)> = Vec::new();
    for (i, &(len, time)) in points.iter().enumerate() {
        let duration = if time > last_time {
            0.0
        } else {
            let start = if i == 0 { 0.0 } else { time };
            let end = points.get(i + 1).map_or(last_time, |p| p.1);
            end - start
        };
        let key = (len * 1000.0).round() / 1000.0;
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(g) => g.1 += duration,
            None => groups.push((key, duration)),
        }
    }
    // OrderByDescending is stable: the first group wins a tie.
    let mut best: Option<(f64, f64)> = None;
    for g in groups {
        if best.is_none_or(|b| g.1 > b.1) {
            best = Some(g);
        }
    }
    let beat = match best {
        Some((len, _)) if len != 0.0 => {
            let min = points.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
            let max = points.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
            len.clamp(min, max)
        }
        _ => DEFAULT_BEAT_LENGTH,
    };
    60_000.0 / beat
}

/// One mapset folder grouping all of its difficulties.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongMapsetEntry {
    pub set_id: i32,
    pub artist: String,
    pub title: String,
    pub creator: String,
    pub tags: String,
    pub folder: String,
    pub diffs: Vec<SongDiffEntry>,
    /// osu! ranked status is Ranked or Approved (osu!.db only; folder-scan sets stay false).
    pub ranked: bool,
}

/// Search response returned to the UI.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongsSearchResult {
    pub total_mapsets: usize,
    pub total_diffs: usize,
    pub online_mapsets: usize,
    pub source: &'static str,
    pub matches: Vec<SongMapsetEntry>,
    /// Cards that matched before the page limit (in the open group when grouping).
    pub matching: usize,
    pub groups: Vec<crate::songs_filter::GroupSummary>,
    pub open_group: Option<String>,
    pub collections: Vec<crate::songs_filter::CollectionSummary>,
    /// Search keywords osu!stable cannot back (`ranked`, `created`, `submitted`, `divisor`).
    pub skipped: Vec<String>,
}

/// Size and modification timestamp used to detect changes without hashing whole files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStamp {
    pub len: u64,
    pub mtime_secs: i64,
    pub mtime_nanos: u32,
}

impl FileStamp {
    pub fn mtime(&self) -> (i64, u32) {
        (self.mtime_secs, self.mtime_nanos)
    }
}

/// Identity and size/timestamp stamp for a paired `osu!.db` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsuDbFingerprint {
    pub path: PathBuf,
    pub stamp: FileStamp,
}

/// Cheaply verifiable filesystem stamp for an in-memory [`SongsIndex`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongsFingerprint {
    pub songs_dir: PathBuf,
    pub songs_dir_mtime: (i64, u32),
    pub osu_db: Option<OsuDbFingerprint>,
}

/// One indexed mapset paired with cache metadata, per-difficulty stats and lowercased fields.
#[derive(Debug, Clone, PartialEq)]
pub struct IndexedMapset {
    pub entry: SongMapsetEntry,
    pub folder_mtime: (i64, u32),
    pub from_osu_db: bool,
    pub artist_unicode: String,
    pub title_unicode: String,
    pub source: String,
    /// Parallel to `entry.diffs`.
    pub diff_stats: Vec<DiffStats>,
    /// Oldest osu!.db last-modified time of the set's difficulties, else the folder mtime (unix ms).
    pub added_ms: i64,
    pub(crate) lower: LowerFields,
    diff_filenames: Vec<String>,
}

/// Lowercased copies of the text fields searched on every keystroke.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct LowerFields {
    pub artist: String,
    pub artist_unicode: String,
    pub title: String,
    pub title_unicode: String,
    pub creator: String,
    pub source: String,
    pub tags: String,
    pub folder: String,
    /// Parallel to `entry.diffs`.
    pub diffs: Vec<String>,
}

impl IndexedMapset {
    fn from_record(record: FolderRecord, songs_dir: &Path) -> Self {
        let folder_path = songs_dir.join(&record.folder);
        let mut pairs: Vec<(String, String, u8, DiffStats)> = record
            .diffs
            .into_iter()
            .filter(|d| is_safe_osu_filename(&d.filename))
            .map(|d| {
                let version = if d.version.is_empty() {
                    Path::new(&d.filename)
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| d.filename.clone())
                } else {
                    d.version
                };
                (version, d.filename, d.mode, d.stats)
            })
            .collect();
        pairs.sort_by_cached_key(|(version, filename, _, _)| {
            (version.to_lowercase(), filename.to_lowercase())
        });

        let mut diffs = Vec::with_capacity(pairs.len());
        let mut diff_filenames = Vec::with_capacity(pairs.len());
        let mut diff_stats = Vec::with_capacity(pairs.len());
        for (version, filename, mode, stats) in pairs {
            diffs.push(SongDiffEntry {
                version,
                path: folder_path.join(&filename).to_string_lossy().into_owned(),
                mode,
                stars: stats.stars[usize::from(mode.min(3))],
                matched: true,
            });
            diff_filenames.push(filename);
            diff_stats.push(stats);
        }
        let folder_ms = record.folder_mtime.0.saturating_mul(1000)
            + i64::from(record.folder_mtime.1 / 1_000_000);
        let added_ms = diff_stats
            .iter()
            .map(|s| s.added_ms)
            .filter(|&ms| ms != 0)
            .min()
            .unwrap_or(folder_ms);

        let entry = SongMapsetEntry {
            set_id: record.set_id,
            artist: record.artist,
            title: record.title,
            creator: record.creator,
            tags: record.tags,
            folder: record.folder,
            diffs,
            ranked: record.ranked,
        };
        let lower = LowerFields {
            artist: entry.artist.to_lowercase(),
            artist_unicode: record.artist_unicode.to_lowercase(),
            title: entry.title.to_lowercase(),
            title_unicode: record.title_unicode.to_lowercase(),
            creator: entry.creator.to_lowercase(),
            source: record.source.to_lowercase(),
            tags: entry.tags.to_lowercase(),
            folder: entry.folder.to_lowercase(),
            diffs: entry.diffs.iter().map(|d| d.version.to_lowercase()).collect(),
        };
        Self {
            entry,
            folder_mtime: record.folder_mtime,
            from_osu_db: record.from_osu_db,
            artist_unicode: record.artist_unicode,
            title_unicode: record.title_unicode,
            source: record.source,
            diff_stats,
            added_ms,
            lower,
            diff_filenames,
        }
    }

    fn to_record(&self) -> FolderRecord {
        let diffs = self
            .entry
            .diffs
            .iter()
            .zip(self.diff_filenames.iter())
            .zip(self.diff_stats.iter())
            .map(|((diff, filename), stats)| CachedDiff {
                version: diff.version.clone(),
                filename: filename.clone(),
                mode: diff.mode,
                stats: stats.clone(),
            })
            .collect();
        FolderRecord {
            folder: self.entry.folder.clone(),
            folder_mtime: self.folder_mtime,
            from_osu_db: self.from_osu_db,
            ranked: self.entry.ranked,
            set_id: self.entry.set_id,
            artist: self.entry.artist.clone(),
            title: self.entry.title.clone(),
            creator: self.entry.creator.clone(),
            tags: self.entry.tags.clone(),
            artist_unicode: self.artist_unicode.clone(),
            title_unicode: self.title_unicode.clone(),
            source: self.source.clone(),
            diffs,
        }
    }
}

/// Complete searchable Songs folder index with cache metadata and precomputed haystacks.
#[derive(Debug, Clone)]
pub struct SongsIndex {
    pub songs_dir: PathBuf,
    pub source: &'static str,
    pub source_kind: u8,
    pub total_diffs: usize,
    pub fingerprint: SongsFingerprint,
    pub persisted_osu_db: Option<OsuDbFingerprint>,
    pub mapsets: Vec<IndexedMapset>,
    pub empty_folders: HashMap<String, (String, (i64, u32))>,
    /// osu!.db's player name, for "My maps" (empty for a folder-scan index).
    pub player_name: String,
}

impl SongsIndex {
    /// Default-filter search (no collections), as before the lazer filters: `online_only` drops
    /// sets with no online beatmap set id before `limit` is applied.
    pub fn search(&self, query: &str, limit: usize, online_only: bool) -> Vec<SongMapsetEntry> {
        let opts = crate::songs_filter::SongsFilterOptions {
            online_only,
            ..Default::default()
        };
        self.filter(query, &opts, &[], limit).matches
    }

    /// [`filter`](Self::filter) without the difficulties whose `.osu` file is gone: osu!stable can
    /// write a deleted difficulty back into osu!.db. A page holds `limit` cards, so this is a
    /// handful of file checks; a card left with nothing to show is left out.
    pub fn search_on_disk(
        &self,
        query: &str,
        opts: &crate::songs_filter::SongsFilterOptions,
        collections: &[crate::songs_filter::Collection],
        limit: usize,
    ) -> crate::songs_filter::FilterOutcome {
        let mut outcome = self.filter(query, opts, collections, limit);
        outcome.matches.retain_mut(|entry| {
            entry.diffs.retain(|d| Path::new(&d.path).is_file());
            entry.diffs.iter().any(|d| d.matched)
        });
        outcome
    }

    /// Cheap filesystem staleness check (at most 2 `stat` calls).
    pub fn is_fresh(&self) -> bool {
        if folder_mtime(&self.songs_dir) != self.fingerprint.songs_dir_mtime {
            return false;
        }
        match &self.fingerprint.osu_db {
            Some(prev) => stat_osu_db(&prev.path).as_ref() == Some(prev),
            None => !self
                .songs_dir
                .parent()
                .is_some_and(|p| p.join("osu!.db").is_file()),
        }
    }

    /// Re-scans one direct subfolder of `songs_dir` in place after e.g. `create_hitsound_diff`.
    /// Returns `false` (no-op) when `mapset_folder` is not a direct child of `self.songs_dir`.
    pub fn patch_folder(&mut self, mapset_folder: &Path) -> bool {
        let Some(parent) = mapset_folder.parent() else {
            return false;
        };
        if clean_path_for_compare(parent) != clean_path_for_compare(&self.songs_dir) {
            return false;
        }
        let Some(folder_name) = mapset_folder.file_name().map(|n| n.to_string_lossy().into_owned())
        else {
            return false;
        };
        if !is_safe_folder_name(&folder_name) {
            return false;
        }

        let folder_key = folder_name.to_lowercase();
        let existing_pos = self
            .mapsets
            .iter()
            .position(|m| m.entry.folder.to_lowercase() == folder_key);

        if !mapset_folder.is_dir() {
            let mut changed = false;
            if let Some(pos) = existing_pos {
                let removed = self.mapsets.remove(pos);
                self.total_diffs = self.total_diffs.saturating_sub(removed.entry.diffs.len());
                changed = true;
            }
            if self.empty_folders.remove(&folder_key).is_some() {
                changed = true;
            }
            if changed {
                self.fingerprint.songs_dir_mtime = folder_mtime(&self.songs_dir);
            }
            return changed;
        }

        let info = SubfolderInfo {
            path: self.songs_dir.join(&folder_name),
            name: folder_name,
            mtime: folder_mtime(mapset_folder),
        };
        let mut scanned = scan_single_folder(&info);
        // `.osu` headers carry no osu!.db data: keep the ranked flag and stats it gave this folder.
        if let Some(pos) = existing_pos {
            carry_db_stats(&self.mapsets[pos].to_record(), &mut scanned);
        }

        if scanned.diffs.is_empty() {
            if let Some(pos) = existing_pos {
                let removed = self.mapsets.remove(pos);
                self.total_diffs = self.total_diffs.saturating_sub(removed.entry.diffs.len());
            }
            self.empty_folders
                .insert(folder_key, (scanned.folder, scanned.folder_mtime));
        } else {
            self.empty_folders.remove(&folder_key);
            let indexed = IndexedMapset::from_record(scanned, &self.songs_dir);
            if let Some(pos) = existing_pos {
                let old_diffs = self.mapsets[pos].entry.diffs.len();
                self.total_diffs = self.total_diffs.saturating_sub(old_diffs) + indexed.entry.diffs.len();
                self.mapsets[pos] = indexed;
            } else {
                self.total_diffs += indexed.entry.diffs.len();
                self.mapsets.push(indexed);
            }
            self.mapsets.sort_by_cached_key(|m| {
                (
                    m.entry.artist.to_lowercase(),
                    m.entry.title.to_lowercase(),
                    m.entry.folder.to_lowercase(),
                )
            });
        }

        self.fingerprint.songs_dir_mtime = folder_mtime(&self.songs_dir);
        true
    }

    /// Persists this index atomically to `<cache_root>/songs-index/<hash>.sidx`.
    pub fn save_to_cache(&self, cache_root: &Path) -> io::Result<()> {
        let cache_path = cache_file_path(cache_root, &self.songs_dir);
        if let Some(parent) = cache_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let bytes = encode_cache_bytes(self);
        safe_write::write_new(&cache_path, &bytes).map_err(|e| io::Error::other(e.to_string()))
    }

    /// osu!.db's own-mode star rating of the `.osu` file at `osu_path`, or `None` when the file is
    /// not directly inside a mapset folder of `songs_dir` or osu! has not rated it (0).
    /// Both sides are canonicalised with `\\?\` stripped; the folder name, then the file name,
    /// match ASCII case-insensitively.
    pub fn stars_for(&self, osu_path: &Path) -> Option<f64> {
        let resolved = fs::canonicalize(osu_path).unwrap_or_else(|_| osu_path.to_path_buf());
        let osu_path = PathBuf::from(dawsu_foundation::path::display_path(&resolved));
        let file_name = osu_path.file_name()?.to_str()?;
        let folder = osu_path.parent()?;
        let folder_name = folder.file_name()?.to_str()?;
        if clean_path_for_compare(folder.parent()?) != clean_path_for_compare(&self.songs_dir) {
            return None;
        }
        let set = self.mapsets.iter().find(|m| m.entry.folder.eq_ignore_ascii_case(folder_name))?;
        let i = set.diff_filenames.iter().position(|f| f.eq_ignore_ascii_case(file_name))?;
        let stars = set.entry.diffs.get(i)?.stars;
        (stars.is_finite() && stars > 0.0).then_some(stars)
    }

    /// Finds the best matching `.osu` path for a moved recent map without cloning the index.
    pub fn find_relink_candidate(&self, missing_osu_path: &Path) -> Option<PathBuf> {
        find_relink_candidate_iter(self.mapsets.iter().map(|m| &m.entry), missing_osu_path)
    }
}

/// Locates the best candidate `.osu` path across pre-indexed mapsets.
pub fn find_relink_candidate(
    entries: &[SongMapsetEntry],
    missing_osu_path: &Path,
) -> Option<PathBuf> {
    find_relink_candidate_iter(entries.iter(), missing_osu_path)
}

fn find_relink_candidate_iter<'a>(
    entries: impl Iterator<Item = &'a SongMapsetEntry>,
    missing_osu_path: &Path,
) -> Option<PathBuf> {
    let missing_file = missing_osu_path.file_name()?.to_str()?;
    let old_folder_name = missing_osu_path
        .parent()?
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let mut best: Option<(u32, PathBuf)> = None;
    for set in entries {
        let folder_matches = set.folder.to_ascii_lowercase() == old_folder_name;
        for diff in &set.diffs {
            let candidate = PathBuf::from(&diff.path);
            let file_matches = candidate
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(missing_file));
            let score = u32::from(folder_matches) * 2 + u32::from(file_matches) * 3;
            if score > 0
                && candidate.is_file()
                && best.as_ref().is_none_or(|(s, _)| score > *s)
            {
                best = Some((score, candidate));
            }
        }
    }
    best.map(|(_, p)| p)
}

#[derive(Debug, Clone)]
struct SubfolderInfo {
    path: PathBuf,
    name: String,
    mtime: (i64, u32),
}

/// Why the Songs folder cannot be listed (missing, not a folder, no access). The index reads
/// an unreadable folder as empty, so a caller that must tell "no mapsets" from "no folder"
/// asks this first (the start screen shows the error, not "No mapsets found").
pub fn check_songs_folder(songs_dir: &Path) -> io::Result<()> {
    fs::read_dir(songs_dir).map(drop)
}

fn list_subfolders(songs_dir: &Path) -> HashMap<String, SubfolderInfo> {
    let mut map = HashMap::new();
    let Ok(entries) = fs::read_dir(songs_dir) else {
        return map;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !(ft.is_dir() || ft.is_symlink()) {
            continue;
        }
        let path = entry.path();
        // Use `fs::metadata(&path)` rather than `entry.metadata()`: on Windows NTFS,
        // `FindNextFileW` (`DirEntry::metadata`) reads the parent `$I30` index cache,
        // which can stay stale after files are added/removed inside a mapset folder,
        // whereas `fs::metadata` reads the folder's live mtime (matching `folder_mtime`).
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        let mtime = meta
            .modified()
            .map(system_time_stamp)
            .unwrap_or((0, 0));

        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_safe_folder_name(&name) {
            continue;
        }
        map.insert(name.to_lowercase(), SubfolderInfo { path, name, mtime });
    }
    map
}

#[derive(Debug, Clone, Default)]
struct CachedDiff {
    version: String,
    filename: String,
    mode: u8,
    stats: DiffStats,
}

#[derive(Debug, Clone, Default)]
struct FolderRecord {
    folder: String,
    folder_mtime: (i64, u32),
    from_osu_db: bool,
    ranked: bool,
    set_id: i32,
    artist: String,
    title: String,
    creator: String,
    tags: String,
    artist_unicode: String,
    title_unicode: String,
    source: String,
    diffs: Vec<CachedDiff>,
}

/// Copies what only osu!.db knows (ranked flag, source, per-diff stats by filename, and the set
/// id when the rescanned `.osu` files name none) from `from` into `into`: a `.osu` header rescan
/// reads none of it.
fn carry_db_stats(from: &FolderRecord, into: &mut FolderRecord) {
    into.ranked = from.ranked;
    if into.set_id <= 0 && from.set_id > 0 {
        into.set_id = from.set_id;
    }
    if into.source.is_empty() {
        into.source.clone_from(&from.source);
    }
    let by_file: HashMap<String, &DiffStats> = from
        .diffs
        .iter()
        .map(|d| (d.filename.to_lowercase(), &d.stats))
        .collect();
    for diff in &mut into.diffs {
        if let Some(stats) = by_file.get(&diff.filename.to_lowercase()) {
            diff.stats = (*stats).clone();
        }
    }
}

/// A mapset for tests elsewhere in the crate (`FolderRecord` stays private).
#[cfg(test)]
#[derive(Default)]
pub(crate) struct TestSet {
    pub folder: &'static str,
    pub artist: &'static str,
    pub artist_unicode: &'static str,
    pub title: &'static str,
    pub creator: &'static str,
    pub tags: &'static str,
    pub source: &'static str,
    pub set_id: i32,
    pub ranked: bool,
    /// (version, mode, stats)
    pub diffs: Vec<(&'static str, u8, DiffStats)>,
}

#[cfg(test)]
pub(crate) fn test_index(sets: Vec<TestSet>, player_name: &str) -> SongsIndex {
    let records = sets
        .into_iter()
        .map(|t| FolderRecord {
            folder: t.folder.into(),
            from_osu_db: true,
            ranked: t.ranked,
            set_id: t.set_id,
            artist: t.artist.into(),
            artist_unicode: t.artist_unicode.into(),
            title: t.title.into(),
            creator: t.creator.into(),
            tags: t.tags.into(),
            source: t.source.into(),
            diffs: t
                .diffs
                .into_iter()
                .map(|(version, mode, stats)| CachedDiff {
                    version: version.into(),
                    filename: format!("{version}.osu"),
                    mode,
                    stats,
                })
                .collect(),
            ..FolderRecord::default()
        })
        .collect();
    let fp = SongsFingerprint { songs_dir: PathBuf::from("Songs"), songs_dir_mtime: (0, 0), osu_db: None };
    finalize_songs_index(Path::new("Songs"), "osu!.db", SOURCE_OSU_DB, fp, None, records, player_name.into())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod stars_for_tests {
    use super::*;
    use dawsu_test_support::Scratch;

    fn stars(osu: f64, taiko: f64) -> DiffStats {
        DiffStats { stars: [osu, taiko, 0.0, 0.0], ..DiffStats::default() }
    }

    /// A Songs folder holding the files on disk, and an index of it.
    fn songs(scratch: &Scratch) -> (PathBuf, SongsIndex) {
        let songs_dir = scratch.path("Songs");
        for (folder, files) in [("1 Artist - Song", ["Hard", "Easy", "Taiko"]), ("2 Other - Song", ["Hard", "x", "y"])] {
            fs::create_dir_all(songs_dir.join(folder)).unwrap();
            for f in files {
                fs::write(songs_dir.join(folder).join(format!("{f}.osu")), b"osu file format v14\n").unwrap();
            }
        }
        let mut index = test_index(
            vec![
                TestSet {
                    folder: "1 Artist - Song",
                    diffs: vec![("Hard", 0, stars(4.5, 0.0)), ("Easy", 0, stars(0.0, 0.0)), ("Taiko", 1, stars(2.0, 3.1))],
                    ..TestSet::default()
                },
                TestSet { folder: "2 Other - Song", diffs: vec![("Hard", 0, stars(6.2, 0.0))], ..TestSet::default() },
            ],
            "",
        );
        index.songs_dir = songs_dir.clone();
        (songs_dir, index)
    }

    #[test]
    fn stars_for_matches_folder_then_file_and_maps_zero_to_none() {
        let scratch = Scratch::new("stars-for-match");
        let (songs_dir, index) = songs(&scratch);
        let set = songs_dir.join("1 Artist - Song");
        assert_eq!(index.stars_for(&set.join("Hard.osu")), Some(4.5));
        assert_eq!(index.stars_for(&songs_dir.join("2 Other - Song").join("Hard.osu")), Some(6.2));
        assert_eq!(index.stars_for(&set.join("Taiko.osu")), Some(3.1), "own-mode stars");
        assert_eq!(index.stars_for(&set.join("Easy.osu")), None, "0 is unrated");
        assert_eq!(index.stars_for(&set.join("Missing.osu")), None);
        assert_eq!(index.stars_for(&songs_dir.join("3 Unknown").join("Hard.osu")), None);
        // A copy of the set outside the Songs folder is not the indexed map.
        let copy = scratch.path("Copies").join("1 Artist - Song");
        fs::create_dir_all(&copy).unwrap();
        fs::write(copy.join("Hard.osu"), b"osu file format v14\n").unwrap();
        assert_eq!(index.stars_for(&copy.join("Hard.osu")), None);
    }

    #[test]
    fn stars_for_matches_unc_and_case_variants() {
        let scratch = Scratch::new("stars-for-unc");
        let (songs_dir, mut index) = songs(&scratch);
        let canonical = fs::canonicalize(&songs_dir).unwrap();
        // Index side canonical (with `\\?\` on Windows), lookup side plain, and the reverse.
        index.songs_dir = canonical.clone();
        assert_eq!(index.stars_for(&songs_dir.join("1 artist - song").join("HARD.OSU")), Some(4.5));
        index.songs_dir = songs_dir.clone();
        assert_eq!(index.stars_for(&canonical.join("1 ARTIST - SONG").join("hard.osu")), Some(4.5));
        #[cfg(windows)]
        {
            let plain = dawsu_foundation::path::display_path(&canonical);
            let verbatim = PathBuf::from(format!(r"\\?\{plain}"));
            assert_eq!(index.stars_for(&verbatim.join("1 Artist - Song").join("Hard.osu")), Some(4.5));
            index.songs_dir = verbatim;
            assert_eq!(index.stars_for(&PathBuf::from(&plain).join("1 Artist - Song").join("Hard.osu")), Some(4.5));
        }
    }
}

#[cfg(test)]
mod songs_folder_check_tests {
    use super::check_songs_folder;
    use dawsu_test_support::Scratch;

    /// R-UX-START M5: a missing or non-folder Songs path is an error, not an empty index.
    #[test]
    fn a_missing_or_file_songs_folder_is_an_error() {
        let scratch = Scratch::new("songs-folder-check");
        let songs = scratch.path("Songs");
        assert!(check_songs_folder(&songs).is_err(), "a missing folder must be an error");
        std::fs::write(&songs, b"not a folder").unwrap();
        assert!(check_songs_folder(&songs).is_err(), "a file must be an error");
        let real = scratch.path("Real Songs");
        std::fs::create_dir_all(&real).unwrap();
        assert!(check_songs_folder(&real).is_ok(), "an empty folder is fine");
    }
}
