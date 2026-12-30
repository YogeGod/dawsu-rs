use super::{Line, Path, PathBuf, Read, check, fs};
use dawsu_osu_format::{OsuFile, check_map_path, path_on_disk};
use dawsu_timing::sheet::Sheet;

pub(super) struct Map {
    pub path: PathBuf,
    pub hash: String,
    pub audio: PathBuf,
    pub artist: String,
    pub title: String,
    pub difficulty: String,
    pub lines: Vec<Line>,
    pub difficulties: usize,
    pub different: usize,
}
pub(super) fn is_map(path: &Path) -> bool {
    path.extension().is_some_and(|s| s.eq_ignore_ascii_case("osu"))
}
const MISSING: &str = "The song named by this difficulty is missing or outside its folder.";
const BAD: &str = "This difficulty could not be read.";
const MAX_MAP: u64 = 16 * 1024 * 1024;

fn song(root: &Path, name: &str) -> Result<PathBuf, String> {
    check_map_path(name).map_err(|_| MISSING)?;
    let mut path = root.to_owned();
    for part in name.split(['/', '\\']).filter(|p| !matches!(*p, "" | ".")) {
        if part == ".." || part.ends_with(['.', ' ']) {
            return Err(MISSING.into());
        }
        path = path_on_disk(&path, part).canonicalize().map_err(|_| MISSING)?;
        if !path.starts_with(root) {
            return Err(MISSING.into());
        }
    }
    if !path.is_file() {
        return Err(MISSING.into());
    }
    Ok(path)
}

fn read(root: &Path, path: &Path, match_song: Option<&Path>) -> Result<Option<Map>, String> {
    let path = path.canonicalize().map_err(|_| BAD)?;
    if path.parent() != Some(root) || !path.is_file() {
        return Err(BAD.into());
    }
    let mut bytes = Vec::new();
    fs::File::open(&path).map_err(|_| BAD)?.take(MAX_MAP + 1).read_to_end(&mut bytes).map_err(|_| BAD)?;
    if bytes.len() as u64 > MAX_MAP || bytes.iter().filter(|&&b| b == b'\n' || b == b'\r').count() > 400_000 {
        return Err("This difficulty is too large to open.".into());
    }
    let parsed = OsuFile::read(bytes);
    let file = parsed.file;
    let Some(name) = file.general("AudioFilename") else { return Err(MISSING.into()) };
    let audio = song(root, &name)?;
    if match_song.is_some_and(|wanted| wanted != audio) {
        return Ok(None);
    }
    if parsed.warnings.iter().any(|w| w.section == "TimingPoints") {
        return Err("A timing point in this difficulty could not be read.".into());
    }
    let offset = if file.format_version().is_some_and(|v| v < 5) { 24. } else { 0. };
    let mut lines = Vec::new();
    for p in file.timing_points().into_iter().filter(|p| p.uninherited()) {
        let time_ms = p.time() + offset;
        if !(100.0..=2000.0).contains(&p.beat_length()) {
            let original = if offset == 0. { String::new() } else { format!(" ({} ms in the file)", p.time()) };
            return Err(format!(
                "The red line at {time_ms} ms{original} is outside the supported 30–600 BPM range. Open the song directly to time it from scratch."
            ));
        }
        let meter = u8::try_from(p.meter().unwrap_or(4)).map_err(|_| "A bar has an unsupported beat count.")?;
        lines.push(Line { time_ms, beat_ms: p.beat_length(), meter, omit_first_bar: p.effects().unwrap_or(0) & 8 != 0 });
    }
    lines.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    Sheet::new(lines.clone()).validate()?;
    Ok(Some(Map {
        path,
        hash: dawsu_foundation::digest::sha256_hex(file.original_bytes()),
        audio,
        artist: file.value("Metadata", "Artist").unwrap_or_default(),
        title: file.value("Metadata", "Title").unwrap_or_default(),
        difficulty: file.value("Metadata", "Version").unwrap_or_default(),
        lines,
        difficulties: 1,
        different: 0,
    }))
}

pub(super) fn open(path: &Path, cancel: &dyn Fn() -> bool) -> Result<Map, String> {
    let folder = path.is_dir();
    let root = if folder { path } else { path.parent().ok_or(BAD)? };
    let mut files = Vec::new();
    for entry in fs::read_dir(root).map_err(|_| BAD)? {
        check(cancel)?;
        let entry = entry.map_err(|_| BAD)?;
        if is_map(&entry.path()) && entry.file_type().map_err(|_| BAD)?.is_file() {
            if files.len() >= 512 {
                return Err("Choose a mapset folder with at most 512 difficulties.".into());
            }
            files.push(entry.path());
        }
    }
    files.sort();
    let mut selected = if folder { None } else { read(root, path, None)? };
    let mut first_error = None;
    for candidate in files {
        check(cancel)?;
        if candidate == path {
            continue;
        }
        match read(root, &candidate, selected.as_ref().map(|m| m.audio.as_path())) {
            Ok(Some(m)) => {
                if let Some(current) = &mut selected {
                    current.difficulties += 1;
                    current.different += usize::from(m.lines != current.lines);
                } else {
                    selected = Some(m)
                }
            }
            Ok(None) => {}
            Err(reason) => {
                first_error.get_or_insert(reason);
            }
        }
    }
    selected.ok_or_else(|| first_error.unwrap_or_else(|| "Choose a folder containing an .osu difficulty.".into()))
}
