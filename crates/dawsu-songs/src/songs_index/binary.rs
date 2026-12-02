//! Readers for osu!.db and collection.db, and the persisted Songs index codec.

use super::{
    CACHE_MAGIC, CACHE_VERSION, CachedDiff, DiffStats, FileStamp, FolderRecord, IndexedMapset,
    MIN_OSU_DB_ENTRY_BYTES, MIN_SIDX_DIFF_BYTES, MIN_SIDX_RECORD_BYTES, OsuDbFingerprint,
    SongMapsetEntry, SongsIndex, SubfolderInfo, list_subfolders, most_common_bpm, status_from_stable,
    ticks_to_unix_ms,
};
use super::build::{clean_path_for_compare, is_safe_folder_name, is_safe_osu_filename};
use dawsu_foundation::digest::sha256_hex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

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

pub(super) fn records_to_entries(records: Vec<FolderRecord>, songs_dir: &Path) -> Vec<SongMapsetEntry> {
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
pub(super) fn parse_osu_db_records(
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

pub(super) fn cache_file_path(cache_root: &Path, songs_dir: &Path) -> PathBuf {
    let norm = clean_path_for_compare(songs_dir);
    let digest = sha256_hex(norm.as_bytes());
    cache_root
        .join("songs-index")
        .join(format!("{}.sidx", &digest[..16]))
}

pub(super) struct LoadedCache {
    pub(super) source_kind: u8,
    pub(super) osu_db: Option<OsuDbFingerprint>,
    pub(super) records: Vec<FolderRecord>,
    pub(super) player_name: String,
    pub(super) version: u32,
}

pub(super) fn encode_cache_bytes(index: &SongsIndex) -> Vec<u8> {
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

pub(super) fn write_cache_string(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
}

pub(super) fn load_cache_file(path: &Path, expected_songs_dir: &Path) -> Option<LoadedCache> {
    let bytes = fs::read(path).ok()?;
    decode_cache_bytes(&bytes, expected_songs_dir)
}

pub(super) fn decode_cache_bytes(bytes: &[u8], expected_songs_dir: &Path) -> Option<LoadedCache> {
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

