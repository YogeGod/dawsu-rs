use std::fs;
#[cfg(windows)]
use std::fs::OpenOptions;
#[cfg(windows)]
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[cfg(windows)]
mod confirm;
mod live_outbound;
pub(crate) fn focused_editor(path: &Path) -> Option<isize> {
    #[cfg(windows)]
    {
        let mut sys = Win32Windows;
        let hwnd = sys.foreground();
        if hwnd == 0 || sys.is_own_window(hwnd) || sys.reload_input_busy() {
            return None;
        }
        let title = sys.title(hwnd)?;
        strip_osu_window_prefix(&title)?.eq_ignore_ascii_case(path.file_name()?.to_str()?).then_some(hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

pub(crate) fn request_saved_reload(
    path: &Path,
    hash: &str,
    id: &SavedMapIdentity,
    hwnd: isize,
    token: &std::sync::Weak<()>,
    auto_confirm: bool,
) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|_| "Cannot verify saved map.")?;
    if dawsu_foundation::digest::sha256_hex(&bytes) != hash || focused_editor(path) != Some(hwnd) {
        return Err("File or focus changed. Reload skipped.".into());
    }
    #[cfg(windows)]
    {
        let result = request_reload(&mut Win32Windows, id, Some((hwnd, token)));
        if result.status != "reloaded_stable" {
            return Err(result.message);
        }
        if auto_confirm {
            confirm::confirm(hwnd, path, hash, token)?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (id, token, auto_confirm);
        Err("Only available on Windows.".into())
    }
}
mod running_osu;
pub(crate) mod tosu_launch;
#[cfg(windows)]
mod win32_window;

pub(crate) use live_outbound::{send_osu_edit_seek, send_osu_play_pause_at};
#[cfg(windows)]
use win32_window::Win32Windows;
#[cfg(all(windows, test))]
use win32_window::WinInput;

/// Finds the beatmap currently open in an osu! client:
/// 1. un!stable / Mapping Tools IPC (`\\.\pipe\mtipc`, Windows)
/// 2. osu!lazer `File -> Edit externally` mounted temp folder (cross-platform)
/// 3. osu!stable window title matched against the Songs folder (Windows)
pub fn find_open_osu_map(songs_folder: Option<&Path>) -> Result<PathBuf, String> {
    // Only the Windows lookups (MTIPC, osu!stable window title) use the Songs folder.
    #[cfg(not(windows))]
    let _ = songs_folder;
    #[cfg(windows)]
    if let Some((folder, osu_file)) = try_read_mtipc() {
        return resolve_in_songs(&folder, &osu_file, songs_folder, "osu! (MTIPC)");
    }

    if let Some(lazer_map) = find_lazer_external_edit(&std::env::temp_dir()) {
        return Ok(lazer_map);
    }

    #[cfg(windows)]
    if let Some((hwnd, title)) = find_osu_window() {
        let candidates = candidate_songs_folders(songs_folder, running_osu::osu_folder_of_window(hwnd).as_deref());
        return match_window_title_in_songs(&title, &candidates).ok_or_else(|| running_osu::window_map_not_found(&title, &candidates));
    }

    Err(if cfg!(windows) {
        "No open osu! map found. Open a map in un!stable or osu!stable's editor, or use File → Edit externally in osu!lazer."
    } else {
        "No open osu! map found. In osu!lazer's editor, use File → Edit externally."
    }
    .into())
}

#[cfg_attr(not(windows), allow(dead_code))]
fn candidate_songs_folders(songs_folder: Option<&Path>, osu_folder: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(s) = songs_folder
        && s.is_dir()
    {
        out.push(s.to_path_buf());
    }
    // The running osu!'s own folder: osu! may be installed anywhere, not only in %LOCALAPPDATA%.
    for p in osu_folder.map(running_osu::songs_folders_of_osu_folder).unwrap_or_default() {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let p = Path::new(&local).join("osu!").join("Songs");
        if p.is_dir() && !out.iter().any(|x| x == &p) {
            out.push(p);
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        let p = Path::new(&home).join("Library/Application Support/osu!/Songs");
        if p.is_dir() && !out.iter().any(|x| x == &p) {
            out.push(p);
        }
    }
    #[cfg(target_os = "linux")]
    if let Some(home) = std::env::var_os("HOME") {
        let p = Path::new(&home).join(".local/share/osu/Songs");
        if p.is_dir() && !out.iter().any(|x| x == &p) {
            out.push(p);
        }
    }
    out
}

/// True when `rel` is a plain path below a Songs folder: only ordinary names, no root, drive,
/// share, `.`/`..` or `:` (a drive-relative name or a data stream on Windows).
#[cfg(windows)]
fn is_songs_relative(rel: &str) -> bool {
    !rel.is_empty() && !rel.contains(':') && Path::new(rel).components().all(|part| matches!(part, std::path::Component::Normal(_)))
}

#[cfg(windows)]
fn resolve_in_songs(folder: &str, osu_file: &str, songs_folder: Option<&Path>, client: &str) -> Result<PathBuf, String> {
    let osu_folder = find_osu_window().and_then(|(hwnd, _)| running_osu::osu_folder_of_window(hwnd));
    let candidates = candidate_songs_folders(songs_folder, osu_folder.as_deref());
    if candidates.is_empty() {
        return Err(format!("Set the osu! Songs folder in Preferences so dawsu! can locate {client}'s map."));
    }
    // The pipe's names are another process's text: refuse any that leave Songs before touching the
    // disk, so no outside, drive or network path is ever probed. The canonical check below stays for links.
    if !is_songs_relative(folder) || !is_songs_relative(osu_file) || osu_file.contains(['/', '\\']) {
        return Err(format!("{client} reported '{folder}/{osu_file}', which is not inside a Songs folder."));
    }
    for songs in &candidates {
        let candidate = songs.join(folder).join(osu_file);
        if candidate.is_file()
            && candidate.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("osu"))
            && let (Ok(canon_songs), Ok(canon_file)) = (fs::canonicalize(songs), fs::canonicalize(&candidate))
            && canon_file.starts_with(&canon_songs)
        {
            return Ok(candidate);
        }
    }
    Err(format!("{client} reported '{folder}/{osu_file}', but it wasn't found in your Songs folder. Check Preferences → Folders."))
}

/// Port of v3.1.4 `OsuLazerExternalEdit.cs`: checks temp dir for 64-hex-char folders containing `.osu`.
pub fn find_lazer_external_edit(temp_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(temp_dir).ok()?;
    let mut mounts: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit()) {
            let mtime = fs::metadata(&path).and_then(|m| m.modified().or_else(|_| m.created())).unwrap_or(std::time::UNIX_EPOCH);
            mounts.push((mtime, path));
        }
    }
    mounts.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, mount) in mounts {
        let Ok(files) = fs::read_dir(&mount) else {
            continue;
        };
        let mut osu_files: Vec<(std::time::SystemTime, PathBuf)> = files
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("osu")))
            .map(|p| {
                let t = fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                (t, p)
            })
            .collect();
        if !osu_files.is_empty() {
            osu_files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            return Some(osu_files[0].1.clone());
        }
    }
    None
}

