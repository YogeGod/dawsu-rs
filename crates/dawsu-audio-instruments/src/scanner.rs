//! Cross-platform VST3 folder discovery, verified `moduleinfo.json` fast pre-scan,
//! concurrent `--scan` pipe draining, canonical cross-OS TUID helpers, and
//! inner-binary crash blacklist persistence.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant, UNIX_EPOCH};

const MAX_PIPE_CAPTURE_BYTES: usize = 4 * 1024 * 1024;
const MAX_MODULEINFO_BYTES: u64 = 4 * 1024 * 1024;
/// How long the output of a scanner that has ended may still take to arrive.
const PIPE_GRACE: Duration = Duration::from_secs(1);

/// Metadata for a single VST3 plug-in class reported by `dawsu_vst3_host --scan`
/// or verified `moduleinfo.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vst3PluginInfo {
    pub path: PathBuf,
    pub uid: String,
    pub name: String,
    pub vendor: String,
    pub is_instrument: bool,
    pub is_effect: bool,
}

/// Persistent blacklist entry keyed on the inner platform binary's canonical path, size,
/// and live `fs::metadata(&binary_path).modified()` timestamp.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlacklistEntry {
    pub plugin_path: PathBuf,
    pub binary_path: PathBuf,
    pub binary_size: u64,
    pub modified_nanos: u128,
    pub reason: String,
}

/// Persistent VST3 crash/timeout blacklist (`vst3-blacklist.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Vst3Blacklist {
    pub version: u32,
    pub entries: Vec<BlacklistEntry>,
}

impl Default for Vst3Blacklist {
    fn default() -> Self {
        Self { version: 1, entries: Vec::new() }
    }
}

impl Vst3Blacklist {
    /// Loads a persisted blacklist from `path`, returning an empty list if missing or invalid.
    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self::default();
        };
        serde_json::from_slice::<Self>(&bytes).ok().filter(|b| b.version == 1).unwrap_or_default()
    }

    /// Saves the blacklist atomically to `path`.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        dawsu_foundation::safe_write::write_new(path, &bytes).map_err(|e| e.to_string())
    }

    /// Returns the matching blacklist entry when `plugin_path`'s current inner binary matches
    /// the recorded canonical path, byte size, and live modification timestamp.
    pub fn is_blocked(&self, plugin_path: &Path) -> Option<&BlacklistEntry> {
        let (binary_path, size, mtime) = binary_fingerprint(plugin_path)?;
        self.entries.iter().find(|entry| entry.binary_path == binary_path && entry.binary_size == size && entry.modified_nanos == mtime)
    }

    /// Records (or updates) a failure entry keyed on `plugin_path`'s inner binary.
    pub fn record_failure(&mut self, plugin_path: &Path, reason: String) {
        let Some((binary_path, binary_size, modified_nanos)) = binary_fingerprint(plugin_path) else {
            return;
        };
        self.entries.retain(|entry| entry.binary_path != binary_path);
        self.entries.push(BlacklistEntry { plugin_path: plugin_path.to_path_buf(), binary_path, binary_size, modified_nanos, reason });
    }
}

/// One plug-in file's scan answer, keyed like [`BlacklistEntry`] on its inner binary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanCacheEntry {
    pub plugin_path: PathBuf,
    pub binary_path: PathBuf,
    pub binary_size: u64,
    pub modified_nanos: u128,
    pub plugins: Vec<Vst3PluginInfo>,
}

/// Persistent per-plug-in scan cache (`vst3-scan-cache.json`): a known plug-in is listed at
/// start without a scan and is scanned again only when its inner binary's size or mtime changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vst3ScanCache {
    pub version: u32,
    pub entries: Vec<ScanCacheEntry>,
}

impl Default for Vst3ScanCache {
    fn default() -> Self {
        Self { version: 1, entries: Vec::new() }
    }
}

