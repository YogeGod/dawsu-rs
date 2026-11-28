//! Fast Songs folder index: discovers osu!'s binary `osu!.db` (beside `Songs/` or via
//! `osu!.*.cfg` `BeatmapDirectory`), persists a compact `.sidx` cache under `data_root`,
//! reconciles newly added or locally modified folders, and falls back to a bounded parallel
//! header-only `.osu` scan when `osu!.db` is absent or unreadable.

use dawsu_foundation::{digest::sha256_hex, safe_write};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

/// Build the Songs folder index, using `osu!.db` when available
/// and falling back to a parallel header-only `.osu` scan otherwise.
pub fn build_songs_index(songs_dir: &Path) -> Vec<SongMapsetEntry> {
    build_songs_index_with_source(songs_dir).0
}

/// Same as [`build_songs_index`], also reporting which source populated it
/// (`"osu!.db"` or `"folder-scan"`).
pub fn build_songs_index_with_source(songs_dir: &Path) -> (Vec<SongMapsetEntry>, &'static str) {
    if let Some(db_path) = discover_osu_db(songs_dir)
        && let Ok(bytes) = read_file_with_share_retry(&db_path)
        && let Ok(entries) = parse_osu_db(&bytes, songs_dir)
        && !entries.is_empty()
    {
        return (entries, "osu!.db");
    }
    (scan_songs_folder_fallback(songs_dir), "folder-scan")
}

/// Loads from the on-disk `.sidx` cache when fresh, reconciles deltas / `osu!.db`,
/// and persists the updated `.sidx` cache under `cache_root`.
pub fn load_or_build_songs_index(
    songs_dir: &Path,
    cache_root: &Path,
    force_refresh: bool,
) -> SongsIndex {
    let (index, needs_save) = build_songs_index_from_cache(songs_dir, cache_root, force_refresh);
    if needs_save {
        let _ = index.save_to_cache(cache_root);
    }
    index
}

/// Builds a [`SongsIndex`] using `.sidx` and `osu!.db` without writing the `.sidx` file yet.
/// Returns `(index, needs_save)` so callers with generation guards can skip stale disk writes.
pub fn build_songs_index_from_cache(
    songs_dir: &Path,
    cache_root: &Path,
    force_refresh: bool,
) -> (SongsIndex, bool) {
    let songs_dir_mtime = folder_mtime(songs_dir);
    let osu_db_fp = discover_osu_db(songs_dir)
        .as_deref()
        .and_then(stat_osu_db);
    let subfolders = list_subfolders(songs_dir);
    let live_fp = SongsFingerprint {
        songs_dir: songs_dir.to_path_buf(),
        songs_dir_mtime,
        osu_db: osu_db_fp.clone(),
    };
    let cached = load_cache_file(&cache_file_path(cache_root, songs_dir), songs_dir);
    // A v2 record has no separate Unicode artist/title, source or stats: it only tells which
    // folders hold locally made difficulties, and is read again instead of reused.
    let cached_is_current = cached.as_ref().is_some_and(|c| c.version == CACHE_VERSION);

    // 1. WarmDb: `.sidx` already matches live `osu!.db`; only delta-scan new/changed folders.
    if !force_refresh
        && let Some(db_fp) = osu_db_fp.as_ref()
        && let Some(c) = cached.as_ref()
        && c.source_kind == SOURCE_OSU_DB
        && cached_is_current
        && c.osu_db.as_ref().is_some_and(|prev| db_fp_matches(prev, db_fp))
    {
        let (records, changed) = reconcile_cached_records(&c.records, &subfolders);
        let index = finalize_songs_index(
            songs_dir,
            "osu!.db",
            SOURCE_OSU_DB,
            live_fp,
            Some(db_fp.clone()),
            records,
            c.player_name.clone(),
        );
        return (index, changed);
    }

    // 2. ParseDb (or CacheRescue when `osu!.db` fails and `!force_refresh`).
    if let Some(db_fp) = osu_db_fp.as_ref() {
        if let Ok(bytes) = read_file_with_share_retry(&db_fp.path)
            && let Ok((player_name, mut db_map)) = parse_osu_db_records(&bytes, &subfolders)
            && !db_map.is_empty()
        {
            // osu!.db alone knows ranked status, whichever record (db, cache, rescan) wins below.
            let db_ranked: HashSet<String> = db_map
                .iter()
                .filter(|(_, r)| r.ranked)
                .map(|(key, _)| key.clone())
                .collect();
            // An .osu file without a BeatmapSetID header gives a rescan no online id: keep osu!.db's.
            let db_set_ids: HashMap<String, i32> = db_map
                .iter()
                .filter(|(_, r)| r.set_id > 0)
                .map(|(key, r)| (key.clone(), r.set_id))
                .collect();
            let mut empty_records = Vec::new();
            let mut cached_by_key: HashMap<String, &FolderRecord> = cached
                .as_ref()
                .map(|c| {
                    c.records
                        .iter()
                        .map(|r| (r.folder.to_lowercase(), r))
                        .collect()
                })
                .unwrap_or_default();

            let mut to_scan = Vec::new();
            let mut always_scan = Vec::new();
            let mut locally_newer = Vec::new();
            let db_mtime = db_fp.stamp.mtime();

            for (key, live) in &subfolders {
                if let Some(db_rec) = db_map.get_mut(key) {
                    db_rec.folder_mtime = live.mtime;
                    // M3: preserve locally created diffs (`from_osu_db == false`) even if
                    // osu!stable rewrote `osu!.db` on exit without scanning that folder.
                    if let Some(prev) = cached_by_key.remove(key)
                        && !prev.from_osu_db
                        && has_extra_diffs(prev, db_rec)
                    {
                        if !force_refresh && cached_is_current && prev.folder_mtime == live.mtime {
                            // Keep the local diffs, but osu!.db's fresh stats win for the
                            // diffs it knows.
                            let mut kept = prev.clone();
                            carry_db_stats(db_rec, &mut kept);
                            *db_rec = kept;
                            continue;
                        }
                        always_scan.push(live.clone());
                        continue;
                    }
                    if live.mtime > db_mtime {
                        locally_newer.push(live.clone());
                    }
                } else if !force_refresh
                    && cached_is_current
                    && let Some(prev) = cached_by_key.remove(key)
                    && prev.folder_mtime == live.mtime
                {
                    if prev.diffs.is_empty() {
                        empty_records.push(prev.clone());
                    } else {
                        // osu!.db no longer lists this folder: its old status is stale too.
                        let mut kept = prev.clone();
                        for d in &mut kept.diffs {
                            d.stats.status = STATUS_UNKNOWN;
                        }
                        db_map.insert(key.clone(), kept);
                    }
                } else {
                    to_scan.push(live.clone());
                }
            }

            to_scan.extend(always_scan);
            if locally_newer.len() <= MAX_LOCAL_NEWER_RESCAN {
                to_scan.extend(locally_newer);
            }

            if !to_scan.is_empty() {
                for mut rec in scan_folders_parallel(&to_scan) {
                    let key = rec.folder.to_lowercase();
                    // `db_map` still holds the fresh osu!.db record for a db-known folder.
                    if let Some(fresh) = db_map.get(&key) {
                        carry_db_stats(fresh, &mut rec);
                    }
                    if rec.diffs.is_empty() {
                        db_map.remove(&key);
                        empty_records.push(rec);
                    } else {
                        db_map.insert(key, rec);
                    }
                }
            }

            for (key, rec) in &mut db_map {
                rec.ranked = db_ranked.contains(key);
                if rec.set_id <= 0
                    && let Some(&id) = db_set_ids.get(key)
                {
                    rec.set_id = id;
                }
            }
            let mut records: Vec<FolderRecord> = db_map.into_values().collect();
            records.extend(empty_records);
            let index = finalize_songs_index(
                songs_dir,
                "osu!.db",
                SOURCE_OSU_DB,
                live_fp,
                Some(db_fp.clone()),
                records,
                player_name,
            );
            return (index, true);
        }

        // C3: On `!force_refresh`, rescue from `.sidx` and stamp the LIVE observed `osu!.db`
        // fingerprint in RAM so typing does not re-read and re-fail a corrupt DB per keystroke.
        if !force_refresh && cached_is_current && let Some(c) = cached {
            let (records, changed) = reconcile_cached_records(&c.records, &subfolders);
            let index = finalize_songs_index(
                songs_dir,
                "cache",
                c.source_kind,
                live_fp,
                c.osu_db,
                records,
                c.player_name,
            );
            return (index, changed);
        }
    }

    // 3. WarmScan (`osu!.db` absent, valid `.sidx`, `!force_refresh`).
    if !force_refresh && osu_db_fp.is_none() && cached_is_current && let Some(c) = cached {
        let (records, changed) = reconcile_cached_records(&c.records, &subfolders);
        let index = finalize_songs_index(
            songs_dir,
            "cache",
            SOURCE_FOLDER_SCAN,
            live_fp,
            None,
            records,
            c.player_name,
        );
        return (index, changed);
    }

    // 4. FullScan (cold or `force_refresh` fallback).
    let folder_list: Vec<SubfolderInfo> = subfolders.into_values().collect();
    let records = scan_folders_parallel(&folder_list);
    let index = finalize_songs_index(
        songs_dir,
        "folder-scan",
        SOURCE_FOLDER_SCAN,
        live_fp,
        None,
        records,
        String::new(),
    );
    (index, true)
}

fn db_fp_matches(a: &OsuDbFingerprint, b: &OsuDbFingerprint) -> bool {
    a.stamp == b.stamp && clean_path_for_compare(&a.path) == clean_path_for_compare(&b.path)
}

fn has_extra_diffs(local_rec: &FolderRecord, db_rec: &FolderRecord) -> bool {
    let db_files: HashSet<String> = db_rec
        .diffs
        .iter()
        .map(|d| d.filename.to_lowercase())
        .collect();
    local_rec
        .diffs
        .iter()
        .any(|d| !db_files.contains(&d.filename.to_lowercase()))
}

fn reconcile_cached_records(
    cached_records: &[FolderRecord],
    subfolders: &HashMap<String, SubfolderInfo>,
) -> (Vec<FolderRecord>, bool) {
    let mut kept_keys = HashSet::with_capacity(cached_records.len().min(subfolders.len()));
    let mut kept = Vec::with_capacity(cached_records.len().min(subfolders.len()));
    let mut deleted_any = false;
    let mut to_scan = Vec::new();
    let mut rescanned_from: HashMap<String, &FolderRecord> = HashMap::new();

    for rec in cached_records {
        let key = rec.folder.to_lowercase();
        let Some(live) = subfolders.get(&key) else {
            deleted_any = true;
            continue;
        };
        if rec.folder_mtime == live.mtime {
            kept_keys.insert(key);
            kept.push(rec.clone());
        } else {
            rescanned_from.insert(key.clone(), rec);
            kept_keys.insert(key);
            to_scan.push(live.clone());
        }
    }

    for (key, live) in subfolders {
        if !kept_keys.contains(key) {
            to_scan.push(live.clone());
        }
    }

    let changed = deleted_any || !to_scan.is_empty();
    if !to_scan.is_empty() {
        // `.osu` headers carry no osu!.db data: rescans keep the cached ranked flag and stats.
        kept.extend(scan_folders_parallel(&to_scan).into_iter().map(|mut rec| {
            if let Some(prev) = rescanned_from.get(&rec.folder.to_lowercase()) {
                carry_db_stats(prev, &mut rec);
            }
            rec
        }));
    }
    (kept, changed)
}

fn finalize_songs_index(
    songs_dir: &Path,
    source: &'static str,
    source_kind: u8,
    fingerprint: SongsFingerprint,
    persisted_osu_db: Option<OsuDbFingerprint>,
    records: Vec<FolderRecord>,
    player_name: String,
) -> SongsIndex {
    let mut empty_folders = HashMap::new();
    let mut mapsets = Vec::with_capacity(records.len());
    let mut total_diffs = 0usize;

    for record in records {
        if record.diffs.is_empty() {
            empty_folders.insert(
                record.folder.to_lowercase(),
                (record.folder, record.folder_mtime),
            );
            continue;
        }
        let indexed = IndexedMapset::from_record(record, songs_dir);
        total_diffs += indexed.entry.diffs.len();
        mapsets.push(indexed);
    }

    mapsets.sort_by_cached_key(|m| {
        (
            m.entry.artist.to_lowercase(),
            m.entry.title.to_lowercase(),
            m.entry.folder.to_lowercase(),
        )
    });

    SongsIndex {
        songs_dir: songs_dir.to_path_buf(),
        source,
        source_kind,
        total_diffs,
        fingerprint,
        persisted_osu_db,
        mapsets,
        empty_folders,
        player_name,
    }
}

/// Discovers `osu!.db` beside `songs_dir` (or canonical parent) or via `BeatmapDirectory`
/// inside standard osu!stable install folders.
pub fn discover_osu_db(songs_dir: &Path) -> Option<PathBuf> {
    if let Some(parent_db) = songs_dir.parent().map(|p| p.join("osu!.db"))
        && parent_db.is_file()
    {
        return Some(parent_db);
    }
    if let Ok(canon) = fs::canonicalize(songs_dir)
        && let Some(canon_db) = canon.parent().map(|p| p.join("osu!.db"))
        && canon_db.is_file()
    {
        return Some(canon_db);
    }
    discover_osu_db_with_candidates(songs_dir, &default_osu_roots())
}

