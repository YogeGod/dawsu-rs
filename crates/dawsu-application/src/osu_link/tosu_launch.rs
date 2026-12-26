//! Background auto-discovery and auto-launch of `tosu.exe` when `osu!stable` Live Sync turns on.
//!
//! Never blocks the 60 Hz UI thread: probing `127.0.0.1:<port>`, locating `tosu.exe`, and
//! spawning it run on a background worker thread. Only a `tosu` child spawned by dawsu! itself
//! is terminated when Live Sync is disabled or dawsu! exits.

use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub(crate) enum TosuLaunchOutcome {
    /// `tosu` was already listening on `127.0.0.1:<port>`.
    AlreadyRunning,
    /// `dawsu!` spawned `tosu.exe` cleanly; keep the `Child` to terminate on disable/exit.
    Spawned { path: PathBuf, child: Child },
    /// `tosu.exe` could not be located automatically (UI offers a `Locate tosu.exe…` picker).
    NotFound,
    /// `tosu.exe` was found at `path` but spawning failed.
    Failed(String),
}

pub(crate) fn is_tosu_listening(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok()
}

/// Ensures `tosu` is running on `127.0.0.1:<port>`: returns immediately if already listening,
/// otherwise searches known locations and spawns `tosu.exe` silently in the background.
pub(crate) fn ensure_tosu_running(port: u16, saved_path: Option<&Path>, data_root: &Path, cancel: &AtomicBool) -> TosuLaunchOutcome {
    if cancel.load(Ordering::Acquire) || is_tosu_listening(port) {
        return TosuLaunchOutcome::AlreadyRunning;
    }
    let Some(exe) = find_tosu_executable(saved_path, data_root) else {
        return TosuLaunchOutcome::NotFound;
    };
    if cancel.load(Ordering::Acquire) {
        return TosuLaunchOutcome::AlreadyRunning;
    }
    match spawn_tosu(&exe) {
        Ok(child) => TosuLaunchOutcome::Spawned { path: exe, child },
        Err(err) => TosuLaunchOutcome::Failed(err),
    }
}

/// Locates `tosu.exe` (Windows) or `tosu` across saved path, app/data folders, `PATH`, and
/// shallow common user/drive directories.
pub(crate) fn find_tosu_executable(saved_path: Option<&Path>, data_root: &Path) -> Option<PathBuf> {
    if let Some(p) = saved_path
        && is_tosu_binary(p)
    {
        return Some(p.to_path_buf());
    }

    let bin_name = if cfg!(windows) { "tosu.exe" } else { "tosu" };

    // 1. Sibling / bundled beside dawsu executable or inside data_root/tosu.
    if let Ok(cur_exe) = std::env::current_exe()
        && let Some(dir) = cur_exe.parent()
    {
        for rel in [bin_name, "tosu/tosu.exe", "tosu/tosu"] {
            let cand = dir.join(rel);
            if is_tosu_binary(&cand) {
                return Some(cand);
            }
        }
    }
    let data_cand = data_root.join("tosu").join(bin_name);
    if is_tosu_binary(&data_cand) {
        return Some(data_cand);
    }

    // 2. PATH environment variable.
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(bin_name);
            if is_tosu_binary(&cand) {
                return Some(cand);
            }
        }
    }

    // 3. Common user & top-level drive install folders (shallow depth <= 2, NTFS-safe file_type).
    #[cfg(windows)]
    {
        let mut roots: Vec<PathBuf> = Vec::new();
        for env_key in ["LOCALAPPDATA", "APPDATA"] {
            if let Some(v) = std::env::var_os(env_key) {
                roots.push(PathBuf::from(v));
            }
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let home = PathBuf::from(profile);
            roots.push(home.join("Desktop"));
            roots.push(home.join("Downloads"));
            roots.push(home.join("Documents"));
        }
        for drive in ['C', 'D', 'E', 'F', 'G'] {
            let root = PathBuf::from(format!("{drive}:\\"));
            if root.is_dir() {
                roots.push(root);
            }
        }
        for root in roots {
            if let Some(found) = find_tosu_in_root(&root, bin_name) {
                return Some(found);
            }
        }
    }

    None
}

#[cfg(windows)]
fn find_tosu_in_root(root: &Path, bin_name: &str) -> Option<PathBuf> {
    let direct = root.join(bin_name);
    if is_tosu_binary(&direct) {
        return Some(direct);
    }
    let entries = std::fs::read_dir(root).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|ft| ft.is_dir()))
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.to_ascii_lowercase().contains("tosu")))
        .map(|e| e.path())
        .collect();
    // Prefer higher version folders first (e.g. `tosu-windows-v4.26.2` over older copies).
    let name = |dir: &Path| dir.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    dirs.sort_by(|a, b| dawsu_foundation::natural_cmp(&name(b), &name(a)));
    for dir in dirs {
        let cand = dir.join(bin_name);
        if is_tosu_binary(&cand) {
            return Some(cand);
        }
    }
    None
}

pub(crate) fn is_tosu_binary(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if cfg!(windows) { name.eq_ignore_ascii_case("tosu.exe") } else { name == "tosu" }
}