impl Vst3ScanCache {
    /// Loads the cache from `path`, or an empty cache if it is missing or invalid.
    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self::default();
        };
        serde_json::from_slice::<Self>(&bytes).ok().filter(|c| c.version == 1).unwrap_or_default()
    }

    /// Saves the cache atomically to `path`.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        dawsu_foundation::safe_write::write_new(path, &bytes).map_err(|e| e.to_string())
    }

    /// The cached classes of `plugin_path` when its inner binary is unchanged on disk.
    pub fn lookup(&self, plugin_path: &Path) -> Option<&[Vst3PluginInfo]> {
        let (binary_path, size, mtime) = binary_fingerprint(plugin_path)?;
        self.entries.iter().find(|e| e.binary_path == binary_path && e.binary_size == size && e.modified_nanos == mtime).map(|e| e.plugins.as_slice())
    }

    /// Stores `plugins` for `plugin_path`, replacing any entry for the same inner binary.
    /// Returns `false` (and stores nothing) when the plug-in has no readable binary.
    pub fn insert(&mut self, plugin_path: &Path, plugins: Vec<Vst3PluginInfo>) -> bool {
        let Some((binary_path, binary_size, modified_nanos)) = binary_fingerprint(plugin_path) else {
            return false;
        };
        self.entries.retain(|e| e.binary_path != binary_path);
        self.entries.push(ScanCacheEntry { plugin_path: plugin_path.to_path_buf(), binary_path, binary_size, modified_nanos, plugins });
        true
    }

    /// Keeps only the plug-ins whose path passes `keep`. Returns whether one was taken out.
    pub fn retain(&mut self, keep: impl Fn(&Path) -> bool) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| keep(&e.plugin_path));
        self.entries.len() != before
    }

    /// Every cached class, without touching the disk (the list shown at start).
    pub fn plugins(&self) -> Vec<Vst3PluginInfo> {
        self.entries.iter().flat_map(|e| e.plugins.iter().cloned()).collect()
    }
}

/// Where one picked plug-in's classes came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SingleScanSource {
    Cache,
    ModuleInfo,
    Sidecar,
}

/// Scans exactly one plug-in: the cache when its binary is unchanged, else verified
/// `moduleinfo.json`, else `sidecar` (called for `plugin_path` only). Fresh answers go into `cache`.
pub fn scan_one_cached(
    plugin_path: &Path,
    cache: &mut Vst3ScanCache,
    sidecar: impl FnOnce(&Path) -> Result<Vec<Vst3PluginInfo>, ScanError>,
) -> Result<(Vec<Vst3PluginInfo>, SingleScanSource), ScanError> {
    if resolve_vst3_binary(plugin_path).is_none() {
        return Err(ScanError::HostReported("No compatible platform binary found in this VST3.".to_string()));
    }
    if let Some(found) = cache.lookup(plugin_path) {
        return Ok((found.to_vec(), SingleScanSource::Cache));
    }
    let (found, source) = match try_scan_moduleinfo(plugin_path) {
        Some(found) => (found, SingleScanSource::ModuleInfo),
        None => (sidecar(plugin_path)?, SingleScanSource::Sidecar),
    };
    cache.insert(plugin_path, found.clone());
    Ok((found, source))
}

/// Maps a file picked inside a bundle (`X.vst3\Contents\x86_64-win\X.vst3`) to the bundle
/// folder, so a picked plug-in matches the path a folder scan finds. Other paths stay as they are.
pub fn normalize_picked_vst3(path: &Path) -> PathBuf {
    path.ancestors().skip(1).find(|a| is_vst3_path(a) && a.join("Contents").is_dir()).map_or_else(|| path.to_path_buf(), Path::to_path_buf)
}

/// Normalizes a 32-hex-digit UID string (stripping braces, hyphens, and whitespace)
/// into uppercase 32-character canonical hex.
pub fn canonicalize_vst3_uid(raw: &str) -> Option<String> {
    let hex: String = raw.chars().filter(|c| !c.is_ascii_whitespace() && *c != '-' && *c != '{' && *c != '}').collect();
    if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(hex.to_ascii_uppercase())
}

