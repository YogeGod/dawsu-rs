//! Structural guardrails for `dawsu-audio-instruments` (Layer 4 · Engines):
//! - Allowed `dawsu-*` dependencies only (`dawsu-foundation`).
//! - Zero references to domain, editor, graph, application, or UI crates in production sources.

use dawsu_test_support::rust_source::{
    cargo_production_dependencies, collect_production_rs_files, non_test_lines,
};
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
    let dawsu_deps: Vec<String> = cargo_production_dependencies(&manifest)
        .into_iter()
        .filter(|name| name.starts_with("dawsu-"))
        .collect();
    assert_eq!(dawsu_deps, ["dawsu-foundation"]);
}

#[test]
fn no_forbidden_domain_editor_graph_or_ui_references() {
    let banned = [
        "dawsu_osu_format",
        "dawsu_hitsounding",
        "dawsu_keysounding",
        "dawsu_editor",
        "dawsu_graph",
        "dawsu_application",
        "dawsu_native",
        "eframe",
        "egui",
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
                    "crates/dawsu-audio-instruments/src/{rel}:{line_no}: forbidden reference `{word}`: {line}"
                );
            }
        }
    }
}
