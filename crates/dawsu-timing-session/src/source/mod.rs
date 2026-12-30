//! Local, read-only input. Only export creates a file, outside the source folder.
#[cfg(test)]
mod difficulty_tests;
mod export;
mod maps;
mod mp3;
#[cfg(test)]
mod tests;

use dawsu_audio::{AudioClip, AudioCodec, decode_prefix_with_cancel, probe_metadata};
use dawsu_timing::{CANCELLED, Line};
#[cfg(test)]
use export::export_new;
pub(crate) use export::export_new_named;
pub(crate) use export::new_map_bytes;
pub use export::timing_text;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug)]
pub struct Source {
    pub audio_path: PathBuf,
    pub map_path: Option<PathBuf>,
    /// SHA-256 of the selected difficulty's original bytes, empty for a bare song.
    pub map_hash: String,
    pub artist: String,
    pub title: String,
    /// Selected map's Metadata Version, empty for bare audio or a missing Version.
    pub difficulty: String,
    pub difficulties: usize,
    pub different: usize,
    pub map_lines: Vec<Line>,
    pub clip: Arc<AudioClip>,
    pub audio_hash: String,
    pub map_key: String,
}

pub fn to_sound(map_lines: &[Line], shift_ms: f64) -> Vec<Line> {
    map_lines.iter().map(|line| Line { time_ms: line.time_ms + shift_ms, ..*line }).collect()
}

fn check(cancel: &dyn Fn() -> bool) -> Result<(), String> {
    if cancel() { Err(CANCELLED.into()) } else { Ok(()) }
}

const LONG: &str = "Choose a song up to 30 minutes long.";
const MAX_BYTES: u64 = 1024 * 1024 * 1024;
const BROKEN: &str = "The song could not be read. Try another audio file.";
const CHANGED: &str = "The song changed on disk. Open it again before exporting.";

fn hash(path: &Path, cancel: &dyn Fn() -> bool) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|_| BROKEN)?;
    let mut buffer = vec![0; 128 * 1024];
    let mut total = 0;
    let mut hash = Sha256::new();
    loop {
        check(cancel)?;
        let count = file.read(&mut buffer).map_err(|_| BROKEN)?;
        if count == 0 {
            return Ok(format!("{:x}", hash.finalize()));
        }
        total += count as u64;
        if total > MAX_BYTES {
            return Err("Choose an audio file up to 1 GiB.".into());
        }
        hash.update(&buffer[..count]);
    }
}

fn frame_limit(rate: u32, channels: usize) -> Result<usize, String> {
    if !(8000..=192000).contains(&rate) || !(1..=2).contains(&channels) {
        return Err("Choose mono or stereo audio between 8 and 192 kHz.".into());
    }
    // Leave room for the player, filters and analysis alongside at most 768 MiB of PCM.
    Ok((rate as usize * 1800).min(768 * 1024 * 1024 / (channels * size_of::<f32>())) + 1)
}

fn audio(path: &Path, cancel: &dyn Fn() -> bool) -> Result<(Arc<AudioClip>, String), String> {
    if AudioCodec::from_path(path).is_none() || !path.is_file() {
        return Err("Choose an MP3, OGG, WAV, FLAC, .osu file or mapset folder.".into());
    }
    let meta = probe_metadata(path).map_err(|_| BROKEN)?;
    let limit = frame_limit(meta.sample_rate, meta.channels.into())?;
    if meta.duration_ms > 1_800_000. {
        return Err(LONG.into());
    }
    let identity = hash(path, cancel)?;
    let result = decode_prefix_with_cancel(path, limit, cancel);
    check(cancel)?;
    let mut clip = result.map_err(|_| BROKEN)?;
    if clip.sample_rate != meta.sample_rate
        || clip.channels != usize::from(meta.channels)
        || clip.samples.is_empty()
        || !clip.samples.len().is_multiple_of(clip.channels)
    {
        return Err(BROKEN.into());
    }
    let frames = clip.samples.len() / clip.channels;
    if frames > clip.sample_rate as usize * 1800 {
        return Err(LONG.into());
    }
    if frames >= limit {
        return Err("This song needs too much memory. Try a lower sample rate.".into());
    }
    for chunk in clip.samples.chunks(65536) {
        check(cancel)?;
        if chunk.iter().any(|x| !x.is_finite()) {
            return Err(BROKEN.into());
        }
    }
    if matches!(AudioCodec::from_path(path), Some(AudioCodec::Mp3)) {
        mp3::adjust(path, Arc::get_mut(&mut clip).ok_or(BROKEN)?, limit, cancel)?;
    }
    if hash(path, cancel)? != identity {
        return Err(CHANGED.into());
    }
    Ok((clip, identity))
}

pub fn load(path: &Path, cancel: &dyn Fn() -> bool) -> Result<Source, String> {
    check(cancel)?;
    let path = path.canonicalize().map_err(|_| "That file or folder could not be found.")?;
    let map = if path.is_dir() || maps::is_map(&path) { Some(maps::open(&path, cancel)?) } else { None };
    let audio_path = map.as_ref().map_or(path, |m| m.audio.clone());
    let (clip, audio_hash) = audio(&audio_path, cancel)?;
    let stem = audio_path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let (artist, title) = stem.split_once(" - ").unwrap_or(("", stem));
    let mut source = Source {
        artist: artist.trim().into(),
        title: title.trim().into(),
        difficulty: String::new(),
        audio_path,
        audio_hash,
        clip,
        map_path: None,
        map_hash: String::new(),
        map_key: "song".into(),
        difficulties: 0,
        different: 0,
        map_lines: vec![],
    };
    if let Some(m) = map {
        let root = m.path.parent().ok_or("The difficulty has no folder.")?;
        source.map_key = format!("{:x}", Sha256::digest(root.as_os_str().as_encoded_bytes()));
        source.map_path = Some(m.path);
        source.map_hash = m.hash;
        source.difficulty = m.difficulty;
        source.difficulties = m.difficulties;
        source.different = m.different;
        source.map_lines = m.lines;
        if !m.artist.is_empty() {
            source.artist = m.artist
        }
        if !m.title.is_empty() {
            source.title = m.title
        }
    }
    Ok(source)
}

#[test]
fn difficulty_comes_from_selected_version_only() {
    let dir = tests::Temp::new();
    let audio = dir.put("audio.mp3", include_bytes!("../../../../tests/fixtures/audio-oracle/xing-tagged.mp3"));
    let map = include_str!("../../../../tests/fixtures/oracle-cases/before-first-line.osu");
    let unnamed = dir.put("a.osu", map.replace("Version:before-first-line", ""));
    let selected = dir.put("b.osu", map.replace("Version:before-first-line", "Version:夜 After Hours"));
    assert_eq!(load(&selected, &|| false).unwrap().difficulty, "夜 After Hours");
    assert!(load(&unnamed, &|| false).unwrap().difficulty.is_empty());
    assert!(load(&audio, &|| false).unwrap().difficulty.is_empty());
}
