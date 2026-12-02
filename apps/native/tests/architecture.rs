//! Structural guardrails for `apps/native` (Layer 7 · UI):
//! - Allowed `dawsu-*` dependencies only (no direct format/audio/graph/keysounding imports).
//! - No `thread::sleep` or raw `fs::write(` in non-test production code.

use dawsu_test_support::rust_source::{collect_production_rs_files, non_test_lines};
use std::fs;
use std::path::PathBuf;

fn manifest_dir() -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")))
}

#[test]
fn crate_references_allowed_dawsu_dependencies_only() {
    let manifest = fs::read_to_string(manifest_dir().join("Cargo.toml")).unwrap();
    let deps = manifest
        .split("[dependencies]")
        .nth(1)
        .unwrap()
        .split("\n[")
        .next()
        .unwrap();
    let mut dawsu_deps: Vec<&str> = deps
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split('=').next().unwrap().trim())
        .filter(|name| name.starts_with("dawsu-"))
        .collect();
    dawsu_deps.sort();
    assert_eq!(
        dawsu_deps,
        [
            "dawsu-application",
            "dawsu-editor",
            "dawsu-foundation",
            "dawsu-hitsounding",
        ]
    );
}

#[test]
fn no_forbidden_low_level_crate_imports_in_production_sources() {
    let banned = [
        "dawsu_osu_format",
        "dawsu_audio",
        "dawsu_audio_instruments",
        "dawsu_graph",
        "dawsu_keysounding",
        "dawsu_editor_composer",
        "dawsu_editor_nodal",
    ];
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
                assert!(
                    !line.contains(word),
                    "apps/native/src/{rel}:{line_no}: forbidden reference `{word}`: {line}"
                );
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
            assert!(
                !line.contains("thread::sleep"),
                "apps/native/src/{rel}:{line_no}: blocking `thread::sleep` in UI crate: {line}"
            );
            assert!(
                !line.contains("fs::write("),
                "apps/native/src/{rel}:{line_no}: raw `fs::write(` in UI crate (use `dawsu_foundation::safe_write`): {line}"
            );
        }
    }
}