/// Reads a .NET BinaryReader 7-bit-length-prefixed UTF-8 string from `buf`.
pub fn read_dotnet_string(buf: &[u8], cursor: &mut usize) -> Option<String> {
    let mut len: usize = 0;
    let mut shift = 0u32;
    for _ in 0..5 {
        let b = *buf.get(*cursor)?;
        *cursor += 1;
        len |= ((b & 0x7f) as usize) << shift;
        if (b & 0x80) == 0 {
            break;
        }
        shift += 7;
    }
    if len > 4096 {
        return None;
    }
    let slice = buf.get(*cursor..*cursor + len)?;
    *cursor += len;
    String::from_utf8(slice.to_vec()).ok()
}

/// Parses an MTIPC `ReadBeatmap` (message 3) reply: 2 f64 + 4 f32 + folder string + osu_file string.
pub fn parse_mtipc_beatmap(reply: &[u8]) -> Option<(String, String)> {
    let mut cursor = 32;
    if reply.len() < cursor {
        return None;
    }
    let folder = read_dotnet_string(reply, &mut cursor)?;
    let osu_file = read_dotnet_string(reply, &mut cursor)?;
    if folder.is_empty() || osu_file.is_empty() {
        return None;
    }
    Some((folder, osu_file))
}

#[cfg(windows)]
fn try_read_mtipc() -> Option<(String, String)> {
    const PIPE_PATH: &str = r"\\.\pipe\mtipc";
    if !Path::new(PIPE_PATH).exists() {
        return None;
    }
    let mut pipe = OpenOptions::new().read(true).write(true).open(PIPE_PATH).ok()?;
    // Handshake: message 0 -> expects i32 1337
    pipe.write_all(&0i32.to_le_bytes()).ok()?;
    pipe.flush().ok()?;
    let mut hello = [0u8; 64];
    let n = pipe.read(&mut hello).ok()?;
    if n < 4 || i32::from_le_bytes([hello[0], hello[1], hello[2], hello[3]]) != 1337 {
        return None;
    }
    // ReadBeatmap: message 3
    pipe.write_all(&3i32.to_le_bytes()).ok()?;
    pipe.flush().ok()?;
    let mut buf = vec![0u8; 8192];
    let n = pipe.read(&mut buf).ok()?;
    parse_mtipc_beatmap(&buf[..n])
}

