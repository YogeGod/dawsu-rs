use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use crate::download::verify_file_sha256;
use crate::release::ParsedRelease;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePackageKind {
    Installer,
    PortableZip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedDownload {
    pub version: String,
    pub path: PathBuf,
    pub expected_sha256: String,
    pub kind: UpdatePackageKind,
}

/// Returns `true` when the running executable appears to be a portable ZIP install rather than an
/// Inno Setup installation (e.g. `portable.marker` exists next to the exe or no `unins000.exe`
/// uninstaller is present in the exe directory and it is outside Program Files).
pub(super) fn is_portable_install(exe_path: &Path) -> bool {
    let Some(dir) = exe_path.parent() else {
        return false;
    };
    if dir.join("portable.marker").is_file() {
        return true;
    }
    if is_installed_copy_at(exe_path) {
        return false;
    }
    let dir_lower = dir.to_string_lossy().to_ascii_lowercase();
    !dir_lower.contains("\\program files") && !dir_lower.contains("/applications")
}

/// Validates a portable ZIP archive's Central Directory in pure Rust (zero extra crates):
/// verifies valid ZIP signatures, enforces the flat-archive safety rule (no `..`, no drive/root
/// prefixes, no backslashes escaping the install root, no Unix symlinks), and rejects ZIP64.
pub(super) fn validate_flat_portable_zip(bytes: &[u8]) -> Result<Vec<String>, String> {
    if bytes.len() < 22 || &bytes[0..4] != b"PK\x03\x04" {
        return Err("Portable update archive is not a valid ZIP file.".into());
    }
    // Locate End of Central Directory (EOCD) signature 0x06054b50 scanning backward.
    let search_start = bytes.len().saturating_sub(65_557);
    let eocd_pos = (search_start..=bytes.len() - 22)
        .rev()
        .find(|&i| &bytes[i..i + 4] == b"PK\x05\x06")
        .ok_or("Portable ZIP is missing End of Central Directory record.")?;
    let raw_entries = u16::from_le_bytes([bytes[eocd_pos + 10], bytes[eocd_pos + 11]]);
    let raw_cd_size = u32::from_le_bytes([
        bytes[eocd_pos + 12],
        bytes[eocd_pos + 13],
        bytes[eocd_pos + 14],
        bytes[eocd_pos + 15],
    ]);
    let raw_cd_offset = u32::from_le_bytes([
        bytes[eocd_pos + 16],
        bytes[eocd_pos + 17],
        bytes[eocd_pos + 18],
        bytes[eocd_pos + 19],
    ]);
    if raw_entries == u16::MAX || raw_cd_size == u32::MAX || raw_cd_offset == u32::MAX {
        return Err("ZIP64 portable update archives are not supported.".into());
    }
    let entry_count = raw_entries as usize;
    let cd_size = raw_cd_size as usize;
    let cd_offset = raw_cd_offset as usize;
    if cd_offset.saturating_add(cd_size) > eocd_pos || entry_count == 0 {
        return Err("Portable ZIP has an invalid or empty Central Directory.".into());
    }

    let mut pos = cd_offset;
    let end = cd_offset + cd_size;
    let mut names = Vec::with_capacity(entry_count);
    for _ in 0..entry_count {
        if pos + 46 > end || &bytes[pos..pos + 4] != b"PK\x01\x02" {
            return Err("Corrupt entry in portable ZIP Central Directory.".into());
        }
        let version_made_by_os = bytes[pos + 5];
        let ext_attr = u32::from_le_bytes([
            bytes[pos + 38],
            bytes[pos + 39],
            bytes[pos + 40],
            bytes[pos + 41],
        ]);
        if version_made_by_os == 3 && ((ext_attr >> 16) & 0o170000) == 0o120000 {
            return Err("Unsafe symlink entry inside portable ZIP.".into());
        }
        let name_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[pos + 30], bytes[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[pos + 32], bytes[pos + 33]]) as usize;
        let name_start = pos + 46;
        let name_end = name_start + name_len;
        if name_end > end {
            return Err("Truncated filename in portable ZIP.".into());
        }
        let name = std::str::from_utf8(&bytes[name_start..name_end])
            .map_err(|_| "Non-UTF-8 filename in portable ZIP.")?;
        if name.is_empty()
            || name.starts_with('/')
            || name.starts_with('\\')
            || name.contains(':')
            || name.contains("..")
            || name.contains('\\')
            || name.contains('\0')
        {
            return Err(format!("Unsafe path inside portable ZIP: {name}"));
        }
        // Flat-archive rule: entries must not be nested more than 1 subfolder deep.
        if name.matches('/').count() > 1 {
            return Err(format!("Unexpected deep nesting in portable ZIP: {name}"));
        }
        names.push(name.to_owned());
        pos = name_end + extra_len + comment_len;
    }
    if pos != end {
        return Err("Portable ZIP Central Directory size mismatch.".into());
    }
    Ok(names)
}

