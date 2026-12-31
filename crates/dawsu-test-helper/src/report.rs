//! Public beta reports (plan `2026-12-12-public-beta-helper`, task 5): a bug or an idea, written
//! by the tester, with the app version, the system and the recent log when the tester keeps them
//! ticked. Nothing here uploads anything: the report becomes a zip file on disk, text for the
//! clipboard, or a prefilled GitHub issue link the tester opens in the browser. Sending to GitHub
//! is in `send.rs`, started only by the tester's click.
//!
//! Every output (preview, zip, clipboard, link) comes from one [`Report`] after [`Report::redacted`],
//! so the tester sees exactly what goes out, with the Windows user name taken out of it.

use dawsu_foundation::safe_write;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

/// Where a new issue is written (the tester's browser opens it; nothing is sent from the app).
pub const ISSUES_URL: &str = "https://github.com/YogeGod/dawsu-rs/issues/new";
/// Browsers and GitHub refuse very long links; above this the log and then the text are cut.
pub const URL_CAP: usize = 8_000;
/// How many of the log's last lines go in.
pub const LOG_LINES: usize = 200;
/// What replaces the Windows user name.
pub const USER_MARK: &str = "<user>";
const CUT_NOTE: &str = "… (cut here: the full text is in the zip file)";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Bug,
    Idea,
}

impl Kind {
    /// The word in file names and the issue title.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Bug => "bug",
            Kind::Idea => "idea",
        }
    }

    /// The GitHub label of the issue (owner, 2026-12-12: "bug" or "idea").
    pub fn label(self) -> &'static str {
        match self {
            Kind::Bug => "bug",
            Kind::Idea => "idea",
        }
    }

    fn heading(self) -> &'static str {
        match self {
            Kind::Bug => "What happened",
            Kind::Idea => "The idea",
        }
    }
}

/// One report. `None` is an item the tester left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub kind: Kind,
    pub text: String,
    pub version: Option<String>,
    pub system: Option<String>,
    pub log: Option<String>,
    /// The window's picture as PNG, for the zip file.
    pub screenshot_png: Option<Vec<u8>>,
    /// The tester ticked "Upload my screenshot publicly": "Send without an account" may upload
    /// the picture to the public media repository. Off by default; nothing else uploads it.
    pub share_screenshot: bool,
}

/// The biggest screenshot uploaded (the relay refuses bigger ones too).
pub const SCREENSHOT_CAP: usize = 4 * 1024 * 1024;

impl Report {
    /// True when the picture goes up with "Send without an account": the tester ticked the
    /// public upload, there is a picture, and it is small enough to send.
    pub fn uploads_screenshot(&self) -> bool {
        self.share_screenshot && self.screenshot_png.as_ref().is_some_and(|png| png.len() <= SCREENSHOT_CAP)
    }

    /// The report with the user name taken out of every text it holds.
    pub fn redacted(mut self, redactor: &Redactor) -> Report {
        self.text = redactor.apply(&self.text);
        self.version = self.version.map(|v| redactor.apply(&v));
        self.system = self.system.map(|s| redactor.apply(&s));
        self.log = self.log.map(|l| redactor.apply(&l));
        self
    }

    /// The issue title: the kind and the first line of the text, at most 60 characters.
    pub fn title(&self) -> String {
        let first = self.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
        let mut short: String = first.chars().take(60).collect();
        if first.chars().count() > 60 {
            short.push('…');
        }
        let word = self.kind.word();
        if short.is_empty() { format!("[{word}] (no text)") } else { format!("[{word}] {short}") }
    }

    /// The report as Markdown: what the preview shows, what the zip holds, what "Copy" copies.
    pub fn body(&self) -> String {
        self.body_with(&self.text, true)
    }

