use super::{AudioCodec, CHANGED, Line, Path, Read, Source, fs};
use dawsu_foundation::safe_write;
use dawsu_osu_format::{ArchiveWriter, OsuFile, OszLimits, check_map_path};
use dawsu_timing::sheet::Sheet;
use std::fmt::Write;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn timing_text(lines: &[Line], shift_ms: f64) -> Result<String, String> {
    if lines.is_empty() {
        return Err("Set a beat before copying or exporting timing.".into());
    }
    Sheet::new(lines.to_vec()).validate()?;
    let mut text = String::new();
    let mut previous = None;
    for line in lines {
        let time = (line.time_ms - shift_ms).round();
        if !time.is_finite() || time.abs() > f64::from(i32::MAX) || previous.is_some_and(|p| time <= p) {
            return Err("The shifted timing points must fit in osu! and stay in order.".into());
        }
        previous = Some(time);
        let effects = if line.omit_first_bar { 8 } else { 0 };
        write!(text, "{},{},{},1,0,100,1,{effects}\r\n", time as i32, line.beat_ms, line.meter).unwrap();
    }
    Ok(text)
}

fn field(text: &str) -> Result<&str, String> {
    if text.trim().is_empty()
        || text.chars().count() > 128
        || text.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        || text.contains("//")
    {
        return Err("Enter an artist and title of up to 128 characters each, without line breaks, controls or //.".into());
    }
    Ok(text.trim())
}

fn plain_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$")
        || stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")).is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s));
    !device
        && check_map_path(name).is_ok()
        && name.trim() == name
        && !name.ends_with('.')
        && !name.contains(['/', '\\', '<', '>', '"', '|', '?', '*', '\u{2028}', '\u{2029}'])
        && !name.chars().any(char::is_control)
}

/// A new empty difficulty for both direct and archive export. Called on a worker.
pub(crate) fn new_map_bytes(audio_name: &str, lines: &[Line], shift_ms: f64, artist: &str, title: &str) -> Result<Vec<u8>, String> {
    named_map_bytes(audio_name, lines, shift_ms, artist, title, "Timing")
}

fn named_map_bytes(audio_name: &str, lines: &[Line], shift_ms: f64, artist: &str, title: &str, version: &str) -> Result<Vec<u8>, String> {
    if !plain_name(audio_name) {
        return Err("Choose a song with a plain file name, without a folder or drive.".into());
    }
    let timing = timing_text(lines, shift_ms)?;
    let artist = field(artist)?;
    let title = field(title)?;
    let audio = audio_name;
    let map = format!(
        "osu file format v14\r\n\r\n\
 [General]\r\nAudioFilename: {audio}\r\nAudioLeadIn: 0\r\nPreviewTime: -1\r\nSampleSet: Normal\r\nMode: 0\r\n\r\n\
 [Metadata]\r\nTitle:{title}\r\nTitleUnicode:{title}\r\nArtist:{artist}\r\nArtistUnicode:{artist}\r\nCreator:dawsu!\r\nVersion:{version}\r\nBeatmapID:0\r\nBeatmapSetID:-1\r\n\r\n\
 [Difficulty]\r\nHPDrainRate:5\r\nCircleSize:4\r\nOverallDifficulty:5\r\nApproachRate:5\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n\
 [Events]\r\n\r\n[TimingPoints]\r\n{timing}\r\n[HitObjects]\r\n"
    );
    Ok(OsuFile::from_bytes(map.into_bytes()).bytes_to_write())
}