/// The first visible osu!stable window: its handle and title.
#[cfg(windows)]
fn find_osu_window() -> Option<(isize, String)> {
    Win32Windows.windows().into_iter().find(|(_, title)| strip_osu_window_prefix(title).is_some())
}

/// A window title is another process's text: never let it name a path outside one set folder.
#[cfg(windows)]
fn is_plain_osu_file_name(name: &str) -> bool {
    name.len() > 4 && !name.contains(['/', '\\', ':']) && name.is_char_boundary(name.len() - 4) && name[name.len() - 4..].eq_ignore_ascii_case(".osu")
}

#[cfg(windows)]
fn match_window_title_in_songs(title: &str, candidates: &[PathBuf]) -> Option<PathBuf> {
    // osu! window titles look like: "osu!  - Artist - Title [Difficulty]"
    let rest = title.strip_prefix("osu!  - ").or_else(|| title.strip_prefix("osu! - "))?;
    // The editor's title is the .osu file name itself ("Artist - Title (Creator) [Diff].osu"):
    // look for that exact file first, since the folder name need not hold the creator.
    let file_name = rest.trim();
    if is_plain_osu_file_name(file_name) {
        for songs in candidates {
            let Ok(dirs) = fs::read_dir(songs) else {
                continue;
            };
            for dir in dirs.flatten() {
                let candidate = dir.path().join(file_name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let version = dawsu_foundation::path::difficulty_range(rest).filter(|version| !version.is_empty())?;
    let song_part = rest[..version.start - 1].trim().to_lowercase();
    let diff = rest[version].trim().to_lowercase();
    let title_token = song_part.split(" - ").last().unwrap_or(&song_part).trim().to_string();

    for songs in candidates {
        let Ok(dirs) = fs::read_dir(songs) else {
            continue;
        };
        for dir in dirs.flatten() {
            let folder_name = dir.file_name().to_string_lossy().to_lowercase();
            if !title_token.is_empty() && !folder_name.contains(&title_token) {
                continue;
            }
            let Ok(files) = fs::read_dir(dir.path()) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                if !path.is_file() || !path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("osu")) {
                    continue;
                }
                let fname = file.file_name().to_string_lossy().to_lowercase();
                if fname.contains(&format!("[{diff}]")) {
                    return Some(path);
                }
            }
        }
    }
    None
}

/// Outcome of asking osu! to reload a saved beatmap (F011).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OsuReloadResult {
    /// One of `"reloaded_stable"`, `"lazer_external_edit"`, `"no_matching_window"`, `"ambiguous"`,
    /// `"title_mismatch"`, `"focus_blocked"`, or `"unsupported_platform"`.
    pub status: &'static str,
    pub message: String,
}

fn reload_result(status: &'static str, message: impl Into<String>) -> OsuReloadResult {
    OsuReloadResult { status, message: message.into() }
}

/// The saved difficulty's `[Metadata]` fields an osu!stable window title is matched against.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedMapIdentity {
    pub artist: String,
    pub title: String,
    pub artist_unicode: String,
    pub title_unicode: String,
    pub version: String,
}