    fn body_with(&self, text: &str, with_log: bool) -> String {
        let mut out = format!("### {}\n\n{}\n", self.kind.heading(), if text.trim().is_empty() { "(no text)" } else { text.trim_end() });
        let mut details = Vec::new();
        if let Some(version) = &self.version {
            details.push(format!("- dawsu! version: {version}"));
        }
        if let Some(system) = &self.system {
            details.push(format!("- System: {system}"));
        }
        if self.uploads_screenshot() {
            details.push("- Screenshot: uploaded with this report (public)".into());
        } else if self.screenshot_png.is_some() {
            details.push("- Screenshot: screenshot.png in the zip file (not uploaded)".into());
        }
        if !details.is_empty() {
            out.push_str("\n### Details\n\n");
            out.push_str(&details.join("\n"));
            out.push('\n');
        }
        match (&self.log, with_log) {
            (Some(log), true) => {
                out.push_str(&format!("\n<details><summary>Recent log (last {LOG_LINES} lines)</summary>\n\n```\n{}\n```\n</details>\n", log.trim_end()));
            }
            (Some(_), false) => out.push_str("\nThe recent log is in the zip file (too long for the link).\n"),
            (None, _) => {}
        }
        out
    }

    /// A prefilled GitHub issue link, at most [`URL_CAP`] bytes: the log goes first, then the
    /// end of the text, with a note that the zip file has it all.
    pub fn issue_url(&self) -> String {
        let link = |body: &str| format!("{ISSUES_URL}?labels={}&title={}&body={}", self.kind.label(), percent_encode(&self.title()), percent_encode(body));
        let full = link(&self.body());
        if full.len() <= URL_CAP {
            return full;
        }
        let no_log = link(&self.body_with(&self.text, false));
        if no_log.len() <= URL_CAP {
            return no_log;
        }
        // Halve the text until it fits (a few steps), then grow it back by tenths.
        let chars: Vec<char> = self.text.chars().collect();
        let fits = |n: usize| {
            let cut: String = chars[..n].iter().collect::<String>() + CUT_NOTE;
            let url = link(&self.body_with(&cut, false));
            (url.len() <= URL_CAP).then_some(url)
        };
        let mut n = chars.len();
        while n > 0 && fits(n).is_none() {
            n /= 2;
        }
        let step = (n / 10).max(1);
        while n + step <= chars.len() && fits(n + step).is_some() {
            n += step;
        }
        fits(n).unwrap_or_else(|| link(CUT_NOTE))
    }

    /// The zip file's bytes: `report.md` and, when kept, `screenshot.png`.
    pub fn zip_bytes(&self) -> Result<Vec<u8>, String> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        let err = |e: &dyn std::fmt::Display| format!("The zip file could not be made: {e}");
        zip.start_file("report.md", options).map_err(|e| err(&e))?;
        zip.write_all(self.body().as_bytes()).map_err(|e| err(&e))?;
        if let Some(png) = &self.screenshot_png {
            zip.start_file("screenshot.png", options).map_err(|e| err(&e))?;
            zip.write_all(png).map_err(|e| err(&e))?;
        }
        Ok(zip.finish().map_err(|e| err(&e))?.into_inner())
    }

    /// Saves the zip file in `dir` as `<stamp>-<kind>.zip` (never over another file).
    pub fn save(&self, dir: &Path, stamp: &str) -> Result<PathBuf, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = dir.join(format!("{stamp}-{}.zip", self.kind.word()));
        let bytes = self.zip_bytes()?;
        safe_write::create(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    }
}

/// The last `lines` lines of `text`.
pub fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// Takes the user name out of text. Three nets:
/// 1. The user name and the name of the home folder (they can differ), in `Users\<name>` paths
///    and as a whole word when it has 3 or more letters (a shorter one would hit ordinary words).
/// 2. Any folder name right after `Users\`, `Documents and Settings\` or `home/` (any slash, any
///    case), as the report relay does: another account's path, or a renamed profile folder.
#[derive(Clone, Debug)]
pub struct Redactor {
    names: Vec<Vec<char>>,
}

/// The folders whose next folder is a user name.
const HOME_FOLDERS: [&str; 3] = ["users", "documents and settings", "home"];

impl Redactor {
    pub fn new(name: &str) -> Redactor {
        Redactor::with_names(&[name])
    }

    /// One redactor for several names (empty and repeated ones are dropped; longest first).
    pub fn with_names(names: &[&str]) -> Redactor {
        let mut out: Vec<Vec<char>> = Vec::new();
        for name in names {
            let name: Vec<char> = name.trim().chars().collect();
            if !name.is_empty() && !out.iter().any(|n| same(n, &name) && n.len() == name.len()) {
                out.push(name);
            }
        }
        out.sort_by_key(|n| std::cmp::Reverse(n.len()));
        Redactor { names: out }
    }

