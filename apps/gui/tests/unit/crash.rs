use super::*;
use std::collections::HashMap;
use std::time::Duration;

#[test]
fn formats_utc_timestamp_for_epoch_and_leap_day() {
    assert_eq!(format_utc_timestamp(UNIX_EPOCH), "1970-01-01T00:00:00Z");
    // 2024-02-29T12:34:56Z = 1709210096 seconds since Unix epoch.
    let leap = UNIX_EPOCH + Duration::from_secs(1_709_210_096);
    assert_eq!(format_utc_timestamp(leap), "2024-02-29T12:34:56Z");
}

#[test]
fn formats_crash_entry_with_fields_and_fallback_location() {
    let entry = format_crash_entry(
        "2026-11-24T20:00:00Z",
        "0.1.0",
        "editor-worker",
        "index out of bounds",
        Some("apps/tauri/src/main.rs:42:5"),
        "   0: dawsu_tauri::boom\n   1: std::panicking::begin_panic\n\n",
    );

    assert!(entry.contains("=== dawsu! crash report ==="));
    assert!(entry.contains("timestamp: 2026-11-24T20:00:00Z"));
    assert!(entry.contains("version:   0.1.0"));
    assert!(entry.contains("thread:    editor-worker"));
    assert!(entry.contains("location:  apps/tauri/src/main.rs:42:5"));
    assert!(entry.contains("message:   index out of bounds"));
    assert!(entry.contains("0: dawsu_tauri::boom"));
    assert!(entry.ends_with("\n\n"));

    let without_loc = format_crash_entry("2026-11-24T20:00:00Z", "0.1.0", "<unnamed>", "boom", None, "disabled backtrace");
    assert!(without_loc.contains("location:  <unknown>"));
}

#[test]
fn writes_and_rotates_crash_log_in_temp_dir() {
    let dir = std::env::temp_dir().join(format!(
        "dawsu-crash-log-test-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
    ));
    let log_path = dir.join("nested").join("crash.log");
    let backup_path = dir.join("nested").join("crash.log.1");

    let first = format_crash_entry("2026-11-24T20:00:01Z", "0.1.0", "main", "first panic", Some("a.rs:1:1"), "frame0");
    let second = format_crash_entry("2026-11-24T20:00:02Z", "0.1.0", "audio", "second panic", Some("b.rs:2:2"), "frame1");
    let third = format_crash_entry("2026-11-24T20:00:03Z", "0.1.0", "editor", "third panic", Some("c.rs:3:3"), "frame2");

    // Allow first + second in the active log, then trigger rotation on third.
    let limit = (first.len() + second.len() + 10) as u64;

    write_crash_log_with_limit(&log_path, &first, limit).expect("write first entry");
    write_crash_log_with_limit(&log_path, &second, limit).expect("write second entry");

    let before_rotate = fs::read_to_string(&log_path).expect("read active log");
    assert!(before_rotate.contains("first panic"));
    assert!(before_rotate.contains("second panic"));
    assert!(!backup_path.exists());

    write_crash_log_with_limit(&log_path, &third, limit).expect("rotate and write third entry");

    let after_rotate = fs::read_to_string(&log_path).expect("read rotated active log");
    let rotated_backup = fs::read_to_string(&backup_path).expect("read backup log");
    assert!(!after_rotate.contains("first panic"));
    assert!(after_rotate.contains("third panic"));
    assert!(rotated_backup.contains("first panic"));
    assert!(rotated_backup.contains("second panic"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn suppresses_dialog_in_headless_and_automated_envs() {
    let env_from = |pairs: &[(&str, &str)]| {
        let map: HashMap<String, OsString> = pairs.iter().map(|(k, v)| ((*k).to_string(), OsString::from(v))).collect();
        move |key: &str| map.get(key).cloned()
    };

    assert!(!should_show_dialog(), "tests must never pop a crash dialog");
    assert!(!should_show_dialog_from_env(env_from(&[("DAWSU_NO_CRASH_DIALOG", "1")])));
    assert!(!should_show_dialog_from_env(env_from(&[("DAWSU_SMOKE_WINDOW", "1")])));
    assert!(!should_show_dialog_from_env(env_from(&[("CI", "true")])));
    assert!(!should_show_dialog_from_env(env_from(&[("DAWSU_RECOVERY_SMOKE_DATA", "/tmp/smoke")])));

    // Interactive env (with DISPLAY set so this assertion also holds on Linux).
    assert!(should_show_dialog_from_env(env_from(&[("DAWSU_NO_CRASH_DIALOG", "0"), ("DISPLAY", ":0"),])));
}