#[derive(Default)]
struct UpdaterInner {
    last_release: Option<ParsedRelease>,
    verified_download: Option<VerifiedDownload>,
    armed_for_exit: bool,
}

/// Holds the last Rust-fetched release, the SHA-256-verified download, and whether it is armed
/// to launch when the main window finishes closing.
#[derive(Default)]
pub struct StagedUpdate(Mutex<UpdaterInner>);

impl StagedUpdate {
    pub fn record_release(&self, release: ParsedRelease) {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.last_release = Some(release);
    }

    pub fn last_release(&self) -> Option<ParsedRelease> {
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.last_release.clone()
    }

    pub fn record_download(&self, download: VerifiedDownload) {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.verified_download = Some(download);
        guard.armed_for_exit = false;
    }

    pub fn arm_verified_download(&self, data_root: &Path) -> Result<VerifiedDownload, String> {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(download) = guard.verified_download.clone() else {
            return Err("No verified update has been downloaded yet.".into());
        };
        validate_staged_installer_path(data_root, &download.path)?;
        guard.armed_for_exit = true;
        Ok(download)
    }

    pub fn clear(&self) {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.armed_for_exit = false;
    }

    pub fn take_armed(&self) -> Option<VerifiedDownload> {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.armed_for_exit {
            return None;
        }
        guard.armed_for_exit = false;
        guard.verified_download.take()
    }

    /// Re-verifies the armed installer's path and SHA-256 on disk right before launching it.
    pub fn launch_if_staged(&self, data_root: &Path) {
        let Some(download) = self.take_armed() else {
            return;
        };
        let verified_path = match validate_staged_installer_path(data_root, &download.path) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("[dawsu updater] refusing to launch staged update: {e}");
                return;
            }
        };
        if let Err(e) = verify_file_sha256(&verified_path, &download.expected_sha256) {
            eprintln!("[dawsu updater] pre-launch SHA-256 check failed: {e}");
            let _ = fs::remove_file(&verified_path);
            return;
        }
        let launch_res = match download.kind {
            UpdatePackageKind::Installer => spawn_installer(&verified_path),
            UpdatePackageKind::PortableZip => spawn_portable_swap(&verified_path),
        };
        if let Err(e) = launch_res {
            eprintln!("[dawsu updater] failed to launch update: {e}");
        }
    }
}

/// Returns true when the given executable sits inside an installed copy (e.g. Inno Setup
/// `unins*.exe` next to the binary on Windows, or an installed `.app` outside `/Volumes/`
/// on macOS) rather than a portable zip or `target/debug` build.
pub(super) fn is_installed_copy_at(exe_path: &Path) -> bool {
    let Some(dir) = exe_path.parent() else {
        return false;
    };
    if cfg!(target_os = "windows") {
        fs::read_dir(dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                name.starts_with("unins") && name.ends_with(".exe") && entry.path().is_file()
            })
    } else if cfg!(target_os = "macos") {
        let s = exe_path.to_string_lossy();
        !s.starts_with("/Volumes/")
            && !s.contains("/target/")
            && exe_path
                .components()
                .any(|c| c.as_os_str().to_string_lossy().ends_with(".app"))
    } else {
        false
    }
}

pub fn is_installed_copy() -> bool {
    std::env::current_exe()
        .ok()
        .is_some_and(|p| is_installed_copy_at(&p))
}

/// Folder under app data where verified update installers are staged.
pub(super) fn updates_dir(data_root: &Path) -> PathBuf {
    data_root.join("updates")
}

/// Validates that a staged installer path is a real file inside `<data_root>/updates/`.
pub(super) fn validate_staged_installer_path(
    data_root: &Path,
    candidate: &Path,
) -> Result<PathBuf, String> {
    if !candidate.is_file() {
        return Err("Downloaded installer file not found.".into());
    }
    let canon_root = updates_dir(data_root)
        .canonicalize()
        .map_err(|_| "Updates folder does not exist.".to_string())?;
    let canon_file = candidate
        .canonicalize()
        .map_err(|e| format!("Could not resolve installer path: {e}"))?;
    if !canon_file.starts_with(&canon_root) {
        return Err("Refusing to run an installer outside dawsu!'s updates folder.".into());
    }
    Ok(canon_file)
}

