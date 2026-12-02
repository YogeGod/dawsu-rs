//! Bounded fallback scanning of .osu headers.

use super::{
    CachedDiff, DiffStats, FolderRecord, HEADER_MAX_BYTES, HEADER_MAX_LINES, MAX_SCAN_WORKERS,
    PARALLEL_THRESHOLD, SongMapsetEntry, SubfolderInfo, list_subfolders,
};
use super::binary::records_to_entries;
use super::build::is_safe_osu_filename;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Fast header-only directory scan of `songs_dir`, reading only `[General]` and
/// `[Metadata]` of each `.osu` file in bounded parallel workers and stopping before `[HitObjects]`.
pub fn scan_songs_folder_fallback(songs_dir: &Path) -> Vec<SongMapsetEntry> {
    let folders: Vec<SubfolderInfo> = list_subfolders(songs_dir).into_values().collect();
    let records = scan_folders_parallel(&folders);
    records_to_entries(records, songs_dir)
}

pub(super) fn scan_folders_parallel(folders: &[SubfolderInfo]) -> Vec<FolderRecord> {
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

pub(super) fn scan_single_folder(folder: &SubfolderInfo) -> FolderRecord {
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