/// Checks `osu_roots` for an `osu!.db` whose `osu!.*.cfg` `BeatmapDirectory` resolves to
/// `songs_dir`.
pub fn discover_osu_db_with_candidates(
    songs_dir: &Path,
    osu_roots: &[PathBuf],
) -> Option<PathBuf> {
    if let Some(parent_db) = songs_dir.parent().map(|p| p.join("osu!.db"))
        && parent_db.is_file()
    {
        return Some(parent_db);
    }
    let songs_norm = clean_path_for_compare(songs_dir);
    for root in osu_roots {
        let db_path = root.join("osu!.db");
        if !db_path.is_file() {
            continue;
        }
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !(name == "osu!.cfg" || (name.starts_with("osu!.") && name.ends_with(".cfg"))) {
                continue;
            }
            let Ok(bytes) = fs::read(entry.path()) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            if let Some(beatmap_dir) = parse_beatmap_directory_from_cfg(&text, root)
                && clean_path_for_compare(&beatmap_dir) == songs_norm
            {
                return Some(db_path);
            }
        }
    }
    None
}

fn default_osu_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join("osu!"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        roots.push(
            home.join("Library")
                .join("Application Support")
                .join("osu!"),
        );
        roots.push(home.join(".local").join("share").join("osu-wine").join("osu!"));
        roots.push(home.join(".local").join("share").join("osu!"));
    }
    roots
}

fn parse_beatmap_directory_from_cfg(text: &str, osu_root: &Path) -> Option<PathBuf> {
    for raw_line in text.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("BeatmapDirectory") {
            continue;
        }
        let mut val = value.trim();
        if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            val = val[1..val.len() - 1].trim();
        }
        val = val.trim_end_matches(['/', '\\']);
        if val.is_empty() {
            return None;
        }
        let p = Path::new(val);
        return Some(if p.is_relative() {
            osu_root.join(p)
        } else {
            p.to_path_buf()
        });
    }
    None
}

fn clean_path_for_compare(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| lexical_normalize(path));
    let raw = resolved.to_string_lossy();
    let stripped = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(drive) = raw.strip_prefix(r"\\?\") {
        drive.to_string()
    } else {
        raw.into_owned()
    };
    let unified = stripped.replace('\\', "/");
    let trimmed = unified.trim_end_matches('/');
    if cfg!(any(windows, target_os = "macos")) {
        trimmed.to_lowercase()
    } else {
        trimmed.to_string()
    }
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp);
                }
            }
            _ => out.push(comp),
        }
    }
    out
}

/// Reads a file, retrying briefly on sharing/lock violations (e.g. while osu!stable saves).
pub fn read_file_with_share_retry(path: &Path) -> io::Result<Vec<u8>> {
    const WAITS: [Duration; 2] = [Duration::from_millis(50), Duration::from_millis(100)];
    let mut attempt = 0usize;
    loop {
        match fs::read(path) {
            Ok(bytes) => return Ok(bytes),
            Err(err) if attempt < WAITS.len() && is_share_or_lock_error(&err) => {
                std::thread::sleep(WAITS[attempt]);
                attempt += 1;
            }
            Err(err) => return Err(err),
        }
    }
}

fn is_share_or_lock_error(err: &io::Error) -> bool {
    if err.kind() == ErrorKind::PermissionDenied {
        return true;
    }
    #[cfg(windows)]
    if matches!(err.raw_os_error(), Some(32 | 33)) {
        return true;
    }
    false
}

/// Converts `SystemTime` into a monotonically ordered `(secs, nanos)` tuple (including pre-1970).
pub fn system_time_stamp(t: SystemTime) -> (i64, u32) {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => (
            i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
            d.subsec_nanos(),
        ),
        Err(err) => {
            let d = err.duration();
            let secs = i64::try_from(d.as_secs()).unwrap_or(i64::MAX);
            if d.subsec_nanos() == 0 {
                (-secs, 0)
            } else {
                (-secs.saturating_add(1), 1_000_000_000 - d.subsec_nanos())
            }
        }
    }
}

fn folder_mtime(path: &Path) -> (i64, u32) {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .map(system_time_stamp)
        .unwrap_or((0, 0))
}

/// osu!stable's `collection.db` beside the osu!.db that `songs_dir` uses, with its size and
/// mtime so a caller can re-read it only when it changes.
pub fn collection_db_stamp(songs_dir: &Path) -> Option<OsuDbFingerprint> {
    let db = discover_osu_db(songs_dir)?;
    stat_osu_db(&db.with_file_name("collection.db"))
}

/// Reads and parses `collection.db`; a missing or damaged file gives no collections.
pub fn read_collection_db(path: &Path) -> Vec<crate::songs_filter::Collection> {
    read_file_with_share_retry(path)
        .ok()
        .and_then(|bytes| parse_collection_db(&bytes).ok())
        .unwrap_or_default()
}

fn stat_osu_db(path: &Path) -> Option<OsuDbFingerprint> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let (mtime_secs, mtime_nanos) = meta.modified().map(system_time_stamp).unwrap_or((0, 0));
    Some(OsuDbFingerprint {
        path: path.to_path_buf(),
        stamp: FileStamp {
            len: meta.len(),
            mtime_secs,
            mtime_nanos,
        },
    })
}

fn is_safe_folder_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0'])
}

fn is_safe_osu_filename(name: &str) -> bool {
    is_safe_folder_name(name)
        && Path::new(name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("osu"))
}

#[derive(Debug, Clone)]
struct SubfolderInfo {
    path: PathBuf,
    name: String,
    mtime: (i64, u32),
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

/// Parse osu!'s binary `osu!.db` beatmap table (v20140609 through v2025+) and
/// resolve difficulty paths against `songs_dir`, skipping missing folders.
pub fn parse_osu_db(bytes: &[u8], songs_dir: &Path) -> Result<Vec<SongMapsetEntry>, String> {
    let subfolders = list_subfolders(songs_dir);
    let (_, records) = parse_osu_db_records(bytes, &subfolders)?;
    Ok(records_to_entries(records.into_values().collect(), songs_dir))
}

/// Fast in-memory `osu!.db` parse given a pre-supplied `(folder_name, mtime)` list,
/// avoiding filesystem directory creation in large benchmarks and unit tests.
pub fn parse_osu_db_with_folders(
    bytes: &[u8],
    songs_dir: &Path,
    folders: &[(String, (i64, u32))],
) -> Result<Vec<SongMapsetEntry>, String> {
    let mut subfolders = HashMap::with_capacity(folders.len());
    for (name, mtime) in folders {
        if is_safe_folder_name(name) {
            subfolders.insert(
                name.to_lowercase(),
                SubfolderInfo {
                    path: songs_dir.join(name),
                    name: name.clone(),
                    mtime: *mtime,
                },
            );
        }
    }
    let (_, records) = parse_osu_db_records(bytes, &subfolders)?;
    Ok(records_to_entries(records.into_values().collect(), songs_dir))
}

fn records_to_entries(records: Vec<FolderRecord>, songs_dir: &Path) -> Vec<SongMapsetEntry> {
    let mut mapsets: Vec<SongMapsetEntry> = records
        .into_iter()
        .filter(|r| !r.diffs.is_empty())
        .map(|r| IndexedMapset::from_record(r, songs_dir).entry)
        .collect();
    mapsets.sort_by_cached_key(|m| {
        (
            m.artist.to_lowercase(),
            m.title.to_lowercase(),
            m.folder.to_lowercase(),
        )
    });
    mapsets
}

/// osu!.db's beatmaps grouped by lowercase folder name, plus the player name in its header.
fn parse_osu_db_records(
    bytes: &[u8],
    existing_folders: &HashMap<String, SubfolderInfo>,
) -> Result<(String, HashMap<String, FolderRecord>), String> {
    let mut reader = DbReader::new(bytes);
    let version = reader.read_i32()?;
    let _folder_count = reader.read_i32()?;
    let _account_unlocked = reader.read_u8()?;
    let _unlock_date = reader.read_i64()?;
    let player_name = reader.read_osu_string()?;
    let beatmap_count = reader.read_i32()?;
    if beatmap_count < 0 {
        return Err("Negative beatmap count in osu!.db".into());
    }
    if (beatmap_count as usize) > bytes.len() / MIN_OSU_DB_ENTRY_BYTES {
        return Err("Unexpected end of osu!.db".into());
    }

    let cap = (beatmap_count as usize)
        .min(bytes.len() / 64)
        .min(existing_folders.len());
    let mut groups: HashMap<String, FolderRecord> = HashMap::with_capacity(cap);
    let mut seen_diffs: HashMap<String, HashSet<String>> = HashMap::with_capacity(cap);
    let mut red_lines: Vec<(f64, f64)> = Vec::new();

    for _ in 0..beatmap_count {
        if version < 20191106 {
            let _entry_size = reader.read_i32()?;
        }

        let artist = reader.read_osu_string()?;
        let artist_unicode = reader.read_osu_string()?;
        let title = reader.read_osu_string()?;
        let title_unicode = reader.read_osu_string()?;
        let creator = reader.read_osu_string()?;
        let diff_version = reader.read_osu_string()?;
        reader.skip_osu_string()?; // audio_filename
        let md5 = reader.read_osu_string()?;
        let osu_filename = reader.read_osu_string()?;

        let ranked_status = reader.read_u8()?;
        // hit circle(2) + slider(2) + spinner(2)
        reader.skip(6)?;
        let last_modified = reader.read_i64()?;
        let [ar, cs, hp, od] = if version < 20140609 {
            let b = reader.read_slice(4)?;
            [f32::from(b[0]), f32::from(b[1]), f32::from(b[2]), f32::from(b[3])]
        } else {
            [reader.read_f32()?, reader.read_f32()?, reader.read_f32()?, reader.read_f32()?]
        };
        // slider_velocity (f64)
        reader.skip(8)?;

        let mut stars = [0f64; 4];
        if version >= 20140609 {
            // 4 star-rating Int-Double / Int-Float dictionaries (osu, taiko, catch, mania).
            for slot in &mut stars {
                *slot = reader.read_nomod_star_rating()?;
            }
        }

        let _drain_secs = reader.read_i32()?;
        let total_ms = reader.read_i32()?.max(0);
        let _preview = reader.read_i32()?;
        // timing points: count * (beat length f64 + offset f64 + uninherited u8)
        let timing_count = reader.read_i32()?;
        if timing_count < 0 {
            return Err("Negative timing point count in osu!.db".into());
        }
        if (timing_count as usize).saturating_mul(17) > reader.remaining() {
            return Err("Unexpected end of osu!.db".into());
        }
        red_lines.clear();
        for _ in 0..timing_count {
            let beat_length = reader.read_f64()?;
            let offset = reader.read_f64()?;
            // osu!.db keeps red lines only (flag 1); skip anything else defensively.
            if reader.read_u8()? != 0 && beat_length > 0.0 {
                red_lines.push((beat_length, offset));
            }
        }

        let beatmap_id = reader.read_i32()?;
        let set_id = reader.read_i32()?;
        let _thread_id = reader.read_i32()?;
        let g = reader.read_slice(4)?;
        let grades = [g[0], g[1], g[2], g[3]];
        // local_offset(2) + stack_leniency(4)
        reader.skip(6)?;
        let mode = reader.read_u8()?;

        let source = reader.read_osu_string()?;
        let tags = reader.read_osu_string()?;
        // online_offset(2)
        reader.skip(2)?;
        reader.skip_osu_string()?; // title_font
        let unplayed = reader.read_u8()? != 0;
        let last_played = reader.read_i64()?;
        let _is_osz2 = reader.read_u8()?;
        let folder_name = reader.read_osu_string()?;
        // last_checked(8) + ignore_sound(1) + ignore_skin(1) + disable_storyboard(1)
        // + disable_video(1) + visual_override(1)
        reader.skip(13)?;
        if version < 20140609 {
            reader.skip(2)?;
        }
        // last_modified_int(4) + mania_scroll_speed(1)
        reader.skip(5)?;

        let folder_trimmed = folder_name.trim();
        let file_trimmed = osu_filename.trim();
        if !is_safe_folder_name(folder_trimmed) || !is_safe_osu_filename(file_trimmed) {
            continue;
        }
        let folder_key = folder_trimmed.to_lowercase();
        let Some(actual_folder) = existing_folders.get(&folder_key) else {
            continue;
        };

        let file_key = file_trimmed.to_lowercase();
        let diff_set = seen_diffs.entry(folder_key.clone()).or_default();
        if !diff_set.insert(file_key) {
            continue;
        }

        let entry = groups.entry(folder_key).or_insert_with(|| FolderRecord {
            folder: actual_folder.name.clone(),
            folder_mtime: actual_folder.mtime,
            from_osu_db: true,
            set_id,
            ..FolderRecord::default()
        });
        // A set counts as ranked when any of its osu!.db diffs is Ranked (4) or Approved (5).
        entry.ranked |= matches!(ranked_status, 4 | 5);
        if entry.set_id <= 0 && set_id > 0 {
            entry.set_id = set_id;
        }
        for (field, value) in [
            (&mut entry.artist, artist),
            (&mut entry.title, title),
            (&mut entry.creator, creator),
            (&mut entry.tags, tags),
            (&mut entry.artist_unicode, artist_unicode),
            (&mut entry.title_unicode, title_unicode),
            (&mut entry.source, source),
        ] {
            if field.is_empty() && !value.is_empty() {
                *field = value;
            }
        }
        entry.diffs.push(CachedDiff {
            version: if diff_version.is_empty() {
                Path::new(file_trimmed)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| file_trimmed.to_string())
            } else {
                diff_version
            },
            filename: file_trimmed.to_string(),
            mode,
            stats: DiffStats {
                md5,
                beatmap_id,
                status: status_from_stable(ranked_status),
                stars,
                ar,
                cs,
                hp,
                od,
                length_ms: f64::from(total_ms),
                bpm: if red_lines.is_empty() {
                    0.0
                } else {
                    most_common_bpm(&red_lines, f64::from(total_ms))
                },
                last_played_ms: if unplayed { None } else { ticks_to_unix_ms(last_played) },
                added_ms: ticks_to_unix_ms(last_modified).unwrap_or(0),
                grades,
            },
        });
    }