#[cfg(any(target_os = "windows", test))]
pub(super) fn installer_launch_args() -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        // Inno Setup silent upgrade: closes dawsu!, updates in place, then relaunches through
        // installer/dawsu.iss's `Relaunch` check on `/relaunch=1`. No /RESTARTAPPLICATIONS: it
        // would override `RestartApplications=no` and let Restart Manager start a second copy.
        &["/SILENT", "/CLOSEAPPLICATIONS", "/relaunch=1"]
    } else {
        &[]
    }
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Formats a staged installer path for Win32 `ShellExecuteW`, stripping any extended-length
/// `\\?\` / `\\?\UNC\` prefix produced by `fs::canonicalize`.
#[cfg(any(target_os = "windows", test))]
pub(super) fn installer_shell_execute_path(installer_path: &Path) -> String {
    strip_unc_prefix(installer_path)
}

fn spawn_installer(installer_path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        // Use Win32 ShellExecuteW so Windows honors the Inno Setup UAC elevation manifest
        // instead of failing with ERROR_ELEVATION_REQUIRED (740) under CreateProcessW.
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: *mut core::ffi::c_void,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        const SW_SHOWNORMAL: i32 = 1;
        let verb = to_wide_null("open");
        let file = to_wide_null(&installer_shell_execute_path(installer_path));
        let params = to_wide_null(&installer_launch_args().join(" "));
        let result = unsafe {
            ShellExecuteW(
                core::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                params.as_ptr(),
                core::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if result <= 32 {
            return Err(format!("ShellExecuteW failed with code {result}."));
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(installer_path)
            .spawn()
            .map_err(|e| format!("Could not open update package: {e}"))?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(installer_path)
            .spawn()
            .map_err(|e| format!("Could not open update package: {e}"))?;
        Ok(())
    }
}

/// Strips Windows extended-length UNC prefixes (`\\?\` / `\\?\UNC\`) before passing paths to
/// Win32 `ShellExecuteW` or external shell helpers like PowerShell `Expand-Archive`.
#[cfg(any(target_os = "windows", test))]
pub(super) fn strip_unc_prefix(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.into_owned()
    }
}

/// Relaunch step of the portable helper. Packages may ship the exe as `dawsu.exe` while the
/// running copy has an older name: start `dawsu.exe` and remove the old exe then. `-ine` is
/// case-insensitive, so a running `DAWSU.EXE` (the same NTFS file) never deletes itself.
#[cfg(any(target_os = "windows", test))]
pub(super) const PORTABLE_RELAUNCH_PS: &str = "$newExe = Join-Path $env:DAWSU_DIR 'dawsu.exe'; \
    if ((Test-Path -LiteralPath $newExe) -and ([IO.Path]::GetFileName($env:DAWSU_EXE) -ine 'dawsu.exe')) \
    { Remove-Item -LiteralPath $env:DAWSU_EXE -Force -ErrorAction SilentlyContinue; Start-Process -FilePath $newExe } \
    else { Start-Process -FilePath $env:DAWSU_EXE }";

/// PowerShell text for the portable update helper: wait for `DAWSU_PID` to exit, extract
/// `DAWSU_ZIP` over `DAWSU_DIR`, then relaunch.
#[cfg(any(target_os = "windows", test))]
pub(super) fn portable_swap_script() -> String {
    format!(
        "$pidToWait = [int]$env:DAWSU_PID; \
        while (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue) {{ Start-Sleep -Milliseconds 200 }}; \
        Start-Sleep -Milliseconds 300; \
        Expand-Archive -LiteralPath $env:DAWSU_ZIP -DestinationPath $env:DAWSU_DIR -Force -ErrorAction Stop; \
        {PORTABLE_RELAUNCH_PS}"
    )
}

/// Spawns a detached helper that waits for this portable process to exit, extracts the verified
/// flat portable ZIP over the portable install directory, and relaunches `dawsu!`.
fn spawn_portable_swap(zip_path: &Path) -> Result<(), String> {
    let exe =
        std::env::current_exe().map_err(|e| format!("Could not resolve running exe path: {e}"))?;
    let install_dir = exe
        .parent()
        .ok_or("Could not resolve portable install directory.")?;
    let pid = std::process::id();
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = portable_swap_script();
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                &script,
            ])
            .env("DAWSU_PID", pid.to_string())
            .env("DAWSU_ZIP", strip_unc_prefix(zip_path))
            .env("DAWSU_DIR", strip_unc_prefix(install_dir))
            .env("DAWSU_EXE", strip_unc_prefix(&exe))
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Could not spawn portable update helper: {e}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let script = format!(
            "while kill -0 {pid} 2>/dev/null; do sleep 0.2; done; unzip -o \"$1\" -d \"$2\" && \"$3\" &"
        );
        Command::new("sh")
            .arg("-c")
            .arg(script)
            .arg("--")
            .arg(zip_path)
            .arg(install_dir)
            .arg(&exe)
            .spawn()
            .map_err(|e| format!("Could not spawn portable update helper: {e}"))?;
        Ok(())
    }
}