    /// The user running the app: `USERNAME` and the last folder of `USERPROFILE`, on Linux `USER` and `HOME`.
    pub fn from_env() -> Redactor {
        let (user, home) = if cfg!(windows) { ("USERNAME", "USERPROFILE") } else { ("USER", "HOME") };
        let read = |name| std::env::var(name).unwrap_or_default();
        Redactor::with_names(&[&read(user), last_folder(&read(home))])
    }

    pub fn apply(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for name in &self.names {
            out = replace_name(&out, name);
        }
        strip_home_folders(&out)
    }
}

/// The last folder of a path (`C:\Users\Bob Smith` gives `Bob Smith`).
fn last_folder(path: &str) -> &str {
    path.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or("")
}

fn replace_name(text: &str, name: &[char]) -> String {
    let hay: Vec<char> = text.chars().collect();
    let n = name.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < hay.len() {
        if i + n <= hay.len() && same(&hay[i..i + n], name) && cut_here(&hay, i, n) {
            out.push_str(USER_MARK);
            i += n;
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    out
}

/// Whether the name found at `at` is a whole word (and, for a short name, a `Users\` folder).
fn cut_here(hay: &[char], at: usize, len: usize) -> bool {
    let end = at + len;
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric() || *c == '_');
    if word(at.checked_sub(1).and_then(|p| hay.get(p))) || word(hay.get(end)) {
        return false;
    }
    let users: Vec<char> = "users".chars().collect();
    let in_users = at >= 6 && matches!(hay[at - 1], '\\' | '/') && same(&hay[at - 6..at - 1], &users);
    in_users || len >= 3
}

/// Replaces the folder after `\Users\`, `\Documents and Settings\` and `/home/` with `<user>`.
fn strip_home_folders(text: &str) -> String {
    let hay: Vec<char> = text.chars().collect();
    let sep = |c: char| c == '\\' || c == '/';
    let ends_name = |c: char| sep(c) || c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`' | '|');
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < hay.len() {
        out.push(hay[i]);
        i += 1;
        if !sep(hay[i - 1]) {
            continue;
        }
        for folder in HOME_FOLDERS {
            let folder: Vec<char> = folder.chars().collect();
            let after = i + folder.len();
            if after < hay.len() && same(&hay[i..after], &folder) && sep(hay[after]) {
                let mut j = after;
                while j < hay.len() && sep(hay[j]) {
                    j += 1;
                }
                let mut k = j;
                while k < hay.len() && !ends_name(hay[k]) {
                    k += 1;
                }
                if k > j {
                    out.extend(&hay[i..j]);
                    out.push_str(USER_MARK);
                    i = k;
                }
                break;
            }
        }
    }
    out
}

fn same(a: &[char], b: &[char]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_lowercase().eq(y.to_lowercase()))
}

/// Percent-encodes everything but `A-Z a-z 0-9 - _ . ~` (UTF-8 bytes).
pub fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// "Windows 11 (build 26100)" on Windows, else the OS name and CPU.
pub fn system_line() -> String {
    #[cfg(windows)]
    if let Some((major, build)) = windows_version() {
        let name = if major == 10 && build >= 22_000 { "Windows 11".to_owned() } else { format!("Windows {major}") };
        return format!("{name} (build {build}), {}", std::env::consts::ARCH);
    }
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

#[cfg(windows)]
fn windows_version() -> Option<(u32, u32)> {
    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        service_pack: [u16; 128],
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
    }
    let mut info = OsVersionInfoW { size: std::mem::size_of::<OsVersionInfoW>() as u32, major: 0, minor: 0, build: 0, platform: 0, service_pack: [0; 128] };
    // SAFETY: `info` is a valid, writable OSVERSIONINFOW with its size set, as RtlGetVersion requires.
    let status = unsafe { RtlGetVersion(&mut info) };
    (status == 0).then_some((info.major, info.build))
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-test-helper/unit/report/tests.rs"]
mod tests;