const FORMAT: &str = "Export needs an MP3 or OGG Vorbis song. You can still copy the red lines.";
fn audio_name(path: &Path) -> Result<&'static str, String> {
    // The audio probe reports the extension as the codec, even for a renamed WAV.
    if !matches!(AudioCodec::from_path(path), Some(AudioCodec::Mp3 | AudioCodec::Ogg)) {
        return Err(FORMAT.into());
    }
    let mut head = [0; 64];
    let mut file = fs::File::open(path).map_err(|_| CHANGED)?;
    file.read_exact(&mut head).map_err(|_| CHANGED)?;
    match AudioCodec::from_path(path) {
        Some(AudioCodec::Mp3) if head.starts_with(b"ID3") || (head[0] == 0xff && head[1] & 0xe6 == 0xe2) => Ok("audio.mp3"),
        Some(AudioCodec::Ogg) if head.starts_with(b"OggS") && head.windows(7).any(|s| s == b"\x01vorbis") => Ok("audio.ogg"),
        _ => Err(FORMAT.into()),
    }
}

fn publish(stage: &Path, target: &Path) -> Result<(), String> {
    // One filesystem operation decides who wins, even if a different writer just finished.
    let result = fs::hard_link(stage, target);
    let _ = safe_write::remove_waiting(stage);
    match result {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err("That file already exists. Choose another name.".into()),
        Err(_) => Err("Could not publish the archive. Choose a writable drive that supports hard links.".into()),
    }
}

#[cfg(test)]
pub fn export_new(source: &Source, lines: &[Line], shift_ms: f64, artist: &str, title: &str, target: &Path) -> Result<(), String> {
    export_new_named(source, lines, shift_ms, artist, title, "", target)
}

pub(crate) fn export_new_named(
    source: &Source,
    lines: &[Line],
    shift_ms: f64,
    artist: &str,
    title: &str,
    difficulty: &str,
    target: &Path,
) -> Result<(), String> {
    crate::Session::validate_difficulty(difficulty)?;
    if source.audio_path.canonicalize().map_err(|_| CHANGED)? != source.audio_path || !source.audio_path.is_file() {
        return Err(CHANGED.into());
    }
    let audio = audio_name(&source.audio_path)?;
    let version = difficulty.trim();
    let map = named_map_bytes(audio, lines, shift_ms, artist, title, if version.is_empty() { "Timing" } else { version })?;
    let name = target.file_name().and_then(|n| n.to_str()).ok_or("Choose a file name.")?;
    if target.components().any(|c| matches!(c, std::path::Component::ParentDir))
        || !target.extension().is_some_and(|s| s.eq_ignore_ascii_case("osz"))
        || !plain_name(name)
    {
        return Err("Choose a new file ending in .osz.".into());
    }
    let parent = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).canonicalize().map_err(|_| "Choose an existing folder.")?;
    if source.audio_path.parent() == Some(&parent) || source.map_path.as_deref().and_then(Path::parent).is_some_and(|root| parent.starts_with(root)) {
        return Err("Save the archive outside the original song or mapset folder.".into());
    }
    let target = parent.join(name);
    if target.exists() {
        return Err("That file already exists. Choose another name.".into());
    }
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let stage = parent.join(format!(".timing-{}-{nonce}.tmp", std::process::id()));
    let mut writer =
        ArchiveWriter::create(&stage, OszLimits { max_entries: 2, ..Default::default() }).map_err(|_| "Could not start the archive in this folder.")?;
    let packed = writer.add_file(audio, &source.audio_path, &|| false).map_err(|_| "Could not pack the song.")?;
    if packed != source.audio_hash {
        return Err(CHANGED.into());
    }
    // Fixed entry names keep metadata, source paths and original map identities out of archive paths.
    writer.add_bytes("Timing.osu", &map).map_err(|_| "Could not pack the difficulty.")?;
    writer.finish().map_err(|_| "Could not finish the archive.")?;
    publish(&stage, &target)
}

#[cfg(test)]
#[test]
fn competing_file_after_staging_wins() {
    let folder = super::tests::Temp::new();
    let stage = folder.put("stage", b"new");
    let target = folder.put("race.osz", b"other");
    assert!(publish(&stage, &target).is_err());
    assert_eq!(fs::read(target).unwrap(), b"other");
    assert!(!stage.exists());
}