/// Formats 16 raw TUID bytes as an uppercase 32-character canonical hex string.
pub fn tuid_bytes_to_canonical_hex(bytes: &[u8; 16]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(32);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn hex_to_16_bytes(hex: &str) -> Option<[u8; 16]> {
    let clean = canonicalize_vst3_uid(hex)?;
    let mut bytes = [0u8; 16];
    for (i, byte) in bytes.iter_mut().enumerate() {
        let pair = &clean[i * 2..i * 2 + 2];
        *byte = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(bytes)
}

/// Converts a legacy Windows COM-formatted `VST3::UID::toString(true)` hex string into
/// canonical raw-byte `VST3::UID::toString(false)` hex, or back, by byte-swapping the LE `GUID`
/// header fields (`Data1`, `Data2`, `Data3`).
pub fn swap_guid_byte_order(hex: &str) -> Option<String> {
    let mut bytes = hex_to_16_bytes(hex)?;
    bytes[0..4].reverse();
    bytes[4..6].reverse();
    bytes[6..8].reverse();
    Some(tuid_bytes_to_canonical_hex(&bytes))
}

/// Compares two VST3 UIDs across canonical raw-byte and legacy Windows COM GUID orderings.
pub fn uids_equivalent(a: &str, b: &str) -> bool {
    let Some(ca) = canonicalize_vst3_uid(a) else {
        return a.trim().eq_ignore_ascii_case(b.trim());
    };
    let Some(cb) = canonicalize_vst3_uid(b) else {
        return false;
    };
    ca == cb || swap_guid_byte_order(&ca).as_deref() == Some(cb.as_str())
}

/// Failure while scanning a VST3 plug-in or parsing `--scan` output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanError {
    SpawnFailed(String),
    HostExited { code: Option<i32>, stderr: String },
    HostReported(String),
    MalformedLine(String),
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SpawnFailed(msg) => write!(f, "failed to launch VST3 host for scan: {msg}"),
            Self::HostExited { code, stderr } => {
                write!(f, "VST3 host exited with {:?}: {}", code, stderr.trim())
            }
            Self::HostReported(msg) => write!(f, "VST3 scan error: {msg}"),
            Self::MalformedLine(line) => write!(f, "malformed --scan output line: {line}"),
        }
    }
}

impl std::error::Error for ScanError {}

/// Standard system and user VST3 search directories for the current OS.
pub fn default_vst3_dirs() -> Vec<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let common = std::env::var_os("CommonProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files\Common Files"));
        let mut dirs = vec![common.join("VST3")];
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            let per_user = PathBuf::from(local_app_data).join("Programs").join("Common").join("VST3");
            if !dirs.iter().any(|d| d.to_string_lossy().eq_ignore_ascii_case(&per_user.to_string_lossy())) {
                dirs.push(per_user);
            }
        }
        dirs
    }

    #[cfg(target_os = "macos")]
    {
        let mut dirs = vec![PathBuf::from("/Library/Audio/Plug-Ins/VST3")];
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join("Library/Audio/Plug-Ins/VST3"));
        }
        dirs
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut dirs = vec![PathBuf::from("/usr/lib/vst3"), PathBuf::from("/usr/local/lib/vst3")];
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".vst3"));
        }
        dirs
    }
}

/// Resolves the inner native binary file inside a `.vst3` bundle for the active OS/architecture
/// (or returns `plugin_path` directly when it is a flat `.vst3` binary file).
pub fn resolve_vst3_binary(plugin_path: &Path) -> Option<PathBuf> {
    if plugin_path.is_file() {
        return Some(plugin_path.to_path_buf());
    }
    if !plugin_path.is_dir() {
        return None;
    }

    let contents = plugin_path.join("Contents");
    let stem = plugin_path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();

    #[cfg(target_os = "windows")]
    let arch_dirs: &[&str] = {
        #[cfg(target_arch = "x86_64")]
        {
            &["x86_64-win"]
        }
        #[cfg(target_arch = "aarch64")]
        {
            &["arm64-win", "arm64ec-win"]
        }
        #[cfg(target_arch = "x86")]
        {
            &["x86-win"]
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "x86")))]
        {
            &[]
        }
    };

    #[cfg(target_os = "macos")]
    {
        let mac_dir = contents.join("MacOS");
        if mac_dir.is_dir() {
            if !stem.is_empty() {
                let exact = mac_dir.join(stem);
                if exact.is_file() {
                    return Some(exact);
                }
            }
            if let Ok(entries) = fs::read_dir(&mac_dir) {
                for entry in entries.flatten() {
                    if entry.file_type().is_ok_and(|ft| ft.is_file()) {
                        return Some(entry.path());
                    }
                }
            }
        }
        None
    }

    #[cfg(target_os = "windows")]
    {
        for sub in arch_dirs {
            let dir = contents.join(sub);
            if !dir.is_dir() {
                continue;
            }
            if !stem.is_empty() {
                let exact = dir.join(format!("{stem}.vst3"));
                if exact.is_file() {
                    return Some(exact);
                }
            }
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if entry.file_type().is_ok_and(|ft| ft.is_file())
                        && path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("vst3"))
                    {
                        return Some(path);
                    }
                }
            }
        }
        None
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x86_64-linux",
            "aarch64" => "aarch64-linux",
            "x86" => "i386-linux",
            other => other,
        };
        let dir = contents.join(arch);
        if dir.is_dir() {
            if !stem.is_empty() {
                let exact = dir.join(format!("{stem}.so"));
                if exact.is_file() {
                    return Some(exact);
                }
            }
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if entry.file_type().is_ok_and(|ft| ft.is_file()) && path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("so"))
                    {
                        return Some(path);
                    }
                }
            }
        }
        None
    }
}

