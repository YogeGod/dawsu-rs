use std::{
    any::Any,
    backtrace::Backtrace,
    cell::Cell,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write,
    panic::{self, PanicHookInfo},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

/// Rotate `crash.log` to `crash.log.1` once appending would exceed 512 KiB.
const MAX_CRASH_LOG_BYTES: u64 = 512 * 1024;
const MAX_DIALOG_MESSAGE_CHARS: usize = 300;

static LOG_LOCK: Mutex<()> = Mutex::new(());
static DIALOG_SHOWN: AtomicBool = AtomicBool::new(false);

thread_local! {
    static IN_PANIC_HOOK: Cell<bool> = const { Cell::new(false) };
}

struct ReentrancyGuard;

impl ReentrancyGuard {
    fn enter() -> Option<Self> {
        IN_PANIC_HOOK.with(|active| if active.replace(true) { None } else { Some(Self) })
    }
}

impl Drop for ReentrancyGuard {
    fn drop(&mut self) {
        IN_PANIC_HOOK.with(|active| active.set(false));
    }
}

/// Install the process-wide panic hook that writes to `<data_dir>/crash.log`,
/// preserves stderr output, and shows a native error dialog in interactive runs.
pub(crate) fn install() {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let Some(_guard) = ReentrancyGuard::enter() else {
            previous(info);
            return;
        };

        let message = payload_message(info.payload());
        let saved_path = record_panic(info, message);

        // Preserve default stderr panic output for terminal runs and test harnesses.
        previous(info);

        if should_show_dialog() && !DIALOG_SHOWN.swap(true, Ordering::SeqCst) {
            let _ = panic::catch_unwind(|| {
                show_crash_dialog(saved_path.as_deref(), message);
            });
        }
    }));
}

fn record_panic(info: &PanicHookInfo<'_>, message: &str) -> Option<PathBuf> {
    let timestamp = format_utc_timestamp(SystemTime::now());
    let version = env!("CARGO_PKG_VERSION");
    let thread_name = std::thread::current().name().unwrap_or("<unnamed>").to_string();
    let location = info.location().map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()));
    let backtrace = Backtrace::force_capture().to_string();

    let entry = format_crash_entry(&timestamp, version, &thread_name, message, location.as_deref(), &backtrace);

    let log_path = default_crash_log_path();
    let _lock = LOG_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    match write_crash_log_with_limit(&log_path, &entry, MAX_CRASH_LOG_BYTES) {
        Ok(()) => Some(log_path),
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "dawsu!: failed to write crash log at {}: {error}", dawsu_foundation::display_path(&log_path));
            None
        }
    }
}

fn default_crash_log_path() -> PathBuf {
    dawsu_application::data_folder().join("crash.log")
}

fn payload_message(payload: &(dyn Any + Send)) -> &str {
    if let Some(s) = payload.downcast_ref::<&str>() {
        s
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.as_str()
    } else {
        "<non-string panic payload>"
    }
}

/// Howard Hinnant's civil-from-days algorithm (days since 1970-01-01) -> `(year, month, day)`.
pub(crate) fn civil_from_days(days: i64) -> (i64, u64, u64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d)
}

pub(crate) fn format_utc_timestamp(now: SystemTime) -> String {
    let Ok(duration) = now.duration_since(UNIX_EPOCH) else {
        return "1970-01-01T00:00:00Z".to_string();
    };
    let secs = duration.as_secs();
    let days = (secs / 86_400) as i64;
    let secs_of_day = secs % 86_400;
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;
    let (year, m, d) = civil_from_days(days);

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

pub(crate) fn format_crash_entry(timestamp: &str, version: &str, thread: &str, message: &str, location: Option<&str>, backtrace: &str) -> String {
    let location = location.unwrap_or("<unknown>");
    let backtrace = backtrace.trim_end();
    format!(
        "=== dawsu! crash report ===\n\
         timestamp: {timestamp}\n\
         version:   {version}\n\
         thread:    {thread}\n\
         location:  {location}\n\
         message:   {message}\n\
         backtrace:\n\
         {backtrace}\n\n"
    )
}

fn rotated_backup_path(log_path: &Path) -> PathBuf {
    let mut name = log_path.file_name().map(OsString::from).unwrap_or_else(|| OsString::from("crash.log"));
    name.push(".1");
    log_path.with_file_name(name)
}

pub(crate) fn write_crash_log_with_limit(log_path: &Path, entry: &str, max_bytes: u64) -> std::io::Result<()> {
    if let Some(parent) = log_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let existing_size = fs::metadata(log_path).map(|meta| meta.len()).unwrap_or(0);
    let mut truncate_in_place = false;

    if existing_size > 0 && existing_size.saturating_add(entry.len() as u64) > max_bytes {
        let backup = rotated_backup_path(log_path);
        let _ = fs::remove_file(&backup);
        if fs::rename(log_path, &backup).is_err() {
            truncate_in_place = true;
        }
    }

    let mut file = if truncate_in_place {
        OpenOptions::new().create(true).write(true).truncate(true).open(log_path)?
    } else {
        OpenOptions::new().create(true).append(true).open(log_path)?
    };

    file.write_all(entry.as_bytes())?;
    file.flush()
}

fn is_truthy_env(value: Option<OsString>) -> bool {
    let Some(raw) = value else {
        return false;
    };
    let text = raw.to_string_lossy();
    let trimmed = text.trim();
    !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("0") && !trimmed.eq_ignore_ascii_case("false")
}

fn should_show_dialog() -> bool {
    if cfg!(test) {
        return false;
    }
    should_show_dialog_from_env(|key| std::env::var_os(key))
}

fn should_show_dialog_from_env<F>(get_env: F) -> bool
where
    F: Fn(&str) -> Option<OsString>,
{
    let suppressed = is_truthy_env(get_env("DAWSU_NO_CRASH_DIALOG"))
        || is_truthy_env(get_env("DAWSU_SMOKE_WINDOW"))
        || is_truthy_env(get_env("CI"))
        || get_env("DAWSU_RECOVERY_SMOKE_DATA").is_some_and(|v| !v.is_empty())
        || get_env("RUST_TEST_THREADS").is_some_and(|v| !v.is_empty())
        || get_env("NEXTEST").is_some_and(|v| !v.is_empty());

    #[cfg(all(unix, not(target_os = "macos")))]
    let has_display = get_env("DISPLAY").is_some_and(|v| !v.is_empty()) || get_env("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let has_display = true;

    !suppressed && has_display
}

fn truncate_summary(message: &str) -> String {
    let mut chars = message.chars();
    let truncated: String = chars.by_ref().take(MAX_DIALOG_MESSAGE_CHARS).collect();
    if chars.next().is_some() { format!("{truncated}...") } else { truncated }
}

fn show_crash_dialog(saved_path: Option<&Path>, message: &str) {
    let summary = truncate_summary(message);
    let description = match saved_path {
        Some(path) => format!(
            "dawsu! ran into an unexpected error and needs to close.\n\n\
             A crash report was saved to:\n{}\n\n\
             Error: {}",
            dawsu_foundation::display_path(path),
            summary
        ),
        None => format!(
            "dawsu! ran into an unexpected error and needs to close.\n\n\
             Error: {}",
            summary
        ),
    };

    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("dawsu! crashed unexpectedly")
        .set_description(&description)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/crash.rs"]
mod tests;
