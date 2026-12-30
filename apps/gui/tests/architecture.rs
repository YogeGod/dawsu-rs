//! Structural guardrails for `apps/gui` and `crates/dawsu-ui` (Layer 7 · UI):
//! - Allowed `dawsu-*` dependencies only (no direct format/audio/graph/keysounding imports).
//! - No `thread::sleep` or raw `fs::write(` in non-test production code.

use dawsu_test_support::rust_source::{cargo_production_dependencies, non_test_lines, production_files};
use dawsu_test_support::workspace_root;
use std::fs;
use std::sync::LazyLock;

struct Source {
    path: String,
    lines: Vec<(usize, String)>,
}

static SOURCES: LazyLock<Vec<Source>> = LazyLock::new(|| {
    let root = workspace_root();
    let mut sources = Vec::new();
    for dir in ["apps/gui/src", "crates/dawsu-ui/src"] {
        let src = root.join(dir);
        let files = production_files(&src);
        assert!(files.contains(&src.join("controls.rs")), "missing {dir}/controls.rs in production scan");
        for file in files {
            let path = file.strip_prefix(&root).unwrap().to_str().unwrap().replace('\\', "/");
            let mut lines = non_test_lines(&fs::read_to_string(file).unwrap());
            lines.retain(|(_, line)| !line.trim_start().starts_with("//"));
            sources.push(Source { path, lines });
        }
    }
    sources
});

#[test]
fn crate_references_allowed_dawsu_dependencies_only() {
    let manifest = fs::read_to_string(workspace_root().join("apps/gui/Cargo.toml")).unwrap();
    let dawsu_deps: Vec<String> = cargo_production_dependencies(&manifest).into_iter().filter(|name| name.starts_with("dawsu-")).collect();
    // `dawsu-test-helper` is optional, behind the `test-helper` feature (test builds only); the
    // `gui_test_helper_*` tests in `tests/architecture/architecture.rs` keep it out of release builds.
    assert_eq!(dawsu_deps, ["dawsu-application", "dawsu-editor", "dawsu-foundation", "dawsu-hitsounding", "dawsu-test-helper", "dawsu-ui", "dawsu-updater",]);
}

#[test]
fn no_forbidden_low_level_crate_imports_in_production_sources() {
    let banned = ["dawsu_osu_format", "dawsu_audio", "dawsu_audio_instruments", "dawsu_keysounding", "dawsu_editor_composer"];
    for Source { path, lines } in SOURCES.iter() {
        for (line_no, line) in lines {
            for word in banned {
                assert!(!line.contains(word), "{path}:{line_no}: forbidden reference `{word}`: {line}");
            }
        }
    }
}

#[test]
fn no_blocking_sleep_or_raw_fs_write_in_production_sources() {
    for Source { path, lines } in SOURCES.iter() {
        for (line_no, line) in lines {
            assert!(!line.contains("thread::sleep"), "{path}:{line_no}: blocking `thread::sleep` in UI crate: {line}");
            assert!(!line.contains("fs::write("), "{path}:{line_no}: raw `fs::write(` in UI crate (use `dawsu_foundation::safe_write`): {line}");
        }
    }
}

/// One look for every floating surface: dialogs go through `chrome::modal_frame`, menus and
/// popovers through `theme::popover` / `theme::menu`, and only `theme.rs` builds shadows. A raw
/// `Modal`, `Frame::popup`/`Frame::menu` or hand-made `Shadow` elsewhere is a window that looks
/// different from the rest (the owner's "some menus look very different" report, 2026-12-12).
#[test]
fn floating_surfaces_use_the_shared_frames() {
    for Source { path, lines } in SOURCES.iter() {
        // The Test Helper is a separate debug window with its own look.
        if path.starts_with("apps/gui/src/test_helper/") {
            continue;
        }
        for (line_no, line) in lines {
            for word in ["Modal::new(", "Frame::popup(", "Frame::menu(", "Shadow {"] {
                let allowed = match word {
                    "Modal::new(" => matches!(path.as_str(), "apps/gui/src/chrome.rs" | "apps/gui/src/palette.rs"),
                    _ => path == "crates/dawsu-ui/src/theme.rs",
                };
                assert!(!line.contains(word) || allowed, "{path}:{line_no}: raw `{word}` (use chrome::modal_frame, theme::popover or theme::surface): {line}");
            }
        }
    }
}