/// Computes `(canonical_binary_path, file_size_bytes, live_modified_nanos)` for the inner
/// native binary inside `plugin_path`. Uses `fs::metadata(&path)` (never stale `DirEntry`).
pub fn binary_fingerprint(plugin_path: &Path) -> Option<(PathBuf, u64, u128)> {
    let binary_path = resolve_vst3_binary(plugin_path)?;
    let meta = fs::metadata(&binary_path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let canonical = fs::canonicalize(&binary_path).unwrap_or(binary_path);
    let modified_nanos = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    Some((canonical, meta.len(), modified_nanos))
}

/// Fast, zero-process metadata pre-scan using Steinberg's `moduleinfo.json`.
///
/// Always verifies that the current platform/architecture binary exists inside `plugin_path`
/// before trusting `moduleinfo.json`, inherits `Factory Info.Vendor` for classes without an
/// explicit `Vendor`, and filters to `Audio Module Class` entries with `Instrument` or `Fx`.
pub fn try_scan_moduleinfo(plugin_path: &Path) -> Option<Vec<Vst3PluginInfo>> {
    resolve_vst3_binary(plugin_path)?;
    let candidates = [plugin_path.join("Contents").join("Resources").join("moduleinfo.json"), plugin_path.join("Contents").join("moduleinfo.json")];
    let info_path = candidates.into_iter().find(|p| p.is_file())?;
    let meta = fs::metadata(&info_path).ok()?;
    if meta.len() > MAX_MODULEINFO_BYTES {
        return None;
    }
    let raw = fs::read_to_string(&info_path).ok()?;
    let root: serde_json::Value = serde_json::from_str(&raw).ok()?;

    let factory_vendor = root.get("Factory Info").and_then(|f| f.get("Vendor")).and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
    let classes = root.get("Classes")?.as_array()?;

    let mut plugins = Vec::new();
    for class in classes {
        let obj = class.as_object()?;
        let category = obj.get("Category").and_then(|v| v.as_str()).unwrap_or("");
        if category != "Audio Module Class" {
            continue;
        }
        let raw_cid = obj.get("CID").and_then(|v| v.as_str())?;
        let uid = canonicalize_vst3_uid(raw_cid)?;
        let name = obj.get("Name").and_then(|v| v.as_str())?.trim();
        if name.is_empty() {
            return None;
        }
        let vendor = obj.get("Vendor").and_then(|v| v.as_str()).map(str::trim).filter(|v| !v.is_empty()).unwrap_or(factory_vendor);

        let (is_instrument, is_effect) = match obj.get("Sub Categories") {
            Some(serde_json::Value::Array(items)) => {
                let mut inst = false;
                let mut fx = false;
                for item in items {
                    if let Some(tok) = item.as_str() {
                        if tok.trim().eq_ignore_ascii_case("Instrument") {
                            inst = true;
                        }
                        if tok.trim().eq_ignore_ascii_case("Fx") {
                            fx = true;
                        }
                    }
                }
                (inst, fx)
            }
            Some(serde_json::Value::String(text)) => (has_subcategory(text, "Instrument"), has_subcategory(text, "Fx")),
            _ => (false, false),
        };
        if !is_instrument && !is_effect {
            continue;
        }
        plugins.push(Vst3PluginInfo { path: plugin_path.to_path_buf(), uid, name: name.to_string(), vendor: vendor.to_string(), is_instrument, is_effect });
    }

    Some(plugins)
}

/// Lightweight entry for an installed `.vst3` bundle/file discovered directly from disk
/// without spawning the sidecar host (mirrors v3.1.4's `Vst3Picker.Installed()`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledVst3 {
    pub label: String,
    pub path: PathBuf,
}