fn spawn_tosu(exe: &Path) -> Result<Child, String> {
    let mut cmd = Command::new(exe);
    if let Some(parent) = exe.parent() {
        cmd.current_dir(parent);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW keeps tosu running quietly in the background without popping a console.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(|err| format!("Could not launch {}: {err}", exe.display()))
}

impl crate::Application {
    /// Saves a user-chosen `tosu.exe` path and launches it immediately if Live Sync is active.
    pub fn set_live_sync_tosu_path(&mut self, path: PathBuf) {
        if !is_tosu_binary(&path) {
            self.plugins.live_sync.last_error = Some("Choose a valid tosu.exe executable.".into());
            self.plugins.live_sync.bump_coarse_revision();
            self.bump_view_revision();
            return;
        }
        self.shell.preferences.live_sync_tosu_path = Some(path);
        self.plugins.live_sync.tosu_not_found = false;
        self.plugins.live_sync.tosu_launch_attempted = false;
        self.plugins.live_sync.last_error = None;
        self.plugins.live_sync.bump_coarse_revision();
        self.save_preferences();
        if self.live_sync_runs() && self.plugins.live_sync.spawned_tosu.is_none() {
            self.spawn_tosu_auto_launch();
        }
    }

    pub(crate) fn spawn_tosu_auto_launch(&mut self) {
        if self.plugins.live_sync.tosu_launch_job.is_some() || self.plugins.live_sync.spawned_tosu.is_some() {
            return;
        }
        let key = dawsu_media_pool::normalize_root_key(&self.shell.data_root);
        let isolated = cfg!(test)
            || (key != dawsu_media_pool::normalize_root_key(&crate::data_folder()) && key != dawsu_media_pool::normalize_root_key(&crate::base_data_folder()));
        if isolated {
            return;
        }
        self.plugins.live_sync.tosu_launch_attempted = true;
        let port = if self.shell.preferences.live_sync_port != 0 { self.shell.preferences.live_sync_port } else { dawsu_live_sync::DEFAULT_TOSU_PORT };
        let saved = self.shell.preferences.live_sync_tosu_path.clone();
        let data_root = self.shell.data_root.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        self.plugins.live_sync.tosu_launch_cancel = Some(cancel);
        self.plugins.live_sync.tosu_launch_job = Some(rx);
        let _ = std::thread::Builder::new().name("dawsu-tosu-launch".into()).spawn(move || {
            let outcome = ensure_tosu_running(port, saved.as_deref(), &data_root, &worker_cancel);
            if let Err(std::sync::mpsc::SendError(TosuLaunchOutcome::Spawned { mut child, .. })) = tx.send(outcome) {
                let _ = child.kill();
                let _ = child.wait();
            }
        });
    }

    pub(crate) fn poll_live_sync_tosu_launch(&mut self) {
        let outcome = match self.plugins.live_sync.tosu_launch_job.as_ref().map(std::sync::mpsc::Receiver::try_recv) {
            Some(Ok(o)) => {
                self.plugins.live_sync.tosu_launch_job = None;
                Some(o)
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.plugins.live_sync.tosu_launch_job = None;
                None
            }
            _ => None,
        };
        let Some(outcome) = outcome else { return };
        match outcome {
            TosuLaunchOutcome::AlreadyRunning => {
                self.plugins.live_sync.tosu_not_found = false;
            }
            TosuLaunchOutcome::Spawned { path, child } => {
                self.plugins.live_sync.spawned_tosu = Some(child);
                self.plugins.live_sync.tosu_not_found = false;
                if self.shell.preferences.live_sync_tosu_path.as_ref() != Some(&path) {
                    self.shell.preferences.live_sync_tosu_path = Some(path);
                    self.save_preferences();
                }
            }
            TosuLaunchOutcome::NotFound => {
                self.plugins.live_sync.tosu_not_found = true;
            }
            TosuLaunchOutcome::Failed(err) => {
                self.plugins.live_sync.last_error = Some(err);
            }
        }
        self.plugins.live_sync.bump_coarse_revision();
        self.bump_view_revision();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_tosu_binary_accepts_only_real_tosu_files() {
        let scratch = dawsu_test_support::Scratch::new("tosu-launch-bin");
        let valid_name = if cfg!(windows) { "tosu.exe" } else { "tosu" };
        let good = scratch.path(valid_name);
        std::fs::write(&good, b"").unwrap();
        let wrong = scratch.path("other.exe");
        std::fs::write(&wrong, b"").unwrap();
        let dir = scratch.path("tosu_dir");
        std::fs::create_dir_all(&dir).unwrap();

        assert!(is_tosu_binary(&good));
        assert!(!is_tosu_binary(&wrong));
        assert!(!is_tosu_binary(&dir));
        assert!(!is_tosu_binary(&scratch.path("missing.exe")));
    }

    #[cfg(windows)]
    #[test]
    fn the_newest_tosu_folder_is_found_first() {
        let scratch = dawsu_test_support::Scratch::new("tosu-launch-newest");
        for folder in ["tosu-windows-v4.9.0", "tosu-windows-v4.26.2"] {
            std::fs::create_dir(scratch.path(folder)).unwrap();
            std::fs::write(scratch.path(folder).join("tosu.exe"), b"").unwrap();
        }
        assert_eq!(find_tosu_in_root(scratch.dir(), "tosu.exe"), Some(scratch.path("tosu-windows-v4.26.2").join("tosu.exe")));
    }
}
