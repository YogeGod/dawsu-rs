//! Index construction, reconciliation, and osu! database discovery.

use super::{
    CACHE_VERSION, FileStamp, FolderRecord, IndexedMapset, MAX_LOCAL_NEWER_RESCAN, OsuDbFingerprint,
    SOURCE_FOLDER_SCAN, SOURCE_OSU_DB, STATUS_UNKNOWN, SongMapsetEntry, SongsFingerprint,
    SongsIndex, SubfolderInfo, carry_db_stats, list_subfolders,
};
use super::binary::{cache_file_path, load_cache_file, parse_collection_db, parse_osu_db, parse_osu_db_records};
use super::scan::{scan_folders_parallel, scan_songs_folder_fallback};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

pub(super) fn finalize_songs_index(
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

pub(super) fn clean_path_for_compare(path: &Path) -> String {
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

pub(super) fn folder_mtime(path: &Path) -> (i64, u32) {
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

pub(super) fn stat_osu_db(path: &Path) -> Option<OsuDbFingerprint> {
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

pub(super) fn is_safe_folder_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0'])
}

pub(super) fn is_safe_osu_filename(name: &str) -> bool {
    is_safe_folder_name(name)
        && Path::new(name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("osu"))
}