/// Lists installed `.vst3` plug-ins under the platform's default VST3 folders without launching
/// any plug-in binaries. Disambiguates duplicate filenames with their relative path.
pub fn list_installed_vst3() -> Vec<InstalledVst3> {
    list_installed_vst3_in(&default_vst3_dirs())
}

/// Lists installed `.vst3` plug-ins under `roots` without launching any plug-in binaries.
pub fn list_installed_vst3_in(roots: &[PathBuf]) -> Vec<InstalledVst3> {
    let paths = discover_vst3_paths_in(roots);
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let entries: Vec<(String, PathBuf)> = paths
        .into_iter()
        .map(|path| {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("VST3").to_string();
            *counts.entry(stem.to_lowercase()).or_insert(0) += 1;
            (stem, path)
        })
        .collect();

    let mut result: Vec<InstalledVst3> = entries
        .into_iter()
        .map(|(stem, path)| {
            let label = if counts.get(&stem.to_lowercase()).copied().unwrap_or(0) > 1 {
                let rel = roots
                    .iter()
                    .find_map(|root| path.strip_prefix(root).ok())
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                format!("{stem} — {rel}")
            } else {
                stem
            };
            InstalledVst3 { label, path }
        })
        .collect();

    result.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()).then_with(|| a.path.cmp(&b.path)));
    result
}

/// Discovers `.vst3` plug-in paths across the platform's default VST3 folders.
pub fn discover_vst3_paths() -> Vec<PathBuf> {
    discover_vst3_paths_in(&default_vst3_dirs())
}

/// Discovers `.vst3` bundles and flat `.vst3` files under `roots`.
///
/// Once a directory entry has a `.vst3` extension (case-insensitive), it is recorded
/// as a plug-in and never recursed into, so nested binaries such as
/// `Plugin.vst3/Contents/x86_64-win/Plugin.vst3` are skipped.
pub fn discover_vst3_paths_in(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = BTreeSet::new();
    for root in roots {
        if root.is_dir() {
            walk_dir(root, &mut found);
        }
    }
    found.into_iter().collect()
}

fn walk_dir(dir: &Path, found: &mut BTreeSet<PathBuf>) {
    walk_dir_depth(dir, found, 16);
}

fn walk_dir_depth(dir: &Path, found: &mut BTreeSet<PathBuf>, depth: usize) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if is_vst3_path(&path) {
            found.insert(path);
            // Never recurse inside a .vst3 bundle directory.
            continue;
        }
        if entry.file_type().is_ok_and(|ft| ft.is_dir() && !ft.is_symlink()) {
            walk_dir_depth(&path, found, depth - 1);
        }
    }
}

fn is_vst3_path(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("vst3"))
}

/// Parses a single stdout line from `dawsu_vst3_host --scan`.
///
/// Expected class format: `CLASS\t<uid>\t<name>\t<vendor>\t<subcategories>`
pub fn parse_scan_line(plugin_path: &Path, raw_line: &str) -> Result<Option<Vst3PluginInfo>, ScanError> {
    let line = raw_line.trim_end_matches(['\r', '\n']);
    if line.is_empty() {
        return Ok(None);
    }
    if let Some(msg) = line.strip_prefix("ERROR\t") {
        return Err(ScanError::HostReported(msg.to_string()));
    }
    let Some(rest) = line.strip_prefix("CLASS\t") else {
        return Ok(None);
    };
    let parts: Vec<&str> = rest.split('\t').collect();
    if parts.len() != 4 {
        return Err(ScanError::MalformedLine(line.to_string()));
    }
    let uid = parts[0].trim();
    let name = parts[1].trim();
    let vendor = parts[2].trim();
    let subcategories = parts[3].trim();
    if uid.is_empty() || name.is_empty() {
        return Err(ScanError::MalformedLine(line.to_string()));
    }

    let is_instrument = has_subcategory(subcategories, "Instrument");
    let is_effect = has_subcategory(subcategories, "Fx");

    Ok(Some(Vst3PluginInfo {
        path: plugin_path.to_path_buf(),
        uid: uid.to_string(),
        name: name.to_string(),
        vendor: vendor.to_string(),
        is_instrument,
        is_effect,
    }))
}

