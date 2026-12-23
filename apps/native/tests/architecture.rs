//! Structural guardrails for `apps/native` (Layer 7 · UI):
//! - Allowed `dawsu-*` dependencies only (no direct format/audio/graph/keysounding imports).
//! - No `thread::sleep` or raw `fs::write(` in non-test production code.

use dawsu_test_support::rust_source::{cargo_production_dependencies, collect_production_rs_files, non_test_lines};
use std::fs;
use std::path::PathBuf;

fn manifest_dir() -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")))
}

#[test]
fn crate_references_allowed_dawsu_dependencies_only() {
    let manifest = fs::read_to_string(manifest_dir().join("Cargo.toml")).unwrap();
    let dawsu_deps: Vec<String> = cargo_production_dependencies(&manifest).into_iter().filter(|name| name.starts_with("dawsu-")).collect();
    // `dawsu-test-helper` is optional, behind the `test-helper` feature (test builds only); the
    // `gui_test_helper_*` tests in `dawsu-test-support/tests/architecture.rs` keep it out of release builds.
    assert_eq!(dawsu_deps, ["dawsu-application", "dawsu-editor", "dawsu-foundation", "dawsu-hitsounding", "dawsu-test-helper", "dawsu-updater",]);
}

#[test]
fn no_forbidden_low_level_crate_imports_in_production_sources() {
    let banned = ["dawsu_osu_format", "dawsu_audio", "dawsu_audio_instruments", "dawsu_keysounding", "dawsu_editor_composer"];
    let src_dir = manifest_dir().join("src");
    for path in collect_production_rs_files(&src_dir) {
        let rel = path.strip_prefix(&src_dir).unwrap().display();
        let text = fs::read_to_string(&path).unwrap();
        for (line_no, line) in non_test_lines(&text) {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            for word in banned {
                assert!(!line.contains(word), "apps/native/src/{rel}:{line_no}: forbidden reference `{word}`: {line}");
            }
        }
    }
}

#[test]
fn no_blocking_sleep_or_raw_fs_write_in_production_sources() {
    let src_dir = manifest_dir().join("src");
    for path in collect_production_rs_files(&src_dir) {
        let rel = path.strip_prefix(&src_dir).unwrap().display();
        let text = fs::read_to_string(&path).unwrap();
        for (line_no, line) in non_test_lines(&text) {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            assert!(!line.contains("thread::sleep"), "apps/native/src/{rel}:{line_no}: blocking `thread::sleep` in UI crate: {line}");
            assert!(!line.contains("fs::write("), "apps/native/src/{rel}:{line_no}: raw `fs::write(` in UI crate (use `dawsu_foundation::safe_write`): {line}");
        }
    }
}

/// One look for every floating surface: dialogs go through `chrome::modal_frame`, menus and
/// popovers through `theme::popover` / `theme::menu`, and only `theme.rs` builds shadows. A raw
/// `Modal`, `Frame::popup`/`Frame::menu` or hand-made `Shadow` elsewhere is a window that looks
/// different from the rest (the owner's "some menus look very different" report, 2026-12-12).
#[test]
fn floating_surfaces_use_the_shared_frames() {
    let allowed = ["theme.rs", "chrome.rs", "palette.rs"];
    let banned = ["Modal::new(", "Frame::popup(", "Frame::menu(", "Shadow {"];
    let src_dir = manifest_dir().join("src");
    for path in collect_production_rs_files(&src_dir) {
        let rel = path.strip_prefix(&src_dir).unwrap();
        // The Test Helper (`beta-helper` feature) is a separate debug window with its own look.
        if allowed.iter().any(|a| rel == std::path::Path::new(a)) || rel.starts_with("test_helper") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        for (line_no, line) in non_test_lines(&text) {
            if line.trim_start().starts_with("//") {
                continue;
            }
            for word in banned {
                assert!(
                    !line.contains(word),
                    "apps/native/src/{}:{line_no}: raw `{word}` (use chrome::modal_frame, theme::popover or theme::surface): {line}",
                    rel.display()
                );
            }
        }
    }
}