impl SavedMapIdentity {
    pub fn from_document(document: &crate::Document) -> Self {
        let value = |key| document.file.value("Metadata", key).unwrap_or_default();
        Self {
            artist: value("Artist"),
            title: value("Title"),
            artist_unicode: value("ArtistUnicode"),
            title_unicode: value("TitleUnicode"),
            version: value("Version"),
        }
    }
}

/// True when `path` sits inside an osu!lazer `File → Edit externally` mounted temp folder
/// (`ExternalEditOperation.cs`: 64-hex-char directory inside the OS temp directory).
pub fn is_lazer_external_edit_path(path: &Path) -> bool {
    is_lazer_external_edit_in_temp(path, &std::env::temp_dir())
}

pub fn is_lazer_external_edit_in_temp(path: &Path, temp_dir: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let Some(folder_name) = parent.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if folder_name.len() != 64 || !folder_name.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let Some(grandparent) = parent.parent() else {
        return false;
    };
    if grandparent == temp_dir {
        return true;
    }
    if let (Ok(a), Ok(b)) = (fs::canonicalize(grandparent), fs::canonicalize(temp_dir)) {
        return a == b;
    }
    false
}

/// Lower case, without the characters Windows forbids in file names, runs of spaces collapsed:
/// an osu!stable window title and the `.osu` file name it came from then compare equal.
fn normalize_title_part(text: &str) -> String {
    let kept: String = text.chars().filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')).collect();
    kept.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_osu_window_prefix(title: &str) -> Option<&str> {
    title.strip_prefix("osu!  - ").or_else(|| title.strip_prefix("osu! - "))
}

/// True when an osu!stable window title (`osu!  - Artist - Title [Diff]`, or
/// `Artist - Title (Creator) [Diff].osu` after the prefix) names the saved difficulty: the final
/// `[...]` equals `Version`, and the text before it is `Artist - Title` in its romanised or Unicode
/// form, optionally followed by one `(creator)` group.
pub fn window_title_matches_identity(window_title: &str, id: &SavedMapIdentity) -> bool {
    let version = normalize_title_part(&id.version);
    let artist = normalize_title_part(&id.artist);
    let title = normalize_title_part(&id.title);
    if version.is_empty() || (artist.is_empty() && title.is_empty()) {
        return false;
    }
    let Some(rest) = strip_osu_window_prefix(window_title) else {
        return false;
    };
    let rest = rest.trim_end();
    let rest = match rest.len().checked_sub(4) {
        Some(cut) if rest.is_char_boundary(cut) && rest[cut..].eq_ignore_ascii_case(".osu") => &rest[..cut],
        _ => rest,
    };
    let Some(rest) = rest.trim_end().strip_suffix(']') else {
        return false;
    };
    let Some((open, _)) = rest.match_indices('[').find(|(open, _)| normalize_title_part(&rest[open + 1..]) == version) else {
        return false;
    };
    let song = normalize_title_part(&rest[..open]);
    // Each missing Unicode field falls back to its romanised one on its own.
    let or_romanised = |unicode: &str, romanised: &str| {
        let unicode = normalize_title_part(unicode);
        if unicode.is_empty() { romanised.to_string() } else { unicode }
    };
    let pairs = [(artist.clone(), title.clone()), (or_romanised(&id.artist_unicode, &artist), or_romanised(&id.title_unicode, &title))];
    pairs.iter().any(|(artist, title)| {
        let expected = normalize_title_part(&format!("{artist} - {title}"));
        song.strip_prefix(expected.as_str()).is_some_and(|tail| {
            let tail = tail.trim();
            tail.is_empty() || tail.strip_prefix('(').and_then(|t| t.strip_suffix(')')).is_some_and(|creator| !creator.contains(['(', ')']))
        })
    })
}

/// Asks a running osu! client to reload `saved_path`:
/// - For osu!lazer `File → Edit externally` mounts, reminds the mapper to click Finish in osu!lazer
///   (lazer's `ExternalEditOperation` has no external IPC to trigger Finish).
/// - On Windows, an explicit reload request sends Ctrl+L once to the matching
///   editor. The user decides whether to revert. The result only reports dispatch.
/// - On macOS/Linux, returns a clear cross-platform message without failing.
pub fn reload_osu_editor(saved_path: &Path, identity: &SavedMapIdentity) -> OsuReloadResult {
    if is_lazer_external_edit_path(saved_path) {
        return reload_result("lazer_external_edit", "Saved into osu!lazer's external edit folder. Click Finish in osu!lazer to apply.");
    }

    #[cfg(windows)]
    {
        live_outbound::cancel_seek_focus_watch();
        reload_stable_with(&mut Win32Windows, identity)
    }

    #[cfg(not(windows))]
    {
        let _ = identity;
        reload_result(
            "unsupported_platform",
            "Editor reload is only available for osu!stable on Windows. In osu!lazer, use File → Edit externally and click Finish.",
        )
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
const VK_CONTROL: u16 = 0x11;
#[cfg_attr(not(windows), allow(dead_code))]
const VK_L: u16 = 0x4C;
#[cfg(test)]
const VK_RETURN: u16 = 0x0D;

/// The window reads and key sends the osu!stable reload needs, so tests can fake them.
#[cfg_attr(not(windows), allow(dead_code))]
trait OsuWindowSystem {
    /// Visible top-level windows with their titles.
    fn windows(&mut self) -> Vec<(isize, String)>;
    fn foreground(&mut self) -> isize;
    fn responsive(&mut self, hwnd: isize) -> bool;
    fn title(&mut self, hwnd: isize) -> Option<String>;
    /// Restores a minimised window and asks to bring it forward; false when refused.
    fn bring_forward(&mut self, hwnd: isize) -> bool;
    fn sleep_ms(&mut self, ms: u64);
    fn key(&mut self, vk: u16, up: bool);
    /// Windows acceptance only. The editor must still confirm the resulting state.
    fn key_accepted(&mut self, vk: u16, up: bool) -> bool {
        self.key(vk, up);
        true
    }
    /// True when `hwnd` is minimized (`IsIconic`).
    fn is_window_minimized(&mut self, _hwnd: isize) -> bool {
        false
    }
    /// True when `hwnd` belongs to the current `dawsu!` process.
    fn is_own_window(&mut self, _hwnd: isize) -> bool {
        true
    }
    /// True while the user is holding a mouse button (e.g. dragging inside osu!stable).
    fn user_holding_mouse(&mut self) -> bool {
        false
    }
    fn reload_input_busy(&mut self) -> bool {
        self.user_switching_input()
    }
    /// True while the user is actively clicking or Alt-Tabbing between windows.
    fn user_switching_input(&mut self) -> bool {
        false
    }
}

/// Holds Ctrl down while alive and releases it on drop, so no exit path (focus loss, panic)
/// leaves Ctrl stuck.
#[cfg_attr(not(windows), allow(dead_code))]
struct CtrlGuard<'a, S: OsuWindowSystem>(&'a mut S);

#[cfg_attr(not(windows), allow(dead_code))]
impl<'a, S: OsuWindowSystem> CtrlGuard<'a, S> {
    fn press(sys: &'a mut S) -> Option<Self> {
        if !sys.key_accepted(VK_CONTROL, false) {
            return None;
        }
        Some(Self(sys))
    }
}

impl<S: OsuWindowSystem> Drop for CtrlGuard<'_, S> {
    fn drop(&mut self) {
        self.0.key(VK_CONTROL, true);
    }
}

/// `Some` when the foreground window is no longer `hwnd` or its title no longer names the map.
#[cfg_attr(not(windows), allow(dead_code))]
fn recheck_osu_window<S: OsuWindowSystem>(sys: &mut S, hwnd: isize, id: &SavedMapIdentity, unsent: &str) -> Option<OsuReloadResult> {
    if sys.foreground() != hwnd {
        return Some(reload_result("focus_blocked", format!("Could not bring osu! forward. Switch to osu! and press Ctrl+L to reload. {unsent}")));
    }
    let title = sys.title(hwnd).unwrap_or_default();
    if window_title_matches_identity(&title, id) {
        return None;
    }
    let shown = strip_osu_window_prefix(&title).unwrap_or(&title).trim();
    Some(reload_result("title_mismatch", format!("osu! has another map open: {shown}. {unsent}")))
}

/// Explicit requests can focus stable. Automatic requests require it to already have focus.
#[cfg_attr(not(windows), allow(dead_code))]
fn reload_stable_with<S: OsuWindowSystem>(sys: &mut S, id: &SavedMapIdentity) -> OsuReloadResult {
    request_reload(sys, id, None)
}

fn request_reload<S: OsuWindowSystem>(sys: &mut S, id: &SavedMapIdentity, automatic: Option<(isize, &std::sync::Weak<()>)>) -> OsuReloadResult {
    let matching: Vec<isize> =
        sys.windows().into_iter().filter(|(hwnd, title)| *hwnd != 0 && window_title_matches_identity(title, id)).map(|(hwnd, _)| hwnd).collect();
    let hwnd = match matching.as_slice() {
        [] => {
            return reload_result("no_matching_window", "No osu! editor window has this map open. Nothing was sent.");
        }
        [one] => *one,
        _ => {
            return reload_result("ambiguous", "More than one osu! window shows this difficulty. Switch to the right one and press Ctrl+L. Nothing was sent.");
        }
    };
    let prev_fg = sys.foreground();
    if let Some((expected, _)) = automatic
        && (hwnd != expected || prev_fg != hwnd || sys.reload_input_busy())
    {
        return reload_result("focus_blocked", "Reload skipped because focus or input changed.");
    }
    if prev_fg != hwnd && (prev_fg == 0 || !sys.is_own_window(prev_fg)) {
        return reload_result("focus_blocked", "Another app is active. Nothing was sent.");
    }
    if sys.user_holding_mouse() {
        return reload_result("focus_blocked", "Finish dragging before reloading. Nothing was sent.");
    }
    if !sys.responsive(hwnd) {
        return reload_result("focus_blocked", "osu!stable did not respond. Reload skipped.");
    }
    if prev_fg != hwnd && !sys.bring_forward(hwnd) {
        return reload_result("focus_blocked", "Could not bring osu! forward. Switch to osu! and press Ctrl+L to reload. Nothing was sent.");
    }
    // A foreground change precedes stable polling keyboard input again.
    sys.sleep_ms(if automatic.is_some() { 180 } else { 300 });
    if let Some(refused) = recheck_osu_window(sys, hwnd, id, "Nothing was sent.") {
        return refused;
    }
    if sys.user_holding_mouse() {
        return reload_result("focus_blocked", "Finish dragging before reloading. Nothing was sent.");
    }
    {
        if let Some((_, token)) = automatic
            && (token.strong_count() == 0 || sys.reload_input_busy())
        {
            return reload_result("focus_blocked", "Reload cancelled because the editing session changed.");
        }
        let Some(ctrl) = CtrlGuard::press(sys) else {
            return reload_result("focus_blocked", "Windows rejected Ctrl. Reload skipped.");
        };
        // stable polls the keyboard. Give Ctrl and the chord separate frames,
        // as for Space, and always release both keys even if focus changes.
        ctrl.0.sleep_ms(24);
        if ctrl.0.foreground() != hwnd
            || ctrl.0.user_switching_input()
            || ctrl.0.user_holding_mouse()
            || automatic.is_some_and(|(_, token)| token.strong_count() == 0)
        {
            return reload_result("focus_blocked", "Input changed. Reload skipped.");
        }
        let down = ctrl.0.key_accepted(VK_L, false);
        if down {
            ctrl.0.sleep_ms(60);
        }
        let up = ctrl.0.key_accepted(VK_L, true);
        if !down || !up {
            return reload_result("focus_blocked", "Windows did not accept the full shortcut. Check osu! before retrying.");
        }
    }
    reload_result("reloaded_stable", "Sent Ctrl+L once. Review any unsaved changes in osu! before confirming.")
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/osu_link.rs"]
mod tests;