    Ok((player_name, groups))
}

/// Fast header-only directory scan of `songs_dir`, reading only `[General]` and
/// `[Metadata]` of each `.osu` file in bounded parallel workers and stopping before `[HitObjects]`.
pub fn scan_songs_folder_fallback(songs_dir: &Path) -> Vec<SongMapsetEntry> {
    let folders: Vec<SubfolderInfo> = list_subfolders(songs_dir).into_values().collect();
    let records = scan_folders_parallel(&folders);
    records_to_entries(records, songs_dir)
}

fn scan_folders_parallel(folders: &[SubfolderInfo]) -> Vec<FolderRecord> {
    if folders.is_empty() {
        return Vec::new();
    }
    if folders.len() <= PARALLEL_THRESHOLD {
        let mut buf = Vec::with_capacity(512);
        return folders
            .iter()
            .map(|f| scan_single_folder_with_buf(f, &mut buf))
            .collect();
    }

    let worker_count = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, MAX_SCAN_WORKERS))
        .unwrap_or(4)
        .min(folders.len().max(1));

    let next_idx = AtomicUsize::new(0);
    let mut buckets: Vec<Vec<(usize, FolderRecord)>> = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            handles.push(scope.spawn(|| {
                let mut buf = Vec::with_capacity(512);
                let mut local = Vec::new();
                loop {
                    let i = next_idx.fetch_add(1, Ordering::Relaxed);
                    if i >= folders.len() {
                        break;
                    }
                    local.push((i, scan_single_folder_with_buf(&folders[i], &mut buf)));
                }
                local
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_default())
            .collect()
    });

    let mut ordered: Vec<(usize, FolderRecord)> = Vec::with_capacity(folders.len());
    for bucket in &mut buckets {
        ordered.append(bucket);
    }
    ordered.sort_by_key(|(idx, _)| *idx);
    ordered.into_iter().map(|(_, rec)| rec).collect()
}

fn scan_single_folder(folder: &SubfolderInfo) -> FolderRecord {
    let mut buf = Vec::with_capacity(512);
    scan_single_folder_with_buf(folder, &mut buf)
}

fn scan_single_folder_with_buf(folder: &SubfolderInfo, line_buf: &mut Vec<u8>) -> FolderRecord {
    let mut rec = FolderRecord {
        folder: folder.name.clone(),
        folder_mtime: folder.mtime,
        set_id: -1,
        ..FolderRecord::default()
    };
    let Ok(files) = fs::read_dir(&folder.path) else {
        return rec;
    };

    for file_entry in files.flatten() {
        let filename = file_entry.file_name().to_string_lossy().into_owned();
        if !is_safe_osu_filename(&filename) {
            continue;
        }
        let file_path = file_entry.path();
        let Some(header) = read_osu_header_with_buf(&file_path, line_buf) else {
            continue;
        };
        if rec.set_id <= 0 && header.set_id > 0 {
            rec.set_id = header.set_id;
        }
        for (field, value) in [
            (&mut rec.artist, header.artist),
            (&mut rec.title, header.title),
            (&mut rec.creator, header.creator),
            (&mut rec.tags, header.tags),
            (&mut rec.artist_unicode, header.artist_unicode),
            (&mut rec.title_unicode, header.title_unicode),
            (&mut rec.source, header.source),
        ] {
            if field.is_empty() && !value.is_empty() {
                *field = value;
            }
        }

        let version = if header.version.is_empty() {
            Path::new(&filename)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| filename.clone())
        } else {
            header.version
        };
        rec.diffs.push(CachedDiff {
            version,
            filename,
            mode: header.mode,
            stats: DiffStats::default(),
        });
    }
    rec
}

struct OsuHeader {
    artist: String,
    artist_unicode: String,
    title: String,
    title_unicode: String,
    creator: String,
    version: String,
    tags: String,
    source: String,
    set_id: i32,
    mode: u8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HeaderSection {
    None,
    General,
    Metadata,
    Other,
}

fn read_osu_header_with_buf(path: &Path, line_buf: &mut Vec<u8>) -> Option<OsuHeader> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::with_capacity(4096, file);
    let mut section = HeaderSection::None;
    let mut saw_general = false;
    let mut saw_metadata = false;
    let mut total_bytes = 0usize;
    let mut header = OsuHeader {
        artist: String::new(),
        artist_unicode: String::new(),
        title: String::new(),
        title_unicode: String::new(),
        creator: String::new(),
        version: String::new(),
        tags: String::new(),
        source: String::new(),
        set_id: -1,
        mode: 0,
    };