fn has_subcategory(subcategories: &str, needle: &str) -> bool {
    subcategories.split('|').any(|token| token.trim().eq_ignore_ascii_case(needle))
}

/// Parses the full stdout of `dawsu_vst3_host --scan <plugin.vst3>`.
pub fn parse_scan_output(plugin_path: &Path, stdout: &str) -> Result<Vec<Vst3PluginInfo>, ScanError> {
    let mut plugins = Vec::new();
    for line in stdout.lines() {
        if let Some(info) = parse_scan_line(plugin_path, line)? {
            plugins.push(info);
        }
    }
    Ok(plugins)
}

/// The output of a scanner, read on its own thread. A helper that the plug-in started can keep the
/// pipe open after the scanner ended, so nobody joins that thread: it ends with the helper.
struct PipeCapture {
    bytes: Arc<Mutex<Vec<u8>>>,
    done: mpsc::Receiver<()>,
}

impl PipeCapture {
    fn start<R: Read + Send + 'static>(pipe: Option<R>) -> Self {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let (sender, done) = mpsc::channel();
        let out = Arc::clone(&bytes);
        std::thread::spawn(move || {
            if let Some(pipe) = pipe {
                read_capped_pipe(pipe, &out);
            }
            let _ = sender.send(());
        });
        Self { bytes, done }
    }

    /// Everything when the pipe closes before `deadline`, otherwise what has arrived by then.
    fn take(self, deadline: Instant) -> Vec<u8> {
        let _ = self.done.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        std::mem::take(&mut *self.bytes.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

fn read_capped_pipe<R: Read>(mut reader: R, out: &Mutex<Vec<u8>>) {
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let mut out = out.lock().unwrap_or_else(PoisonError::into_inner);
                if out.len() < MAX_PIPE_CAPTURE_BYTES {
                    let take = n.min(MAX_PIPE_CAPTURE_BYTES - out.len());
                    out.extend_from_slice(&buf[..take]);
                }
            }
        }
    }
}

/// Invokes `host_executable --scan <plugin_path>` and parses the reported classes,
/// draining stdout/stderr concurrently on reader threads so verbose plug-ins never deadlock
/// OS pipe buffers, and enforcing a 10-second timeout.
pub fn scan_plugin(host_executable: &Path, plugin_path: &Path) -> Result<Vec<Vst3PluginInfo>, ScanError> {
    scan_plugin_with_timeout(host_executable, plugin_path, std::time::Duration::from_secs(10))
}

/// [`scan_plugin`] with its own time limit: a plug-in the user picked by hand may take longer
/// (large sample players load slowly the first time).
pub fn scan_plugin_with_timeout(host_executable: &Path, plugin_path: &Path, timeout: std::time::Duration) -> Result<Vec<Vst3PluginInfo>, ScanError> {
    use std::process::Stdio;

    let mut child = Command::new(host_executable)
        .arg("--scan")
        .arg(plugin_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| ScanError::SpawnFailed(err.to_string()))?;

    let stdout_capture = PipeCapture::start(child.stdout.take());
    let stderr_capture = PipeCapture::start(child.stderr.take());

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(ScanError::HostReported(format!("Plugin scan timed out after {} seconds.", timeout.as_secs())));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ScanError::SpawnFailed(err.to_string()));
            }
        }
    };

    let grace = Instant::now() + PIPE_GRACE;
    let stdout_bytes = stdout_capture.take(grace);
    let stderr_bytes = stderr_capture.take(grace);

    let stdout = String::from_utf8_lossy(&stdout_bytes);
    let parsed = parse_scan_output(plugin_path, &stdout)?;
    if !status.success() {
        return Err(ScanError::HostExited { code: status.code(), stderr: String::from_utf8_lossy(&stderr_bytes).into_owned() });
    }
    Ok(parsed)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-audio-instruments/unit/scanner.rs"]
mod tests;
