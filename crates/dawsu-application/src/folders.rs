use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    Map,
    Library,
    Project,
    CrashLogs,
}

impl Folder {
    pub fn resolve(self, map: Option<&Path>, library: Option<&Path>, data: &Path) -> Result<PathBuf, String> {
        match self {
            Self::Map => map.and_then(Path::parent).map(Path::to_path_buf).ok_or_else(|| "Open a difficulty first.".into()),
            Self::Project => Ok(data.join("projects")),
            Self::Library => library.map(Path::to_path_buf).ok_or_else(|| "Choose a hitsound library folder first.".into()),
            Self::CrashLogs => Ok(data.to_path_buf()),
        }
    }

    pub fn open(self, folder: &Path) -> Result<(), String> {
        if let Some(label) = match self {
            Self::Project => Some("project folder"),
            Self::CrashLogs => Some("crash log folder"),
            Self::Map | Self::Library => None,
        } {
            std::fs::create_dir_all(folder).map_err(|error| format!("Creating {label} {}: {error}", dawsu_foundation::display_path(folder)))?;
        }
        open_directory(folder)
    }
}

/// Opens an existing directory in the OS file manager without creating it.
/// Strips Windows `\\?\` verbatim prefixes so `explorer.exe` accepts canonical paths.
pub fn open_directory(folder: &Path) -> Result<(), String> {
    if !folder.is_dir() {
        return Err(format!("Folder is unavailable: {}", dawsu_foundation::display_path(folder)));
    }

    // Document::read canonicalizes to a verbatim drive path; Explorer expects a regular drive path.
    #[cfg(target_os = "windows")]
    let (program, argument) = ("explorer.exe", dawsu_foundation::path::plain_os_path(folder));
    #[cfg(target_os = "macos")]
    let (program, argument): (&str, PathBuf) = ("open", folder.into());
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let (program, argument): (&str, PathBuf) = ("xdg-open", folder.into());

    Command::new(program).arg(argument).spawn().map(|_| ()).map_err(|error| format!("Opening folder {}: {error}", dawsu_foundation::display_path(folder)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpLink {
    Wiki,
    Faq,
    BugReport,
}

impl HelpLink {
    pub const fn url(self) -> &'static str {
        match self {
            Self::Wiki => "https://github.com/YogeGod/dawsu-rs/wiki",
            Self::Faq => "https://github.com/YogeGod/dawsu-rs/blob/main/docs/FAQ.md",
            Self::BugReport => "https://github.com/YogeGod/dawsu-rs/issues/new",
        }
    }
}

pub fn validate_external_url(url: &str) -> Result<(), String> {
    let rest = url.strip_prefix("https://").ok_or_else(|| format!("External links must use https://: {url}"))?;
    if rest.is_empty() || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!("Invalid external link URL: {url}"));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn to_wide_null(value: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(value).encode_wide().chain(std::iter::once(0)).collect()
}

/// Opens a validated `https://` URL in the OS default browser.
///
/// # Platform Contract (Windows)
/// On Windows, `ShellExecuteW` delegates to Shell handlers that expect STA COM initialization, so
/// callers must invoke this synchronously on the shell's main UI thread (STA).
pub fn open_external_url(url: &str) -> Result<(), String> {
    validate_external_url(url)?;

    #[cfg(target_os = "windows")]
    {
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
        let target = to_wide_null(url);
        let result = unsafe { ShellExecuteW(core::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), core::ptr::null(), core::ptr::null(), SW_SHOWNORMAL) };
        if result <= 32 {
            return Err(format!("Opening {url} failed with ShellExecuteW code {result}."));
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(url).spawn().map(|_| ()).map_err(|error| format!("Opening {url}: {error}"))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Command::new("xdg-open").arg(url).spawn().map(|_| ()).map_err(|error| format!("Opening {url}: {error}"))
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/folders.rs"]
mod tests;
