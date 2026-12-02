//! Structural guardrails for `dawsu-stems` (Layer 4 · Engines):
//! - Allowed workspace dependencies only (`dawsu-foundation`).
//! - No domain, format, audio-engine, editor, graph, application, or UI references in `src/`.
//! - Non-test LOC is ratcheted centrally in `crates/dawsu-application/tests/architecture.rs`.

use std::fs;
use std::path::{Path, PathBuf};

fn manifest_dir() -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")))
}

fn collect_rs(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push((
                path.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read_to_string(&path).unwrap(),
            ));
        }
    }
}

#[test]
fn crate_references_allowed_dawsu_dependencies_only() {
    let manifest = fs::read_to_string(manifest_dir().join("Cargo.toml")).unwrap();
    let mut in_prod_deps = false;
    let mut dawsu_deps = Vec::new();
    for raw_line in manifest.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let header = line[1..line.len() - 1].trim();
            in_prod_deps = header == "dependencies"
                || (header.starts_with("target.") && header.ends_with(".dependencies"));
            if let Some(name) = header
                .strip_prefix("dependencies.")
                .or_else(|| {
                    header
                        .find(".dependencies.")
                        .map(|i| &header[i + ".dependencies.".len()..])
                })
                .and_then(|rest| rest.split('.').next())
                .map(|s| s.trim().trim_matches('"'))
                && name.starts_with("dawsu-")
            {
                dawsu_deps.push(name.to_owned());
            }
            continue;
        }
        if in_prod_deps
            && let Some((key, _)) = line.split_once('=')
        {
            let name = key.trim().trim_matches('"');
            if name.starts_with("dawsu-") {
                dawsu_deps.push(name.to_owned());
            }
        }
    }
    for dep in dawsu_deps {
        assert_eq!(
            dep, "dawsu-foundation",
            "dawsu-stems may depend on dawsu-foundation only, found `{dep}`"
        );
    }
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
        "egui",
        "eframe",
        "rfd",
        "tauri",
    ];
    let mut files = Vec::new();
    collect_rs(&manifest_dir().join("src"), &mut files);
    for (name, text) in files {
        for (idx, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            for word in banned {
                assert!(
                    !line.contains(word),
                    "{name}:{}: forbidden reference `{word}`: {line}",
                    idx + 1
                );
            }
        }
    }
}