    for _ in 0..HEADER_MAX_LINES {
        if total_bytes >= HEADER_MAX_BYTES {
            break;
        }
        line_buf.clear();
        let n = reader.read_until(b'\n', line_buf).ok()?;
        if n == 0 {
            break;
        }
        total_bytes += n;
        let line = String::from_utf8_lossy(line_buf);
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if trimmed == "[HitObjects]" || trimmed == "[TimingPoints]" {
                break;
            }
            if saw_general && saw_metadata {
                break;
            }
            section = match trimmed {
                "[General]" => {
                    saw_general = true;
                    HeaderSection::General
                }
                "[Metadata]" => {
                    saw_metadata = true;
                    HeaderSection::Metadata
                }
                _ => HeaderSection::Other,
            };
            continue;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match section {
            HeaderSection::General if key == "Mode" => {
                if let Ok(m) = value.parse::<u8>() {
                    header.mode = m;
                }
            }
            HeaderSection::Metadata => match key {
                "Artist" => header.artist = value.to_string(),
                "ArtistUnicode" => header.artist_unicode = value.to_string(),
                "Title" => header.title = value.to_string(),
                "TitleUnicode" => header.title_unicode = value.to_string(),
                "Creator" => header.creator = value.to_string(),
                "Version" => header.version = value.to_string(),
                "Tags" => header.tags = value.to_string(),
                "Source" => header.source = value.to_string(),
                "BeatmapSetID" => {
                    if let Ok(id) = value.parse::<i32>() {
                        header.set_id = id;
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    Some(header)
}

fn cache_file_path(cache_root: &Path, songs_dir: &Path) -> PathBuf {
    let norm = clean_path_for_compare(songs_dir);
    let digest = sha256_hex(norm.as_bytes());
    cache_root
        .join("songs-index")
        .join(format!("{}.sidx", &digest[..16]))
}

struct LoadedCache {
    source_kind: u8,
    osu_db: Option<OsuDbFingerprint>,
    records: Vec<FolderRecord>,
    player_name: String,
    version: u32,
}

fn encode_cache_bytes(index: &SongsIndex) -> Vec<u8> {
    let total_records = index.mapsets.len() + index.empty_folders.len();
    let mut out = Vec::with_capacity(256 + total_records * 128 + index.total_diffs * 48);
    out.extend_from_slice(CACHE_MAGIC);
    out.extend_from_slice(&CACHE_VERSION.to_le_bytes());
    write_cache_string(&mut out, &clean_path_for_compare(&index.songs_dir));
    out.push(index.source_kind);
    match &index.persisted_osu_db {
        Some(db) => {
            out.push(1);
            write_cache_string(&mut out, &db.path.to_string_lossy());
            out.extend_from_slice(&db.stamp.len.to_le_bytes());
            out.extend_from_slice(&db.stamp.mtime_secs.to_le_bytes());
            out.extend_from_slice(&db.stamp.mtime_nanos.to_le_bytes());
        }
        None => out.push(0),
    }
    out.extend_from_slice(&index.fingerprint.songs_dir_mtime.0.to_le_bytes());
    out.extend_from_slice(&index.fingerprint.songs_dir_mtime.1.to_le_bytes());
    write_cache_string(&mut out, &index.player_name);
    out.extend_from_slice(&(total_records as u32).to_le_bytes());

    for mapset in &index.mapsets {
        let rec = mapset.to_record();
        write_cache_record(&mut out, &rec);
    }
    for (folder, mtime) in index.empty_folders.values() {
        let empty_rec = FolderRecord {
            folder: folder.clone(),
            folder_mtime: *mtime,
            set_id: -1,
            ..FolderRecord::default()
        };
        write_cache_record(&mut out, &empty_rec);
    }
    out
}

fn write_cache_record(out: &mut Vec<u8>, rec: &FolderRecord) {
    write_cache_string(out, &rec.folder);
    out.extend_from_slice(&rec.folder_mtime.0.to_le_bytes());
    out.extend_from_slice(&rec.folder_mtime.1.to_le_bytes());
    out.push(u8::from(rec.from_osu_db));
    out.push(u8::from(rec.ranked));
    out.extend_from_slice(&rec.set_id.to_le_bytes());
    write_cache_string(out, &rec.artist);
    write_cache_string(out, &rec.title);
    write_cache_string(out, &rec.creator);
    write_cache_string(out, &rec.tags);
    write_cache_string(out, &rec.artist_unicode);
    write_cache_string(out, &rec.title_unicode);
    write_cache_string(out, &rec.source);
    out.extend_from_slice(&(rec.diffs.len() as u32).to_le_bytes());
    for diff in &rec.diffs {
        write_cache_string(out, &diff.version);
        write_cache_string(out, &diff.filename);
        out.push(diff.mode);
        let st = &diff.stats;
        write_cache_string(out, &st.md5);
        out.extend_from_slice(&st.beatmap_id.to_le_bytes());
        out.extend_from_slice(&st.status.to_le_bytes());
        for v in st.stars {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [st.ar, st.cs, st.hp, st.od] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&st.length_ms.to_le_bytes());
        out.extend_from_slice(&st.bpm.to_le_bytes());
        out.extend_from_slice(&st.last_played_ms.unwrap_or(i64::MIN).to_le_bytes());
        out.extend_from_slice(&st.added_ms.to_le_bytes());
        out.extend_from_slice(&st.grades);
    }
}

fn write_cache_string(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
}

fn load_cache_file(path: &Path, expected_songs_dir: &Path) -> Option<LoadedCache> {
    let bytes = fs::read(path).ok()?;
    decode_cache_bytes(&bytes, expected_songs_dir)
}

fn decode_cache_bytes(bytes: &[u8], expected_songs_dir: &Path) -> Option<LoadedCache> {
    let mut reader = DbReader::new(bytes);
    if reader.read_slice(8).ok()? != CACHE_MAGIC {
        return None;
    }
    // A v2 cache (before osu!.db stats) still decodes, with zero stats, so the one osu!.db
    // parse after the upgrade keeps locally made difficulties osu!.db never scanned.
    let version = reader.read_u32().ok()?;
    if version != CACHE_VERSION && version != 2 {
        return None;
    }
    let v3 = version == CACHE_VERSION;
    let cached_dir = reader.read_cache_string().ok()?;
    if cached_dir != clean_path_for_compare(expected_songs_dir) {
        return None;
    }
    let source_kind = reader.read_u8().ok()?;
    let osu_db = match reader.read_u8().ok()? {
        0 => None,
        1 => {
            let db_path = PathBuf::from(reader.read_cache_string().ok()?);
            let len = reader.read_u64().ok()?;
            let mtime_secs = reader.read_i64().ok()?;
            let mtime_nanos = reader.read_u32().ok()?;
            Some(OsuDbFingerprint {
                path: db_path,
                stamp: FileStamp {
                    len,
                    mtime_secs,
                    mtime_nanos,
                },
            })
        }
        _ => return None,
    };
    let _songs_mtime_secs = reader.read_i64().ok()?;
    let _songs_mtime_nanos = reader.read_u32().ok()?;
    let player_name = if v3 { reader.read_cache_string().ok()? } else { String::new() };
    let entry_count = reader.read_u32().ok()? as usize;
    if entry_count > reader.remaining() / MIN_SIDX_RECORD_BYTES {
        return None;
    }

    let mut records = Vec::with_capacity(entry_count.min(reader.remaining() / MIN_SIDX_RECORD_BYTES));
    for _ in 0..entry_count {
        let folder = reader.read_cache_string().ok()?;
        let folder_mtime = (reader.read_i64().ok()?, reader.read_u32().ok()?);
        let from_osu_db = match reader.read_u8().ok()? {
            0 => false,
            1 => true,
            _ => return None,
        };
        let ranked = match reader.read_u8().ok()? {
            0 => false,
            1 => true,
            _ => return None,
        };
        let set_id = reader.read_i32().ok()?;
        let artist = reader.read_cache_string().ok()?;
        let title = reader.read_cache_string().ok()?;
        let creator = reader.read_cache_string().ok()?;
        let tags = reader.read_cache_string().ok()?;
        let (artist_unicode, title_unicode, source) = if v3 {
            (
                reader.read_cache_string().ok()?,
                reader.read_cache_string().ok()?,
                reader.read_cache_string().ok()?,
            )
        } else {
            let _unicode_terms = reader.read_cache_string().ok()?;
            Default::default()
        };
        let diff_count = reader.read_u32().ok()? as usize;
        let min_diff = if v3 { MIN_SIDX_DIFF_BYTES } else { 9 };
        if diff_count > reader.remaining() / min_diff {
            return None;
        }
        let mut diffs = Vec::with_capacity(diff_count.min(reader.remaining() / min_diff));
        for _ in 0..diff_count {
            let version = reader.read_cache_string().ok()?;
            let filename = reader.read_cache_string().ok()?;
            let mode = reader.read_u8().ok()?;
            let stats = if v3 { read_cache_stats(&mut reader)? } else { DiffStats::default() };
            if is_safe_osu_filename(&filename) {
                diffs.push(CachedDiff {
                    version,
                    filename,
                    mode,
                    stats,
                });
            }
        }
        if is_safe_folder_name(&folder) {
            records.push(FolderRecord {
                folder,
                folder_mtime,
                from_osu_db,
                ranked,
                set_id,
                artist,
                title,
                creator,
                tags,
                artist_unicode,
                title_unicode,
                source,
                diffs,
            });
        }
    }

    Some(LoadedCache {
        source_kind,
        osu_db,
        records,
        player_name,
        version,
    })
}

fn read_cache_stats(reader: &mut DbReader) -> Option<DiffStats> {
    let md5 = reader.read_cache_string().ok()?;
    let beatmap_id = reader.read_i32().ok()?;
    let status = reader.read_u8().ok()? as i8;
    let mut stars = [0f64; 4];
    for v in &mut stars {
        *v = reader.read_f64().ok()?;
    }
    let mut floats = [0f32; 4];
    for v in &mut floats {
        *v = reader.read_f32().ok()?;
    }
    let length_ms = reader.read_f64().ok()?;
    let bpm = reader.read_f64().ok()?;
    let last_played = reader.read_i64().ok()?;
    let added_ms = reader.read_i64().ok()?;
    let g = reader.read_slice(4).ok()?;
    Some(DiffStats {
        md5,
        beatmap_id,
        status,
        stars,
        ar: floats[0],
        cs: floats[1],
        hp: floats[2],
        od: floats[3],
        length_ms,
        bpm,
        last_played_ms: (last_played != i64::MIN).then_some(last_played),
        added_ms,
        grades: [g[0], g[1], g[2], g[3]],
    })
}

struct DbReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> DbReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    fn read_slice(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| "Unexpected end of binary index".to_string())?;
        if end > self.bytes.len() {
            return Err("Unexpected end of binary index".into());
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn skip(&mut self, len: usize) -> Result<(), String> {
        self.read_slice(len).map(|_| ())
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_slice(1)?[0])
    }

    fn read_u32(&mut self) -> Result<u32, String> {
        let b = self.read_slice(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i32(&mut self) -> Result<i32, String> {
        let b = self.read_slice(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_u64(&mut self) -> Result<u64, String> {
        let b = self.read_slice(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn read_i64(&mut self) -> Result<i64, String> {
        let b = self.read_slice(8)?;
        Ok(i64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn read_cache_string(&mut self) -> Result<String, String> {
        let len = self.read_u32()? as usize;
        let slice = self.read_slice(len)?;
        Ok(String::from_utf8_lossy(slice).into_owned())
    }

    fn read_uleb128(&mut self) -> Result<usize, String> {
        let mut result: usize = 0;
        let mut shift = 0u32;
        loop {
            let byte = self.read_u8()?;
            let low = (byte & 0x7f) as usize;
            result |= low
                .checked_shl(shift)
                .ok_or_else(|| "ULEB128 overflow in osu!.db".to_string())?;
            if (byte & 0x80) == 0 {
                return Ok(result);
            }
            shift += 7;
            if shift >= usize::BITS {
                return Err("ULEB128 too large in osu!.db".into());
            }
        }
    }

    fn skip_osu_string(&mut self) -> Result<(), String> {
        match self.read_u8()? {
            0x00 => Ok(()),
            0x0b => {
                let len = self.read_uleb128()?;
                self.skip(len)
            }
            other => Err(format!("Invalid osu!.db string tag: 0x{other:02x}")),
        }
    }

    fn read_osu_string(&mut self) -> Result<String, String> {
        match self.read_u8()? {
            0x00 => Ok(String::new()),
            0x0b => {
                let len = self.read_uleb128()?;
                let slice = self.read_slice(len)?;
                Ok(String::from_utf8_lossy(slice).into_owned())
            }
            other => Err(format!("Invalid osu!.db string tag: 0x{other:02x}")),
        }
    }

    fn read_f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.read_u32()?))
    }

    fn read_f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_bits(self.read_u64()?))
    }

    /// Reads one Int-Double / Int-Float star-rating dictionary and returns its nomod (mods 0)
    /// value, or 0 when it has none. osu!stable stores some converted ratings as negative
    /// numbers; the absolute value is the rating.
    fn read_nomod_star_rating(&mut self) -> Result<f64, String> {
        let count = self.read_i32()?;
        if count < 0 {
            return Err("Negative star-rating pair count in osu!.db".into());
        }
        if (count as usize).saturating_mul(10) > self.remaining() {
            return Err("Unexpected end of osu!.db".into());
        }
        let mut nomod = 0f64;
        for _ in 0..count {
            let key_tag = self.read_u8()?;
            if key_tag != 0x08 {
                return Err(format!("Unexpected star-rating key tag: 0x{key_tag:02x}"));
            }
            let mods = self.read_i32()?;
            let value = match self.read_u8()? {
                // f32 (v20250107+): through its shortest decimal text, so 5.29 stays 5.29
                // instead of widening to 5.2899999 and flooring to 5.28 in `stars=`.
                0x0c => self.read_f32()?.to_string().parse().unwrap_or(0.0),
                0x0d => self.read_f64()?, // f64 (v20140609..v20250106)
                other => {
                    return Err(format!("Unexpected star-rating value tag: 0x{other:02x}"));
                }
            };
            if mods == 0 && value.is_finite() {
                nomod = value.abs();
            }
        }
        Ok(nomod)
    }
}

// ---------------------------------------------------------------------------------------------
// collection.db
// ---------------------------------------------------------------------------------------------

/// Parses osu!stable's `collection.db`: version, count, then per collection a name and its
/// difficulty MD5s.
pub fn parse_collection_db(bytes: &[u8]) -> Result<Vec<crate::songs_filter::Collection>, String> {
    let mut r = DbReader::new(bytes);
    let _version = r.read_i32()?;
    let count = r.read_i32()?;
    if count < 0 || count as usize > bytes.len() {
        return Err("Bad collection count in collection.db".into());
    }
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let name = r.read_osu_string()?;
        let n = r.read_i32()?;
        if n < 0 || n as usize > r.remaining() {
            return Err("Bad beatmap count in collection.db".into());
        }
        let mut md5s = HashSet::with_capacity(n as usize);
        for _ in 0..n {
            md5s.insert(r.read_osu_string()?);
        }
        out.push(crate::songs_filter::Collection { name, md5s });
    }
    Ok(out)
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
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use std::time::Instant;

    fn write_osu_string(out: &mut Vec<u8>, s: &str) {
        if s.is_empty() {
            out.push(0x00);
            return;
        }
        out.push(0x0b);
        let mut len = s.len();
        loop {
            let mut byte = (len & 0x7f) as u8;
            len >>= 7;
            if len != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if len == 0 {
                break;
            }
        }
        out.extend_from_slice(s.as_bytes());
    }

    /// osu!.db fields the older tests leave at their defaults.
    #[derive(Clone)]
    struct Synth {
        stars: [f64; 4],
        diff_values: [f32; 4],
        total_ms: i32,
        red_lines: Vec<(f64, f64)>,
        md5: String,
        beatmap_id: i32,
        grades: [u8; 4],
        source: String,
        last_played_ticks: Option<i64>,
        last_modified_ticks: i64,
    }

    impl Default for Synth {
        fn default() -> Self {
            Self {
                stars: [5.25, 0.0, 0.0, 0.0],
                diff_values: [0.0; 4],
                total_ms: 0,
                red_lines: Vec::new(),
                md5: "deadbeef".into(),
                beatmap_id: 100,
                grades: [9; 4],
                source: "source".into(),
                last_played_ticks: None,
                last_modified_ticks: 0,
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_synthetic_beatmap(
        out: &mut Vec<u8>,
        version: i32,
        artist: &str,
        artist_unicode: &str,
        title: &str,
        title_unicode: &str,
        creator: &str,
        diff: &str,
        osu_file: &str,
        set_id: i32,
        mode: u8,
        tags: &str,
        folder: &str,
        use_f32_stars: bool,
        ranked_status: u8,
    ) {
        push_synth(
            out, version, artist, artist_unicode, title, title_unicode, creator, diff, osu_file,
            set_id, mode, tags, folder, use_f32_stars, ranked_status, &Synth::default(),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn push_synth(
        out: &mut Vec<u8>,
        version: i32,
        artist: &str,
        artist_unicode: &str,
        title: &str,
        title_unicode: &str,
        creator: &str,
        diff: &str,
        osu_file: &str,
        set_id: i32,
        mode: u8,
        tags: &str,
        folder: &str,
        use_f32_stars: bool,
        ranked_status: u8,
        x: &Synth,
    ) {
        if version < 20191106 {
            out.extend_from_slice(&0i32.to_le_bytes());
        }
        write_osu_string(out, artist);
        write_osu_string(out, artist_unicode);
        write_osu_string(out, title);
        write_osu_string(out, title_unicode);
        write_osu_string(out, creator);
        write_osu_string(out, diff);
        write_osu_string(out, "audio.mp3");
        write_osu_string(out, &x.md5);
        write_osu_string(out, osu_file);
        out.push(ranked_status);
        out.extend_from_slice(&[0u8; 6]); // circle/slider/spinner counts
        out.extend_from_slice(&x.last_modified_ticks.to_le_bytes());
        if version < 20140609 {
            for v in x.diff_values {
                out.push(v as u8);
            }
        } else {
            for v in x.diff_values {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out.extend_from_slice(&1.4f64.to_le_bytes()); // slider velocity
        if version >= 20140609 {
            for stars in x.stars {
                if stars == 0.0 {
                    out.extend_from_slice(&0i32.to_le_bytes());
                    continue;
                }
                // A DT entry first, so the reader must pick the nomod one.
                out.extend_from_slice(&2i32.to_le_bytes());
                for (mods, value) in [(64i32, stars * 1.4), (0i32, stars)] {
                    out.push(0x08);
                    out.extend_from_slice(&mods.to_le_bytes());
                    if use_f32_stars {
                        out.push(0x0c);
                        out.extend_from_slice(&(value as f32).to_le_bytes());
                    } else {
                        out.push(0x0d);
                        out.extend_from_slice(&value.to_le_bytes());
                    }
                }
            }
        }
        out.extend_from_slice(&0i32.to_le_bytes()); // drain
        out.extend_from_slice(&x.total_ms.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes()); // preview
        out.extend_from_slice(&((x.red_lines.len() + 1) as i32).to_le_bytes());
        for (len, time) in &x.red_lines {
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&time.to_le_bytes());
            out.push(1);
        }
        out.extend_from_slice(&[0u8; 17]); // a zeroed point, which the reader skips
        out.extend_from_slice(&x.beatmap_id.to_le_bytes());
        out.extend_from_slice(&set_id.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes()); // thread_id
        out.extend_from_slice(&x.grades);
        out.extend_from_slice(&[0u8; 6]); // local_offset + stack_leniency
        out.push(mode);
        write_osu_string(out, &x.source);
        write_osu_string(out, tags);
        out.extend_from_slice(&0i16.to_le_bytes());
        write_osu_string(out, "");
        out.push(u8::from(x.last_played_ticks.is_none())); // unplayed
        out.extend_from_slice(&x.last_played_ticks.unwrap_or(0).to_le_bytes());
        out.push(0); // is_osz2
        write_osu_string(out, folder);
        out.extend_from_slice(&[0u8; 13]);
        if version < 20140609 {
            out.extend_from_slice(&0i16.to_le_bytes());
        }
        out.extend_from_slice(&[0u8; 5]);
    }

    fn build_synthetic_db(version: i32, use_f32_stars: bool) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&2i32.to_le_bytes()); // folder_count
        out.push(1); // account_unlocked
        out.extend_from_slice(&0i64.to_le_bytes()); // unlock_date
        write_osu_string(&mut out, "Yoge");
        out.extend_from_slice(&5i32.to_le_bytes()); // beatmap_count

        push_synthetic_beatmap(
            &mut out,
            version,
            "Camellia",
            "かめりあ",
            "Ghost",
            "ゴースト",
            "Monstrata",
            "Expert",
            "Camellia - Ghost (Monstrata) [Expert].osu",
            123456,
            0,
            "edm bass tech",
            "123456 Camellia - Ghost",
            use_f32_stars,
            0,
        );
        // Duplicate filename in same folder should be deduped.
        push_synthetic_beatmap(
            &mut out,
            version,
            "Camellia",
            "かめりあ",
            "Ghost",
            "ゴースト",
            "Monstrata",
            "Expert",
            "Camellia - Ghost (Monstrata) [Expert].osu",
            123456,
            0,
            "edm bass tech",
            "123456 Camellia - Ghost",
            use_f32_stars,
            0,
        );
        push_synthetic_beatmap(
            &mut out,
            version,
            "Camellia",
            "かめりあ",
            "Ghost",
            "ゴースト",
            "Monstrata",
            "Hard",
            "Camellia - Ghost (Monstrata) [Hard].osu",
            123456,
            0,
            "edm bass tech",
            "123456 Camellia - Ghost",
            use_f32_stars,
            0,
        );
        // Path traversal filename must be rejected cleanly.
        push_synthetic_beatmap(
            &mut out,
            version,
            "Camellia",
            "",
            "Ghost",
            "",
            "Monstrata",
            "Evil",
            "../evil.osu",
            123456,
            0,
            "",
            "123456 Camellia - Ghost",
            use_f32_stars,
            0,
        );
        // Entry whose folder does not exist on disk should be skipped cleanly.
        push_synthetic_beatmap(
            &mut out,
            version,
            "Missing",
            "",
            "Deleted Map",
            "",
            "Nobody",
            "Normal",
            "missing.osu",
            999999,
            1,
            "gone",
            "999999 Missing - Deleted Map",
            use_f32_stars,
            0,
        );
        out
    }

    #[test]
    fn parses_synthetic_osu_db_v2021_and_v2025_dedups_and_rejects_traversal() {
        let scratch = Scratch::new("songs-index-db");
        let songs_dir = scratch.path("Songs");
        let existing = songs_dir.join("123456 Camellia - Ghost");
        fs::create_dir_all(&existing).unwrap();

        for (version, f32_stars) in [(20211103, false), (20250107, true)] {
            let db_bytes = build_synthetic_db(version, f32_stars);
            let parsed = parse_osu_db(&db_bytes, &songs_dir).expect("parse synthetic osu!.db");
            assert_eq!(parsed.len(), 1);
            let set = &parsed[0];
            assert_eq!(set.set_id, 123456);
            assert_eq!(set.artist, "Camellia");
            assert_eq!(set.title, "Ghost");
            assert_eq!(set.creator, "Monstrata");
            assert_eq!(set.tags, "edm bass tech");
            assert_eq!(set.diffs.len(), 2);
            assert_eq!(set.diffs[0].version, "Expert");
            assert_eq!(set.diffs[1].version, "Hard");
            assert!(set.diffs[0]
                .path
                .ends_with("Camellia - Ghost (Monstrata) [Expert].osu"));
        }
    }

    #[test]
    fn discovers_osu_db_via_parent_and_beatmap_directory_cfg_and_ignores_unrelated() {
        let scratch = Scratch::new("songs-index-discover");
        let external_songs = scratch.path("DriveD/MySongs");
        fs::create_dir_all(&external_songs).unwrap();

        // Unrelated osu! install pointing elsewhere must be ignored.
        let other_root = scratch.path("OtherOsu");
        let other_songs = scratch.path("OtherOsu/Songs");
        fs::create_dir_all(&other_root).unwrap();
        fs::create_dir_all(&other_songs).unwrap();
        fs::write(other_root.join("osu!.db"), b"other").unwrap();
        fs::write(
            other_root.join("osu!.User.cfg"),
            "BeatmapDirectory = Songs\r\n",
        )
        .unwrap();

        // Matching osu! install pointing to external_songs via quoted BeatmapDirectory with BOM.
        let real_root = scratch.path("AppDataOsu");
        fs::create_dir_all(&real_root).unwrap();
        let real_db = real_root.join("osu!.db");
        fs::write(&real_db, b"real").unwrap();
        fs::write(
            real_root.join("osu!.Yoge.cfg"),
            format!("\u{feff}BeatmapDirectory = \"{}/\"\r\n", external_songs.display()),
        )
        .unwrap();

        let found = discover_osu_db_with_candidates(
            &external_songs,
            &[other_root, real_root.clone()],
        );
        assert_eq!(found.as_deref(), Some(real_db.as_path()));

        // Empty BeatmapDirectory must not falsely match.
        let empty_cfg_root = scratch.path("EmptyCfgOsu");
        fs::create_dir_all(&empty_cfg_root).unwrap();
        fs::write(empty_cfg_root.join("osu!.db"), b"empty").unwrap();
        fs::write(empty_cfg_root.join("osu!.cfg"), "BeatmapDirectory =\n").unwrap();
        assert_eq!(
            discover_osu_db_with_candidates(&external_songs, &[empty_cfg_root]),
            None
        );

        // Parent directory check takes precedence.
        let parent_db = scratch.path("DriveD/osu!.db");
        fs::write(&parent_db, b"parent").unwrap();
        assert_eq!(
            discover_osu_db_with_candidates(&external_songs, &[real_root]),
            Some(parent_db)
        );
    }

    #[test]
    fn header_scanner_handles_section_order_and_non_utf8_legacy_bytes() {
        let scratch = Scratch::new("songs-index-headers");
        let songs_dir = scratch.path("Songs");
        let map_folder = songs_dir.join("42000 xi - Freedom Dive");
        fs::create_dir_all(&map_folder).unwrap();

        // [Difficulty] before [Metadata], [Metadata] before [General], and Shift-JIS/Latin-1 bytes.
        let mut osu_bytes = Vec::new();
        osu_bytes.extend_from_slice(b"osu file format v9\n// comment ");
        osu_bytes.extend_from_slice(&[0x82, 0xa0, 0xff, b'\n']);
        osu_bytes.extend_from_slice(b"[Difficulty]\nHPDrainRate:6\n[Metadata]\n");
        osu_bytes.extend_from_slice("Title:Freedom Dive\nTitleUnicode:フリーダムダイヴ\nArtist:xi\nArtistUnicode:悪\nCreator:Nakagawa-Kanon\nVersion:Four Dimensions\nTags:bms stream\nBeatmapSetID:42000\n".as_bytes());
        osu_bytes.extend_from_slice(b"[General]\nMode: 2\n[HitObjects]\nTitle:Wrong\n");
        fs::write(map_folder.join("xi - Freedom Dive [Four Dimensions].osu"), osu_bytes).unwrap();

        let scanned = scan_songs_folder_fallback(&songs_dir);
        assert_eq!(scanned.len(), 1);
        assert_eq!(scanned[0].title, "Freedom Dive");
        assert_eq!(scanned[0].artist, "xi");
        assert_eq!(scanned[0].set_id, 42000);
        assert_eq!(scanned[0].diffs.len(), 1);
        assert_eq!(scanned[0].diffs[0].mode, 2);

        // Also test parallel path (> PARALLEL_THRESHOLD folders).
        for i in 0..20 {
            let dir = songs_dir.join(format!("10{i:02} Parallel - Map {i}"));
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("p.osu"),
                format!("[General]\nMode: 0\n[Metadata]\nTitle:Map {i}\nArtist:Parallel\nVersion:Normal\nBeatmapSetID:{i}\n"),
            )
            .unwrap();
        }
        let parallel = scan_songs_folder_fallback(&songs_dir);
        assert_eq!(parallel.len(), 21);
    }

    #[test]
    fn fallback_scan_reads_headers_only_and_handles_missing_or_corrupt_db() {
        let scratch = Scratch::new("songs-index-fallback");
        let songs_dir = scratch.path("Songs");
        let map_folder = songs_dir.join("42000 xi - Freedom Dive");
        fs::create_dir_all(&map_folder).unwrap();

        let osu_a = "\
osu file format v14

[General]
AudioFilename: audio.mp3
Mode: 0

[Metadata]
Title:Freedom Dive
Artist:xi
Creator:Nakagawa-Kanon
Version:Four Dimensions
Tags:bms stream classic
BeatmapSetID:42000

[HitObjects]
this should never be parsed as metadata:
Title:WrongTitle
";
        let osu_b = "\
osu file format v14

[General]
Mode: 1

[Metadata]
Title:Freedom Dive
Artist:xi
Creator:Nakagawa-Kanon
Version:Another
Tags:bms stream classic
BeatmapSetID:42000
";
        fs::write(map_folder.join("xi - Freedom Dive [Four Dimensions].osu"), osu_a).unwrap();
        fs::write(map_folder.join("xi - Freedom Dive [Another].osu"), osu_b).unwrap();

        // Write a corrupt osu!.db next to Songs to verify graceful fallback.
        fs::write(scratch.path("osu!.db"), b"not a valid osu db").unwrap();

        let (index, source) = build_songs_index_with_source(&songs_dir);
        assert_eq!(source, "folder-scan");
        assert_eq!(index.len(), 1);
        assert_eq!(index[0].title, "Freedom Dive");
        assert_eq!(index[0].artist, "xi");
        assert_eq!(index[0].creator, "Nakagawa-Kanon");
        assert_eq!(index[0].set_id, 42000);
        assert_eq!(index[0].diffs.len(), 2);
        assert_eq!(index[0].diffs[0].version, "Another");
        assert_eq!(index[0].diffs[0].mode, 1);
        assert_eq!(index[0].diffs[1].version, "Four Dimensions");
        assert_eq!(index[0].diffs[1].mode, 0);
    }

    #[test]
    fn build_songs_index_prefers_osu_db_when_valid() {
        let scratch = Scratch::new("songs-index-prefers-db");
        let songs_dir = scratch.path("Songs");
        fs::create_dir_all(songs_dir.join("123456 Camellia - Ghost")).unwrap();
        fs::write(scratch.path("osu!.db"), build_synthetic_db(20250107, true)).unwrap();

        let (index, source) = build_songs_index_with_source(&songs_dir);
        assert_eq!(source, "osu!.db");
        assert_eq!(index.len(), 1);
        assert_eq!(index[0].artist, "Camellia");
    }

    #[test]
    fn sidx_cache_persists_nested_tracks_empty_folders_recovers_corrupt_and_supports_cjk() {
        let scratch = Scratch::new("songs-index-sidx");
        let songs_dir = scratch.path("Songs");
        let map_dir = songs_dir.join("123456 Camellia - Ghost");
        let empty_dir = songs_dir.join("Failed");
        fs::create_dir_all(&map_dir).unwrap();
        fs::create_dir_all(&empty_dir).unwrap();
        fs::write(
            map_dir.join("Camellia - Ghost [Expert].osu"),
            "[General]\nMode:0\n[Metadata]\nArtist:Camellia\nArtistUnicode:かめりあ\nTitle:Ghost\nTitleUnicode:ゴースト\nCreator:Monstrata\nVersion:Expert\nBeatmapSetID:123456\n",
        )
        .unwrap();

        let nested_cache = scratch.path("nested/app/data");

        // 1. Cold scan creates nested cache_root and persists both mapset and 0-diff `Failed/`.
        let first = load_or_build_songs_index(&songs_dir, &nested_cache, false);
        assert_eq!(first.source, "folder-scan");
        assert_eq!(first.mapsets.len(), 1);
        assert!(first.empty_folders.contains_key("failed"));
        assert!(cache_file_path(&nested_cache, &songs_dir).is_file());
        // Unicode CJK query matches in `SongsIndex::search`.
        assert_eq!(first.search("かめりあ ゴースト", 10, false).len(), 1);

        // 2. Warm load uses `.sidx`, detects added & deleted folders without re-reading unchanged ones.
        let added = songs_dir.join("777 New - Song");
        fs::create_dir_all(&added).unwrap();
        fs::write(
            added.join("New - Song [Hard].osu"),
            "[Metadata]\nArtist:New\nTitle:Song\nVersion:Hard\n",
        )
        .unwrap();
        let warm = load_or_build_songs_index(&songs_dir, &nested_cache, false);
        assert_eq!(warm.source, "cache");
        assert_eq!(warm.mapsets.len(), 2);

        // Removing all `.osu` files inside `777 New - Song` moves it out of `mapsets`.
        std::thread::sleep(Duration::from_millis(30));
        fs::remove_file(added.join("New - Song [Hard].osu")).unwrap();
        let after_del = load_or_build_songs_index(&songs_dir, &nested_cache, false);
        assert_eq!(after_del.source, "cache");
        assert_eq!(after_del.mapsets.len(), 1);

        // 3. Corrupt `.sidx` with absurd counts must not OOM and recovers cleanly.
        let cache_file = cache_file_path(&nested_cache, &songs_dir);
        let mut bad = Vec::new();
        bad.extend_from_slice(CACHE_MAGIC);
        bad.extend_from_slice(&CACHE_VERSION.to_le_bytes());
        write_cache_string(&mut bad, &clean_path_for_compare(&songs_dir));
        bad.push(SOURCE_FOLDER_SCAN);
        bad.push(0); // no db
        bad.extend_from_slice(&0i64.to_le_bytes());
        bad.extend_from_slice(&0u32.to_le_bytes());
        bad.extend_from_slice(&u32::MAX.to_le_bytes()); // huge entry count
        fs::write(&cache_file, bad).unwrap();

        let recovered = load_or_build_songs_index(&songs_dir, &nested_cache, false);
        assert_eq!(recovered.source, "folder-scan");
        assert_eq!(recovered.mapsets.len(), 1);
    }

    #[test]
    fn corrupt_osu_db_rescues_from_sidx_without_repeat_fail_and_refresh_escapes() {
        let scratch = Scratch::new("songs-index-rescue");
        let songs_dir = scratch.path("Songs");
        let map_dir = songs_dir.join("123456 Camellia - Ghost");
        fs::create_dir_all(&map_dir).unwrap();
        fs::write(
            map_dir.join("Camellia - Ghost [Expert].osu"),
            "[Metadata]\nArtist:Camellia\nTitle:Ghost\nVersion:Expert\n",
        )
        .unwrap();

        let cache_root = scratch.path("data");
        // Seed valid `.sidx` while DB is absent.
        let seeded = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert_eq!(seeded.source, "folder-scan");

        // Now add a corrupt `osu!.db` AND add a new `.osu` folder.
        fs::write(scratch.path("osu!.db"), b"corrupt binary payload").unwrap();
        let extra = songs_dir.join("999 Extra - Track");
        fs::create_dir_all(&extra).unwrap();
        fs::write(
            extra.join("Extra.osu"),
            "[Metadata]\nArtist:Extra\nTitle:Track\nVersion:Insane\n",
        )
        .unwrap();

        let rescued = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert_eq!(rescued.source, "cache");
        assert_eq!(rescued.mapsets.len(), 2);
        // C3: live observed fingerprint matches even though `osu!.db` is corrupt, so `is_fresh` is true!
        assert!(rescued.is_fresh());

        // `force_refresh = true` must NOT serve `CacheRescue`; it runs `FullScan` (`"folder-scan"`).
        let refreshed = load_or_build_songs_index(&songs_dir, &cache_root, true);
        assert_eq!(refreshed.source, "folder-scan");
        assert_eq!(refreshed.mapsets.len(), 2);
        assert!(refreshed.is_fresh());
    }

    #[test]
    fn parse_db_preserves_locally_patched_hs_diff_after_osu_db_rewrite() {
        let scratch = Scratch::new("songs-index-m3-preserve");
        let songs_dir = scratch.path("Songs");
        let map_dir = songs_dir.join("123456 Camellia - Ghost");
        fs::create_dir_all(&map_dir).unwrap();
        fs::write(
            map_dir.join("Camellia - Ghost (Monstrata) [Expert].osu"),
            "[Metadata]\nArtist:Camellia\nTitle:Ghost\nCreator:Monstrata\nVersion:Expert\nBeatmapSetID:123456\n",
        )
        .unwrap();
        fs::write(
            map_dir.join("Camellia - Ghost (Monstrata) [Hard].osu"),
            "[Metadata]\nArtist:Camellia\nTitle:Ghost\nCreator:Monstrata\nVersion:Hard\nBeatmapSetID:123456\n",
        )
        .unwrap();
        fs::write(scratch.path("osu!.db"), build_synthetic_db(20250107, true)).unwrap();

        let cache_root = scratch.path("data");
        let mut idx = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert_eq!(idx.source, "osu!.db");
        assert_eq!(idx.mapsets[0].entry.diffs.len(), 2);

        // User creates a [Hitsounds] diff inside `dawsu!` and patches `.sidx` (`from_osu_db = false`).
        fs::write(
            map_dir.join("Camellia - Ghost (Monstrata) [Hitsounds].osu"),
            "[Metadata]\nArtist:Camellia\nTitle:Ghost\nCreator:Monstrata\nVersion:Hitsounds\nBeatmapSetID:123456\n",
        )
        .unwrap();
        assert!(idx.patch_folder(&map_dir));
        assert_eq!(idx.mapsets[0].entry.diffs.len(), 3);
        idx.save_to_cache(&cache_root).unwrap();

        // Out-of-Songs patch must be rejected cleanly.
        let outside = scratch.path("OutsideFolder");
        fs::create_dir_all(&outside).unwrap();
        assert!(!idx.patch_folder(&outside));

        // Simulate osu!stable rewriting `osu!.db` slightly later (newer mtime) without scanning `[Hitsounds]`.
        std::thread::sleep(Duration::from_millis(25));
        let db2 = build_synthetic_db(20250107, true);
        fs::write(scratch.path("osu!.db"), &db2).unwrap();

        let reloaded = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert_eq!(reloaded.source, "osu!.db");
        assert_eq!(reloaded.mapsets[0].entry.diffs.len(), 3);
        assert!(reloaded.mapsets[0]
            .entry
            .diffs
            .iter()
            .any(|d| d.version == "Hitsounds"));
    }

    #[test]
    fn online_only_hides_sets_without_an_online_id_through_sidx_and_rescans() {
        let scratch = Scratch::new("songs-index-online");
        let songs_dir = scratch.path("Songs");
        let osu = |version: &str| format!("[Metadata]\nArtist:A\nTitle:T\nVersion:{version}\n");
        // osu!stable ranked_status per diff: 0 unknown, 2 graveyard/pending, 4 ranked, 5 approved,
        // 7 loved. osu!stable drops a ranked set to 2 once its files change locally, so a set the
        // mapper is editing keeps only its online id. -1 is a set that was never submitted.
        // (folder, online set id, [(difficulty, ranked status)])
        type Set = (&'static str, i32, &'static [(&'static str, u8)]);
        let sets: [Set; 5] = [
            ("1 Ranked - Set", 1, &[("Easy", 2), ("Hard", 4)]),
            ("2 Approved - Set", 2, &[("Hard", 5)]),
            ("3 Loved - Set", 3, &[("Hard", 7)]),
            ("4 Edited - Ranked", 4, &[("Hard", 2)]),
            ("5 Offline - Set", -1, &[("Hard", 0)]),
        ];
        let mut db = Vec::new();
        db.extend_from_slice(&20250107i32.to_le_bytes());
        db.extend_from_slice(&5i32.to_le_bytes()); // folder_count
        db.push(1); // account_unlocked
        db.extend_from_slice(&0i64.to_le_bytes()); // unlock_date
        write_osu_string(&mut db, "Yoge");
        db.extend_from_slice(&6i32.to_le_bytes()); // beatmap_count
        for (folder, set_id, diffs) in sets {
            let dir = songs_dir.join(folder);
            fs::create_dir_all(&dir).unwrap();
            for (diff, status) in diffs {
                let file = format!("{diff}.osu");
                fs::write(dir.join(&file), osu(diff)).unwrap();
                push_synthetic_beatmap(
                    &mut db, 20250107, folder, "", "T", "", "M", diff, &file, set_id, 0, "", folder,
                    true, *status,
                );
            }
        }
        // A folder osu! has no record of and whose .osu names no set id: offline, so it is hidden.
        let local = songs_dir.join("6 Local - Only");
        fs::create_dir_all(&local).unwrap();
        fs::write(local.join("Normal.osu"), osu("Normal")).unwrap();
        fs::write(scratch.path("osu!.db"), &db).unwrap();

        let ranked_sets = ["1 Ranked - Set", "2 Approved - Set"];
        let online_sets = ["1 Ranked - Set", "2 Approved - Set", "3 Loved - Set", "4 Edited - Ranked"];
        let parsed = parse_osu_db(&db, &songs_dir).unwrap();
        let parsed_ranked: Vec<&str> =
            parsed.iter().filter(|e| e.ranked).map(|e| e.folder.as_str()).collect();
        assert_eq!(parsed_ranked, ranked_sets);

        let folders = |sets: Vec<SongMapsetEntry>| -> Vec<String> {
            let mut names: Vec<String> = sets.into_iter().map(|s| s.folder).collect();
            names.sort_unstable();
            names
        };
        let cache_root = scratch.path("data");
        let mut idx = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert_eq!(idx.source, "osu!.db");
        assert_eq!(idx.search("", 50, false).len(), 6);
        assert_eq!(folders(idx.search("", 50, true)), online_sets);
        assert_eq!(folders(idx.search("set", 50, true)), ["1 Ranked - Set", "2 Approved - Set", "3 Loved - Set"]);
        // The filter runs before the limit, so the first page is never empty.
        assert_eq!(folders(idx.search("", 1, true)), ["1 Ranked - Set"]);

        // `.sidx` round-trip keeps the flag; a version 1 cache (no flag) is rejected and rebuilt.
        let bytes = encode_cache_bytes(&idx);
        let decoded = decode_cache_bytes(&bytes, &songs_dir).unwrap();
        let mut cached_ranked: Vec<&str> = decoded
            .records
            .iter()
            .filter(|r| r.ranked)
            .map(|r| r.folder.as_str())
            .collect();
        cached_ranked.sort_unstable();
        assert_eq!(cached_ranked, ranked_sets);
        let mut old = bytes.clone();
        old[8..12].copy_from_slice(&1u32.to_le_bytes());
        assert!(decode_cache_bytes(&old, &songs_dir).is_none());

        // Folder rescans keep the status: patch_folder after adding a Hitsounds diff...
        let ranked_dir = songs_dir.join("1 Ranked - Set");
        fs::write(ranked_dir.join("HS.osu"), osu("Hitsounds")).unwrap();
        assert!(idx.patch_folder(&ranked_dir));
        assert_eq!(folders(idx.search("", 50, true)), online_sets);
        idx.save_to_cache(&cache_root).unwrap();

        // ...a warm `.sidx` load that rescans a changed folder...
        std::thread::sleep(Duration::from_millis(30));
        fs::write(songs_dir.join("2 Approved - Set").join("HS.osu"), osu("Hitsounds")).unwrap();
        let warm = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert_eq!(warm.source, "osu!.db");
        assert_eq!(folders(warm.search("", 50, true)), online_sets);

        // ...and osu!stable rewriting `osu!.db` afterwards.
        std::thread::sleep(Duration::from_millis(30));
        fs::write(scratch.path("osu!.db"), &db).unwrap();
        let reparsed = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert_eq!(reparsed.source, "osu!.db");
        assert_eq!(reparsed.mapsets.len(), 6);
        assert_eq!(folders(reparsed.search("", 50, true)), online_sets);

        // Refresh re-parses osu!.db and rescans the locally patched folders.
        let refreshed = load_or_build_songs_index(&songs_dir, &cache_root, true);
        assert_eq!(refreshed.source, "osu!.db");
        assert_eq!(folders(refreshed.search("", 50, true)), online_sets);
    }

    #[test]
    fn search_leaves_out_a_difficulty_osu_db_lists_whose_file_is_gone() {
        // osu!stable keeps a deleted difficulty in memory and writes it back into osu!.db, so the
        // database can name an .osu file that is no longer in the folder.
        let scratch = Scratch::new("songs-index-ghost-diff");
        let songs_dir = scratch.path("Songs");
        let folder = "1 A - T";
        let dir = songs_dir.join(folder);
        fs::create_dir_all(&dir).unwrap();
        let mut db = Vec::new();
        db.extend_from_slice(&20250107i32.to_le_bytes());
        db.extend_from_slice(&1i32.to_le_bytes()); // folder_count
        db.push(1); // account_unlocked
        db.extend_from_slice(&0i64.to_le_bytes()); // unlock_date
        write_osu_string(&mut db, "Yoge");
        db.extend_from_slice(&2i32.to_le_bytes()); // beatmap_count
        for diff in ["Hard", "Hitsounds"] {
            let file = format!("{diff}.osu");
            fs::write(dir.join(&file), format!("[Metadata]\nArtist:A\nTitle:T\nVersion:{diff}\n")).unwrap();
            push_synthetic_beatmap(&mut db, 20250107, folder, "", "T", "", "M", diff, &file, 1, 0, "", folder, true, 4);
        }
        fs::remove_file(dir.join("Hitsounds.osu")).unwrap();
        // The database is written after the delete, so the folder looks unchanged since.
        std::thread::sleep(Duration::from_millis(30));
        fs::write(scratch.path("osu!.db"), &db).unwrap();
        let idx = load_or_build_songs_index(&songs_dir, &scratch.path("data"), false);
        let opts = crate::songs_filter::SongsFilterOptions::default();
        let found = idx.search_on_disk("", &opts, &[], 50).matches;
        let versions: Vec<&str> = found[0].diffs.iter().map(|d| d.version.as_str()).collect();
        assert_eq!(versions, ["Hard"]);
        // A set whose every difficulty is gone is not offered at all.
        fs::remove_file(dir.join("Hard.osu")).unwrap();
        assert!(idx.search_on_disk("", &opts, &[], 50).matches.is_empty());
    }

    #[test]
    fn pre_1970_timestamps_order_monotonically() {
        let t_earlier = UNIX_EPOCH - Duration::from_millis(1200);
        let t_later = UNIX_EPOCH - Duration::from_millis(200);
        let t_epoch = UNIX_EPOCH;
        let t_after = UNIX_EPOCH + Duration::from_millis(200);
        assert!(system_time_stamp(t_earlier) < system_time_stamp(t_later));
        assert!(system_time_stamp(t_later) < system_time_stamp(t_epoch));
        assert!(system_time_stamp(t_epoch) < system_time_stamp(t_after));
    }

    #[test]
    fn fast_5000_mapset_in_memory_db_parse_sidx_and_search_under_one_second() {
        const MAPSETS: usize = 5_000;
        const DIFFS_PER_SET: usize = 5;

        let mut db = Vec::with_capacity(4 * 1024 * 1024);
        db.extend_from_slice(&20250107i32.to_le_bytes());
        db.extend_from_slice(&(MAPSETS as i32).to_le_bytes());
        db.push(1);
        db.extend_from_slice(&0i64.to_le_bytes());
        write_osu_string(&mut db, "BenchUser");
        db.extend_from_slice(&((MAPSETS * DIFFS_PER_SET) as i32).to_le_bytes());

        let mut folders = Vec::with_capacity(MAPSETS);
        for m in 0..MAPSETS {
            let folder = format!("{m} Artist{m} - SongTitle{m}");
            let artist = format!("Artist{m}");
            let title = format!("SongTitle{m}");
            let creator = format!("Mapper{}", m % 200);
            for d in 0..DIFFS_PER_SET {
                let diff = match d {
                    0 => "Easy",
                    1 => "Normal",
                    2 => "Hard",
                    3 => "Insane",
                    _ => "Expert",
                };
                let file = format!("Artist{m} - SongTitle{m} [{diff}].osu");
                push_synthetic_beatmap(
                    &mut db,
                    20250107,
                    &artist,
                    "",
                    &title,
                    "",
                    &creator,
                    diff,
                    &file,
                    m as i32 + 1,
                    0,
                    "electronic rhythm benchmark",
                    &folder,
                    true,
                    0,
                );
            }
            folders.push((folder, (1_700_000_000i64, m as u32)));
        }

        let songs_dir = PathBuf::from("BenchSongs");
        let start_parse = Instant::now();
        let entries = parse_osu_db_with_folders(&db, &songs_dir, &folders).unwrap();
        let parse_ms = start_parse.elapsed();
        assert_eq!(entries.len(), MAPSETS);

        let records: Vec<FolderRecord> = entries
            .into_iter()
            .map(|e| FolderRecord {
                folder: e.folder,
                folder_mtime: (1_700_000_000, 0),
                from_osu_db: true,
                ranked: e.ranked,
                set_id: e.set_id,
                artist: e.artist,
                title: e.title,
                creator: e.creator,
                tags: e.tags,
                diffs: e
                    .diffs
                    .into_iter()
                    .map(|d| CachedDiff {
                        filename: Path::new(&d.path)
                            .file_name()
                            .unwrap()
                            .to_string_lossy()
                            .into_owned(),
                        version: d.version,
                        mode: d.mode,
                        stats: DiffStats::default(),
                    })
                    .collect(),
                ..FolderRecord::default()
            })
            .collect();

        let idx = finalize_songs_index(
            &songs_dir,
            "osu!.db",
            SOURCE_OSU_DB,
            SongsFingerprint {
                songs_dir: songs_dir.clone(),
                songs_dir_mtime: (1_700_000_000, 0),
                osu_db: None,
            },
            None,
            records,
            String::new(),
        );
        let encoded = encode_cache_bytes(&idx);
        let start_decode = Instant::now();
        let decoded = decode_cache_bytes(&encoded, &songs_dir).unwrap();
        let decode_ms = start_decode.elapsed();
        assert_eq!(decoded.records.len(), MAPSETS);

        let start_search = Instant::now();
        let found = idx.search("Artist4321 Expert", 50, false);
        let search_ms = start_search.elapsed();
        assert_eq!(found.len(), 1);

        assert!(
            parse_ms < Duration::from_millis(1_000),
            "5k parse took {parse_ms:?}"
        );
        assert!(
            decode_ms < Duration::from_millis(500),
            "5k sidx decode took {decode_ms:?}"
        );
        assert!(
            search_ms < Duration::from_millis(50),
            "5k search took {search_ms:?}"
        );
    }

    #[test]
    #[ignore]
    fn songs_index_bench_5000() {
        const MAPSETS: usize = 5_000;
        const DIFFS_PER_SET: usize = 5;

        let scratch = Scratch::new("songs-bench-5000");
        let songs_dir = scratch.path("Songs");
        let cache_root = scratch.path("Cache");
        fs::create_dir_all(&songs_dir).unwrap();

        let mut db = Vec::with_capacity(4 * 1024 * 1024);
        db.extend_from_slice(&20250107i32.to_le_bytes());
        db.extend_from_slice(&(MAPSETS as i32).to_le_bytes());
        db.push(1);
        db.extend_from_slice(&0i64.to_le_bytes());
        write_osu_string(&mut db, "BenchUser");
        db.extend_from_slice(&((MAPSETS * DIFFS_PER_SET) as i32).to_le_bytes());

        for m in 0..MAPSETS {
            let folder = format!("{m} Artist{m} - SongTitle{m}");
            fs::create_dir_all(songs_dir.join(&folder)).unwrap();
            for d in 0..DIFFS_PER_SET {
                let diff = ["Easy", "Normal", "Hard", "Insane", "Expert"][d];
                let file = format!("Artist{m} - SongTitle{m} [{diff}].osu");
                push_synthetic_beatmap(
                    &mut db,
                    20250107,
                    &format!("Artist{m}"),
                    "",
                    &format!("SongTitle{m}"),
                    "",
                    "Mapper",
                    diff,
                    &file,
                    m as i32 + 1,
                    0,
                    "bench",
                    &folder,
                    true,
                    0,
                );
            }
        }
        fs::write(scratch.path("osu!.db"), &db).unwrap();

        let t_cold_db = Instant::now();
        let cold_db = load_or_build_songs_index(&songs_dir, &cache_root, false);
        let cold_db_elapsed = t_cold_db.elapsed();
        assert_eq!(cold_db.source, "osu!.db");
        assert_eq!(cold_db.mapsets.len(), MAPSETS);

        // Warm load with `osu!.db` removed -> tests 5,000-folder `.sidx` + mtime reconciliation.
        fs::remove_file(scratch.path("osu!.db")).unwrap();
        let t_warm_cache = Instant::now();
        let warm_cache = load_or_build_songs_index(&songs_dir, &cache_root, false);
        let warm_cache_elapsed = t_warm_cache.elapsed();
        assert_eq!(warm_cache.source, "cache");
        assert_eq!(warm_cache.mapsets.len(), MAPSETS);

        println!(
            "songs_index_bench_5000: cold_osu_db={cold_db_elapsed:?}, warm_sidx_no_db={warm_cache_elapsed:?}"
        );
        assert!(
            cold_db_elapsed < Duration::from_millis(1_000),
            "cold osu!.db took {cold_db_elapsed:?}"
        );
        assert!(
            warm_cache_elapsed < Duration::from_millis(1_000),
            "warm .sidx without osu!.db took {warm_cache_elapsed:?}"
        );
    }

    #[test]
    fn multi_word_search_matches_artist_title_mapper_diff_tags_and_set_id() {
        let rec = |set_id: i32, artist: &str, title: &str, creator: &str, tags: &str, diff: &str| {
            FolderRecord {
                folder: format!("{set_id} {artist} - {title}"),
                set_id,
                artist: artist.into(),
                title: title.into(),
                creator: creator.into(),
                tags: tags.into(),
                diffs: vec![CachedDiff {
                    version: diff.into(),
                    filename: format!("{diff}.osu"),
                    ..CachedDiff::default()
                }],
                ..FolderRecord::default()
            }
        };
        let idx = finalize_songs_index(
            Path::new("Songs"),
            "osu!.db",
            SOURCE_OSU_DB,
            SongsFingerprint {
                songs_dir: PathBuf::from("Songs"),
                songs_dir_mtime: (0, 0),
                osu_db: None,
            },
            None,
            vec![
                rec(123456, "Camellia", "Ghost", "Monstrata", "edm bass tech", "Expert"),
                rec(42000, "xi", "Freedom Dive", "Nakagawa-Kanon", "bms stream classic", "Four Dimensions"),
            ],
            String::new(),
        );

        assert_eq!(idx.search("", 10, false).len(), 2);
        assert_eq!(idx.search("camellia expert", 10, false).len(), 1);
        assert_eq!(idx.search("monstrata tech", 10, false).len(), 1);
        assert_eq!(idx.search("xi kanon bms", 10, false).len(), 1);
        assert_eq!(idx.search("camellia freedom", 10, false).len(), 0);
        assert_eq!(idx.search("", 1, false).len(), 1);
        // A set ID still finds its set: osu! folder names start with it. A lone number also
        // matches the set ID exactly (lazer); with other words it is plain text.
        assert_eq!(idx.search("42000 dimensions", 10, false).len(), 1);
        assert_eq!(idx.search("123456", 10, false).len(), 1);
        assert_eq!(idx.search("2345", 10, false).len(), 1, "partial ID matches through the folder name");
    }

    fn db_header(out: &mut Vec<u8>, version: i32, count: i32, player: &str) {
        out.extend_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&1i32.to_le_bytes()); // folder_count
        out.push(1); // account_unlocked
        out.extend_from_slice(&0i64.to_le_bytes()); // unlock_date
        write_osu_string(out, player);
        out.extend_from_slice(&count.to_le_bytes());
    }

    fn unix_ms_to_ticks(ms: i64) -> i64 {
        ms * 10_000 + DOTNET_UNIX_EPOCH_TICKS
    }

    fn rich_synth() -> Synth {
        Synth {
            stars: [5.29, 0.0, 0.0, 3.1],
            diff_values: [9.3, 4.0, 6.0, 8.5],
            total_ms: 180_000,
            // 0..60 s at 120 BPM, 60..180 s at 160 BPM.
            red_lines: vec![(500.0, 1_000.0), (375.0, 60_000.0)],
            md5: "0123456789abcdef0123456789abcdef".into(),
            beatmap_id: 77,
            grades: [4, 9, 9, 9],
            source: "Touhou".into(),
            last_played_ticks: Some(unix_ms_to_ticks(1_735_689_600_000)),
            last_modified_ticks: unix_ms_to_ticks(1_700_000_000_000),
        }
    }

    fn records_from(db: &[u8], folders: &[&str]) -> (String, HashMap<String, FolderRecord>) {
        let subfolders = folders
            .iter()
            .map(|f| {
                (f.to_lowercase(), SubfolderInfo {
                    path: PathBuf::from("Songs").join(f),
                    name: f.to_string(),
                    mtime: (1, 0),
                })
            })
            .collect();
        parse_osu_db_records(db, &subfolders).unwrap()
    }

    #[test]
    fn osu_db_per_difficulty_stats_parse_for_f64_f32_and_byte_versions() {
        for (version, f32_stars) in [(20211103, false), (20250107, true), (20140608, false)] {
            let mut db = Vec::new();
            db_header(&mut db, version, 1, "Yoge God");
            push_synth(
                &mut db, version, "A", "", "T", "", "M", "Hard", "Hard.osu", 9, 0, "", "9 A - T",
                f32_stars, 7, &rich_synth(),
            );
            let (player, recs) = records_from(&db, &["9 A - T"]);
            assert_eq!(player, "Yoge God");
            let rec = &recs["9 a - t"];
            assert_eq!(rec.source, "Touhou");
            let st = &rec.diffs[0].stats;
            assert_eq!(st.status, 4, "osu!stable 7 is lazer Loved");
            assert_eq!(st.md5, "0123456789abcdef0123456789abcdef");
            assert_eq!(st.beatmap_id, 77);
            assert_eq!(st.length_ms, 180_000.0);
            assert_eq!(st.bpm, 160.0);
            assert_eq!(st.grades, [4, 9, 9, 9]);
            assert_eq!(st.last_played_ms, Some(1_735_689_600_000));
            assert_eq!(st.added_ms, 1_700_000_000_000);
            if version < 20140609 {
                // Byte AR/CS/HP/OD and no star dictionaries before 2014-06-09.
                assert_eq!([st.ar, st.cs, st.hp, st.od], [9.0, 4.0, 6.0, 8.0]);
                assert_eq!(st.stars, [0.0; 4]);
            } else {
                assert_eq!([st.ar, st.cs, st.hp, st.od], [9.3, 4.0, 6.0, 8.5]);
                // The nomod entry, and an f32 5.29 reads back as 5.29, not 5.2899999.
                assert_eq!(st.stars, [5.29, 0.0, 0.0, 3.1], "version {version}");
            }
        }
    }

    #[test]
    fn most_common_bpm_follows_lazer() {
        // No red line: lazer's default beat length, 60 BPM.
        assert_eq!(most_common_bpm(&[], 0.0), 60.0);
        assert_eq!(most_common_bpm(&[(500.0, 300.0)], 90_000.0), 120.0);
        // The first line counts from 0, so 0..30 s at 120 BPM beats 30..50 s at 150 BPM.
        assert_eq!(most_common_bpm(&[(500.0, 10_000.0), (400.0, 30_000.0)], 50_000.0), 120.0);
        // A line after the last object adds nothing.
        assert_eq!(most_common_bpm(&[(500.0, 0.0), (250.0, 99_000.0)], 60_000.0), 120.0);
        // A tie keeps the first beat length.
        assert_eq!(most_common_bpm(&[(500.0, 0.0), (400.0, 10_000.0)], 20_000.0), 120.0);
    }

    #[test]
    fn sidx_v3_round_trip_keeps_stats_on_the_right_diff_after_the_version_sort() {
        let stats = |stars: f64| DiffStats { stars: [stars, 0.0, 0.0, 0.0], md5: format!("{stars}"), ..DiffStats::default() };
        let rec = FolderRecord {
            folder: "1 A - T".into(),
            from_osu_db: true,
            ranked: true,
            set_id: 1,
            artist: "A".into(),
            title: "T".into(),
            artist_unicode: "えー".into(),
            title_unicode: "てぃー".into(),
            source: "S".into(),
            // Stored Zeta first; the index sorts Alpha first.
            diffs: vec![
                CachedDiff { version: "Zeta".into(), filename: "a.osu".into(), mode: 0, stats: stats(6.5) },
                CachedDiff { version: "Alpha".into(), filename: "b.osu".into(), mode: 3, stats: stats(2.0) },
            ],
            ..FolderRecord::default()
        };
        let fp = SongsFingerprint { songs_dir: PathBuf::from("Songs"), songs_dir_mtime: (0, 0), osu_db: None };
        let idx = finalize_songs_index(Path::new("Songs"), "osu!.db", SOURCE_OSU_DB, fp.clone(), None, vec![rec], "Yoge".into());
        assert_eq!(idx.mapsets[0].entry.diffs[0].version, "Alpha");
        assert_eq!(idx.mapsets[0].diff_stats[0].stars[0], 2.0);
        let decoded = decode_cache_bytes(&encode_cache_bytes(&idx), Path::new("Songs")).unwrap();
        assert_eq!(decoded.version, CACHE_VERSION);
        assert_eq!(decoded.player_name, "Yoge");
        let again = finalize_songs_index(Path::new("Songs"), "cache", SOURCE_OSU_DB, fp, None, decoded.records, decoded.player_name);
        let m = &again.mapsets[0];
        assert_eq!((m.artist_unicode.as_str(), m.title_unicode.as_str(), m.source.as_str()), ("えー", "てぃー", "S"));
        let by_version: Vec<(&str, f64, &str)> = m
            .entry
            .diffs
            .iter()
            .zip(&m.diff_stats)
            .map(|(d, s)| (d.version.as_str(), s.stars[0], s.md5.as_str()))
            .collect();
        assert_eq!(by_version, [("Alpha", 2.0, "2"), ("Zeta", 6.5, "6.5")]);
        assert_eq!(m.diff_stats, idx.mapsets[0].diff_stats);
    }

    /// A v2 `.sidx` (before osu!.db stats), as the previous build wrote it.
    /// (folder, folder mtime, from osu!.db, [(version, file)])
    type V2Record<'a> = (&'a str, (i64, u32), bool, &'a [(&'a str, &'a str)]);

    fn v2_cache(songs_dir: &Path, db_fp: Option<&OsuDbFingerprint>, recs: &[V2Record]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(CACHE_MAGIC);
        out.extend_from_slice(&2u32.to_le_bytes());
        write_cache_string(&mut out, &clean_path_for_compare(songs_dir));
        out.push(if db_fp.is_some() { SOURCE_OSU_DB } else { SOURCE_FOLDER_SCAN });
        out.push(u8::from(db_fp.is_some()));
        if let Some(db_fp) = db_fp {
            write_cache_string(&mut out, &db_fp.path.to_string_lossy());
            out.extend_from_slice(&db_fp.stamp.len.to_le_bytes());
            out.extend_from_slice(&db_fp.stamp.mtime_secs.to_le_bytes());
            out.extend_from_slice(&db_fp.stamp.mtime_nanos.to_le_bytes());
        }
        out.extend_from_slice(&0i64.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(recs.len() as u32).to_le_bytes());
        for (folder, mtime, from_db, diffs) in recs {
            write_cache_string(&mut out, folder);
            out.extend_from_slice(&mtime.0.to_le_bytes());
            out.extend_from_slice(&mtime.1.to_le_bytes());
            out.push(u8::from(*from_db));
            out.push(0); // ranked
            out.extend_from_slice(&1i32.to_le_bytes());
            for s in ["A", "T", "M", "", ""] {
                write_cache_string(&mut out, s);
            }
            out.extend_from_slice(&(diffs.len() as u32).to_le_bytes());
            for (version, file) in *diffs {
                write_cache_string(&mut out, version);
                write_cache_string(&mut out, file);
                out.push(0);
            }
        }
        out
    }

    #[test]
    fn upgrading_from_a_v2_sidx_keeps_local_diffs_and_fills_osu_db_stats() {
        let scratch = Scratch::new("songs-index-v2-upgrade");
        let songs_dir = scratch.path("Songs");
        let folder = "1 A - T";
        let dir = songs_dir.join(folder);
        fs::create_dir_all(&dir).unwrap();
        for v in ["Hard", "Hitsounds"] {
            fs::write(dir.join(format!("{v}.osu")), format!("[Metadata]\nArtist:A\nArtistUnicode:かめりあ\nTitle:T\nVersion:{v}\n")).unwrap();
        }
        // A folder osu!.db does not list, header-scanned by the previous build.
        let unlisted = songs_dir.join("2 B - U");
        fs::create_dir_all(&unlisted).unwrap();
        fs::write(unlisted.join("Easy.osu"), "[Metadata]\nArtist:B\nTitle:U\nTitleUnicode:ゴースト\nVersion:Easy\n").unwrap();
        // osu!.db is written after the [Hitsounds] diff but never scanned it.
        let write_db = |stars: f64| {
            let mut db = Vec::new();
            db_header(&mut db, 20250107, 1, "Yoge");
            let synth = Synth { stars: [stars, 0.0, 0.0, 0.0], ..rich_synth() };
            push_synth(&mut db, 20250107, "A", "", "T", "", "M", "Hard", "Hard.osu", 1, 0, "", folder, true, 4, &synth);
            fs::write(scratch.path("osu!.db"), &db).unwrap();
        };
        std::thread::sleep(Duration::from_millis(30));
        write_db(5.5);
        let db_fp = stat_osu_db(&scratch.path("osu!.db")).unwrap();
        let cache_root = scratch.path("data");
        let cache = cache_file_path(&cache_root, &songs_dir);
        fs::create_dir_all(cache.parent().unwrap()).unwrap();
        let v2 = v2_cache(&songs_dir, Some(&db_fp), &[
            (folder, folder_mtime(&dir), false, &[("Hard", "Hard.osu"), ("Hitsounds", "Hitsounds.osu")]),
            ("2 B - U", folder_mtime(&unlisted), false, &[("Easy", "Easy.osu")]),
        ]);
        fs::write(&cache, v2).unwrap();

        let stars_of = |idx: &SongsIndex| -> Vec<(String, f64)> {
            let m = &idx.mapsets[0];
            m.entry.diffs.iter().zip(&m.diff_stats).map(|(d, s)| (d.version.clone(), s.stars[0])).collect()
        };
        let idx = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert_eq!(idx.source, "osu!.db");
        assert_eq!(stars_of(&idx), [("Hard".to_string(), 5.5), ("Hitsounds".to_string(), 0.0)]);
        assert!(idx.mapsets[0].entry.ranked);
        // A v2 record has no separate Unicode artist/title: it is read again, not reused.
        assert_eq!(idx.search("かめりあ", 10, false).len(), 1);
        assert_eq!(idx.search("ゴースト", 10, false).len(), 1);

        // osu!stable rewrites osu!.db with a new rating: the fresh stats win, the local diff stays.
        std::thread::sleep(Duration::from_millis(30));
        write_db(6.25);
        let idx = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert_eq!(stars_of(&idx), [("Hard".to_string(), 6.25), ("Hitsounds".to_string(), 0.0)]);

        // A rescan after another local diff keeps the stats osu!.db gave.
        let mut idx = idx;
        fs::write(dir.join("Extra.osu"), "[Metadata]\nVersion:Extra\n").unwrap();
        assert!(idx.patch_folder(&dir));
        assert!(stars_of(&idx).contains(&("Hard".to_string(), 6.25)));
        idx.save_to_cache(&cache_root).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        fs::write(dir.join("Extra2.osu"), "[Metadata]\nVersion:Extra2\n").unwrap();
        let warm = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert!(stars_of(&warm).contains(&("Hard".to_string(), 6.25)), "{:?}", stars_of(&warm));
        assert_eq!(warm.mapsets[0].diff_stats.iter().find(|s| s.stars[0] == 6.25).unwrap().last_played_ms, Some(1_735_689_600_000));
    }

    #[test]
    fn a_v2_folder_scan_sidx_is_rescanned_so_unicode_search_survives_the_upgrade() {
        let scratch = Scratch::new("songs-index-v2-folder-scan");
        let songs_dir = scratch.path("Songs");
        let dir = songs_dir.join("1 A - T");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Hard.osu"), "[Metadata]\nArtist:A\nArtistUnicode:かめりあ\nTitle:T\nVersion:Hard\n").unwrap();
        let cache_root = scratch.path("data");
        let cache = cache_file_path(&cache_root, &songs_dir);
        fs::create_dir_all(cache.parent().unwrap()).unwrap();
        fs::write(&cache, v2_cache(&songs_dir, None, &[("1 A - T", folder_mtime(&dir), false, &[("Hard", "Hard.osu")])])).unwrap();

        let idx = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert_eq!(idx.search("かめりあ", 10, false).len(), 1);
        // The rebuilt cache is v3 and warm-loads with the Unicode fields.
        let warm = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert_eq!(warm.source, "cache");
        assert_eq!(warm.search("かめりあ", 10, false).len(), 1);

        // An unreadable osu!.db does not rescue from a v2 cache either: the folders are scanned.
        fs::write(scratch.path("osu!.db"), b"not a valid osu db").unwrap();
        let db_fp = stat_osu_db(&scratch.path("osu!.db")).unwrap();
        fs::write(&cache, v2_cache(&songs_dir, Some(&db_fp), &[("1 A - T", folder_mtime(&dir), true, &[("Hard", "Hard.osu")])])).unwrap();
        let rescued = load_or_build_songs_index(&songs_dir, &cache_root, false);
        assert_eq!(rescued.source, "folder-scan");
        assert_eq!(rescued.search("かめりあ", 10, false).len(), 1);
    }

    /// Read-only check against a real osu!stable install. Never writes the file.
    /// Run: `DAWSU_OSU_DB="F:/osu!/osu!.db" cargo test -p dawsu-application real_osu_db -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_osu_db_stats_look_sane() {
        let Some(path) = std::env::var_os("DAWSU_OSU_DB").map(PathBuf::from) else {
            return;
        };
        let bytes = fs::read(&path).unwrap();
        let songs = path.with_file_name("Songs");
        let t = Instant::now();
        let (player, recs) = parse_osu_db_records(&bytes, &list_subfolders(&songs)).unwrap();
        println!("parse {:?}, player {player:?}, {} sets", t.elapsed(), recs.len());
        let diffs: Vec<&CachedDiff> = recs.values().flat_map(|r| r.diffs.iter()).collect();
        let own = |d: &CachedDiff| d.stats.stars[usize::from(d.mode.min(3))];
        let rated = diffs.iter().filter(|d| own(d) > 0.0).count();
        let mut odd: Vec<f64> = diffs.iter().map(|d| own(d)).filter(|s| !(0.0..20.0).contains(s)).collect();
        odd.sort_by(f64::total_cmp);
        println!("stars outside 0..20: {} e.g. {:?}", odd.len(), &odd[odd.len().saturating_sub(5)..]);
        let played = diffs.iter().filter(|d| d.stats.last_played_ms.is_some()).count();
        println!("{} diffs, {rated} rated in own mode, {played} played", diffs.len());
        for (label, ok) in [
            // Aspire/joke maps really do rate 40-300 stars, so only check the value is sane.
            ("stars finite, >= 0", diffs.iter().all(|d| own(d).is_finite() && own(d) >= 0.0)),
            ("AR 0..11", diffs.iter().all(|d| (0.0..=11.0).contains(&d.stats.ar))),
            ("bpm 0..2000 for most", diffs.iter().filter(|d| d.stats.bpm > 0.0 && d.stats.bpm < 2000.0).count() * 100 > diffs.len() * 95),
            ("length >= 0 and most under 10 min", diffs.iter().all(|d| d.stats.length_ms >= 0.0)
                && diffs.iter().filter(|d| d.stats.length_ms < 600_000.0).count() * 100 > diffs.len() * 90),
            ("md5 is 32 hex or empty", diffs.iter().all(|d| matches!(d.stats.md5.len(), 0 | 32))),
        ] {
            println!("{label}: {ok}");
            assert!(ok, "{label}");
        }
        let longest = diffs.iter().map(|d| d.stats.length_ms).fold(0.0, f64::max);
        println!("longest {:.0} min", longest / 60_000.0);
        println!("no md5: {}", diffs.iter().filter(|d| d.stats.md5.is_empty()).count());
        let years = |ms: i64| 1970 + ms / (365 * 24 * 3_600_000);
        let added: Vec<i64> = diffs.iter().map(|d| d.stats.added_ms).filter(|&m| m > 0).collect();
        println!("added years {}..{}", years(*added.iter().min().unwrap()), years(*added.iter().max().unwrap()));
        let fp = SongsFingerprint { songs_dir: songs.clone(), songs_dir_mtime: (0, 0), osu_db: None };
        let idx = finalize_songs_index(&songs, "osu!.db", SOURCE_OSU_DB, fp, None, recs.values().cloned().collect(), player.clone());
        use crate::songs_filter::{GroupMode, SongsFilterOptions, SortMode};
        for (q, sort, group) in [
            ("", SortMode::Artist, GroupMode::None),
            ("a", SortMode::Title, GroupMode::None),
            ("stars>4 bpm>150", SortMode::Bpm, GroupMode::Artist),
            ("", SortMode::Difficulty, GroupMode::Difficulty),
            ("\"the\" length<3:00", SortMode::LastPlayed, GroupMode::RankedStatus),
        ] {
            let opts = SongsFilterOptions { sort, group, ..SongsFilterOptions::default() };
            let t = Instant::now();
            let out = idx.filter(q, &opts, &[], 50);
            println!("filter {q:?} {sort:?}/{group:?}: {} cards, {} groups, {:?}", out.matching, out.groups.len(), t.elapsed());
        }
        if let Ok(bytes) = fs::read(path.with_file_name("collection.db")) {
            let cols = parse_collection_db(&bytes).unwrap();
            let md5s: HashSet<&str> = diffs.iter().map(|d| d.stats.md5.as_str()).collect();
            let listed: usize = cols.iter().map(|c| c.md5s.len()).sum();
            let found: usize = cols.iter().map(|c| c.md5s.iter().filter(|m| md5s.contains(m.as_str())).count()).sum();
            println!("{} collections, {found} of {listed} entries found in osu!.db", cols.len());
        }
    }
}
