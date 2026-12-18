//! Workspace-wide structural guardrails:
//! - Layer dependency boundaries across all workspace crates (including zero deps in `dawsu-foundation`).
//! - External dependency freeze on `dawsu-application`.
//! - No `OnceLock<Result<` in production code across the workspace.
//! - `Application` raw `pub` field ratchet (no new raw `pub` view fields).
//! - Single workspace-wide 800 non-test LOC cap + legacy file ratchet (+25 LOC hotfix margin).
//! - Standalone test files <= 1,200 LOC; no raw `fs::write(`, `DirEntry::metadata` or hand-written
//!   `\\?\` strips in production code (legacy ratchets); Drum Detection / Node Graph stay removed.

use dawsu_test_support::rust_source::{cargo_production_dependencies, collect_production_rs_files, non_test_lines, non_test_loc, parent_gated_test_mods};
use dawsu_test_support::workspace_root;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_NON_TEST_LOC: usize = 800;
const LEGACY_HOTFIX_MARGIN: usize = 25;

/// Legacy production `.rs` files that exceeded 800 non-test LOC when this ratchet was added.
/// Shrink baselines whenever a file is split; never add new files here.
const LEGACY_MAX_NON_TEST_LOC: &[(&str, usize)] = &[
    ("apps/native/src/export.rs", 1329),
    ("apps/native/src/inspector.rs", 910),
    ("apps/native/src/lib.rs", 1553),
    ("apps/native/src/mixer.rs", 871),
    ("apps/native/src/prefs.rs", 1086),
    ("apps/native/src/roll.rs", 1366),
    ("apps/native/src/start.rs", 1522),
    ("apps/native/src/timeline.rs", 2289),
    ("crates/dawsu-application/src/app_drum_vst.rs", 886),
    ("crates/dawsu-application/src/app_editing.rs", 880),
    ("crates/dawsu-application/src/app_playback.rs", 672),
    ("crates/dawsu-application/src/async_jobs.rs", 660),
    ("crates/dawsu-application/src/commands.rs", 795),
    ("crates/dawsu-application/src/document.rs", 884),
    ("crates/dawsu-application/src/drum_editing.rs", 673),
    ("crates/dawsu-application/src/drum_view.rs", 878),
    ("crates/dawsu-application/src/recovery.rs", 768),
    ("crates/dawsu-application/src/view.rs", 933),
    ("crates/dawsu-audio-instruments/src/sfz.rs", 764),
    ("crates/dawsu-editor-composer/src/lib.rs", 1075),
    ("crates/dawsu-editor/src/tools.rs", 706),
    ("crates/dawsu-foundation/src/midi.rs", 827),
    ("crates/dawsu-hitsounding/src/copy.rs", 965),
    ("crates/dawsu-hitsounding/src/model.rs", 841),
    ("crates/dawsu-osu-format/src/file.rs", 990),
];

fn workspace_source_roots() -> Vec<(&'static str, PathBuf)> {
    let root = workspace_root();
    let crates = [
        "crates/dawsu-foundation",
        "crates/dawsu-export",
        "crates/dawsu-osu-format",
        "crates/dawsu-hitsounding",
        "crates/dawsu-keysounding",
        "crates/dawsu-audio",
        "crates/dawsu-audio-instruments",
        "crates/dawsu-vst3",
        "crates/dawsu-stems",
        "crates/dawsu-songs",
        "crates/dawsu-mv-client",
        "crates/dawsu-media-pool",
        "crates/dawsu-sound-sets",
        "crates/dawsu-live-sync",
        "crates/dawsu-sample-analysis",
        "crates/dawsu-sample-editor",
        "crates/dawsu-updater",
        "crates/dawsu-test-helper",
        "crates/dawsu-editor",
        "crates/dawsu-editor-composer",
        "crates/dawsu-application",
        "apps/native",
        "apps/ui-workbench",
    ];
    crates.into_iter().map(|rel| (rel, root.join(rel).join("src"))).collect()
}

fn dependency_names(manifest_text: &str) -> Vec<String> {
    cargo_production_dependencies(manifest_text)
}

#[test]
fn new_modules_keep_the_vaults_reference_boundaries() {
    let cases: &[(&str, &[&str])] = &[
        // Layer 1 · Foundation
        ("crates/dawsu-foundation", &[]),
        // Layer 2 · osu! adapters
        ("crates/dawsu-osu-format", &["dawsu-foundation"]),
        ("crates/dawsu-songs", &["dawsu-foundation"]),
        // Layer 3 · Domain
        ("crates/dawsu-hitsounding", &["dawsu-foundation", "dawsu-osu-format"]),
        ("crates/dawsu-keysounding", &["dawsu-foundation", "dawsu-osu-format", "dawsu-hitsounding"]),
        // Layer 4 · Engines
        ("crates/dawsu-audio", &["dawsu-foundation"]),
        ("crates/dawsu-export", &["dawsu-foundation", "dawsu-osu-format", "dawsu-hitsounding", "dawsu-audio"]),
        ("crates/dawsu-audio-instruments", &["dawsu-foundation"]),
        ("crates/dawsu-vst3", &["dawsu-foundation", "dawsu-hitsounding", "dawsu-audio", "dawsu-audio-instruments"]),
        ("crates/dawsu-stems", &["dawsu-foundation"]),
        ("crates/dawsu-mv-client", &[]),
        ("crates/dawsu-media-pool", &["dawsu-foundation", "dawsu-audio"]),
        ("crates/dawsu-sound-sets", &["dawsu-foundation", "dawsu-osu-format", "dawsu-hitsounding"]),
        ("crates/dawsu-live-sync", &["dawsu-foundation", "dawsu-osu-format", "dawsu-hitsounding"]),
        ("crates/dawsu-sample-analysis", &["dawsu-foundation", "dawsu-audio"]),
        ("crates/dawsu-sample-editor", &["dawsu-foundation", "dawsu-audio"]),
        ("crates/dawsu-updater", &["dawsu-foundation"]),
        // Dev tool, test builds only (GUI Test Helper; dawsu-native turns it on with `test-helper`)
        ("crates/dawsu-test-helper", &["dawsu-foundation"]),
        // Layer 5 · Editing
        ("crates/dawsu-editor", &["dawsu-foundation"]),
        ("crates/dawsu-editor-composer", &["dawsu-foundation", "dawsu-editor", "dawsu-hitsounding", "dawsu-keysounding"]),
        // Layer 6 · Use cases
        (
            "crates/dawsu-application",
            &[
                "dawsu-foundation",
                "dawsu-osu-format",
                "dawsu-hitsounding",
                "dawsu-keysounding",
                "dawsu-editor",
                "dawsu-editor-composer",
                "dawsu-audio",
                "dawsu-export",
                "dawsu-audio-instruments",
                "dawsu-vst3",
                "dawsu-stems",
                "dawsu-songs",
                "dawsu-mv-client",
                "dawsu-media-pool",
                "dawsu-sound-sets",
                "dawsu-live-sync",
                "dawsu-sample-analysis",
                "dawsu-sample-editor",
            ],
        ),
        // Layer 7 · UI
        ("apps/native", &["dawsu-foundation", "dawsu-editor", "dawsu-application", "dawsu-hitsounding", "dawsu-updater", "dawsu-test-helper"]),
        ("apps/ui-workbench", &["dawsu-foundation", "dawsu-application", "dawsu-native"]),
    ];

    for &(crate_path, allowed) in cases {
        let text = fs::read_to_string(workspace_root().join(crate_path).join("Cargo.toml")).unwrap();
        let deps = dependency_names(&text);
        if crate_path == "crates/dawsu-foundation" {
            assert!(deps.is_empty(), "dawsu-foundation must have zero dependencies (stdlib only), found: {deps:?}");
            continue;
        }
        for dep in deps {
            if dep.starts_with("dawsu-") {
                assert!(allowed.contains(&dep.as_str()), "forbidden reference '{dep}' in {crate_path}");
            }
        }
    }
}

#[test]
fn dawsu_application_does_not_add_new_external_dependencies() {
    let allowed_external = ["serde", "serde_json"];
    let text = fs::read_to_string(workspace_root().join("crates/dawsu-application/Cargo.toml")).unwrap();
    for dep in dependency_names(&text) {
        if !dep.starts_with("dawsu-") {
            assert!(
                allowed_external.contains(&dep.as_str()),
                "forbidden new external dependency `{dep}` in dawsu-application (extract a dedicated crate instead)"
            );
        }
    }
}

#[test]
fn no_oncelock_result_in_production_code() {
    let root = workspace_root();
    let mut violations = Vec::new();
    for (_crate_rel, src_dir) in workspace_source_roots() {
        for path in collect_production_rs_files(&src_dir) {
            let rel = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
            let text = fs::read_to_string(&path).unwrap();
            for (line_no, line) in non_test_lines(&text) {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                if line.contains("OnceLock<Result<") {
                    violations.push(format!("{rel}:{line_no}: {line}"));
                }
            }
        }
    }
    assert!(violations.is_empty(), "never cache fallible init in OnceLock<Result<...>>:\n{}", violations.join("\n"));
}

#[test]
fn application_struct_does_not_add_new_raw_pub_fields() {
    let legacy_pub_fields: [&str; 0] = [];
    let text = fs::read_to_string(workspace_root().join("crates/dawsu-application/src/lib.rs")).unwrap();
    let lines = non_test_lines(&text);
    let mut in_app_struct = false;
    let mut found_struct = false;
    let mut unexpected = Vec::new();
    let mut seen_legacy = BTreeSet::new();

    for (line_no, line) in lines {
        let trimmed = line.trim();
        if !in_app_struct {
            if trimmed.starts_with("pub struct Application {") {
                in_app_struct = true;
                found_struct = true;
            }
            continue;
        }
        if trimmed == "}" {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("pub ") {
            let field = rest.split(':').next().unwrap_or("").trim();
            if let Some(&allowed) = legacy_pub_fields.iter().find(|&&f| f == field) {
                seen_legacy.insert(allowed);
            } else {
                unexpected.push(format!("crates/dawsu-application/src/lib.rs:{line_no}: raw `pub {field}` on Application (use `pub(crate)` + ViewStateToken)"));
            }
        }
    }

    assert!(found_struct, "could not locate `pub struct Application` in lib.rs");
    let stale: Vec<&str> = legacy_pub_fields.into_iter().filter(|f| !seen_legacy.contains(f)).collect();
    assert!(stale.is_empty(), "stale legacy_pub_fields entries (ratchet down list now that fields are encapsulated): {stale:?}");
    assert!(unexpected.is_empty(), "new raw `pub` field(s) added to Application:\n{}", unexpected.join("\n"));
}

#[test]
fn application_struct_stays_grouped_into_at_most_15_top_level_fields() {
    const MAX_TOP_LEVEL_FIELDS: usize = 15;
    let text = fs::read_to_string(workspace_root().join("crates/dawsu-application/src/lib.rs")).unwrap();
    let lines = non_test_lines(&text);
    let mut in_app_struct = false;
    let mut found_struct = false;
    let mut fields = Vec::new();

    for (_line_no, line) in lines {
        let trimmed = line.trim();
        if !in_app_struct {
            if trimmed.starts_with("pub struct Application {") {
                in_app_struct = true;
                found_struct = true;
            }
            continue;
        }
        if trimmed == "}" {
            break;
        }
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }
        if let Some((name, _ty)) = trimmed.split_once(':') {
            let field = name.split_whitespace().last().unwrap_or("").trim();
            if !field.is_empty() {
                fields.push(field.to_string());
            }
        }
    }

    assert!(found_struct, "could not locate `pub struct Application` in lib.rs");
    assert!(
        fields.len() <= MAX_TOP_LEVEL_FIELDS,
        "pub struct Application has {} top-level fields (max {MAX_TOP_LEVEL_FIELDS}); add new fields to an owned sub-struct in app_state.rs instead: {fields:?}",
        fields.len()
    );
}

#[test]
fn production_rs_files_respect_non_test_loc_cap_and_ratchet() {
    let root = workspace_root();
    let legacy_map: BTreeMap<&str, usize> = LEGACY_MAX_NON_TEST_LOC.iter().copied().collect();
    let mut seen_legacy: BTreeMap<&str, usize> = BTreeMap::new();
    let mut failures = Vec::new();

    for (_crate_rel, src_dir) in workspace_source_roots() {
        for path in collect_production_rs_files(&src_dir) {
            let rel = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
            let text = fs::read_to_string(&path).unwrap();
            let loc = non_test_loc(&text);
            if let Some(&baseline) = legacy_map.get(rel.as_str()) {
                seen_legacy.insert(*legacy_map.keys().find(|k| **k == rel).unwrap(), loc);
                let max_allowed = baseline + LEGACY_HOTFIX_MARGIN;
                if loc > max_allowed {
                    failures.push(format!(
                        "{rel}: {loc} non-test LOC exceeds legacy ceiling {max_allowed} (baseline {baseline} + {LEGACY_HOTFIX_MARGIN} hotfix margin); split a submodule instead"
                    ));
                }
            } else if loc > MAX_NON_TEST_LOC {
                failures.push(format!("{rel}: {loc} non-test LOC exceeds hard cap {MAX_NON_TEST_LOC}; split into focused submodules"));
            }
        }
    }

    for &legacy_path in legacy_map.keys() {
        if !seen_legacy.contains_key(legacy_path) {
            failures.push(format!("stale entry in LEGACY_MAX_NON_TEST_LOC (file removed or renamed): {legacy_path}"));
        }
    }

    assert!(failures.is_empty(), "non-test LOC cap ({MAX_NON_TEST_LOC}) / legacy ratchet violations:\n{}", failures.join("\n"));
}

// ---------------------------------------------------------------------------------------------
// AGENTS.md rules that used to exist only as text (IDEA-2):
// - standalone test files <= 1,200 LOC (+ legacy ratchet),
// - no raw `fs::write(` in production code (use `dawsu_foundation::safe_write`),
// - no `DirEntry::metadata` in production code (NTFS `$I30` cache),
// - one `\\?\` stripper (`dawsu_foundation::path`),
// - RC guardrail 2: Drum Detection and Node Graph stay removed.
// ---------------------------------------------------------------------------------------------

const MAX_TEST_FILE_LOC: usize = 1200;

/// Standalone test files that were over 1,200 lines when this ratchet was added.
/// Shrink baselines whenever a file is split; never add new files here.
const LEGACY_MAX_TEST_FILE_LOC: &[(&str, usize)] =
    &[("crates/dawsu-application/src/tests/project_workflow_a.rs", 2469), ("crates/dawsu-application/src/tests/project_workflow_b.rs", 2454)];

/// Production files that still call raw `fs::write(` (number of calls). Convert them to
/// `dawsu_foundation::safe_write` and lower or remove the entry; never add new files here.
const LEGACY_RAW_FS_WRITE: &[(&str, usize)] = &[];

/// Production files that still read `DirEntry::metadata` (number of calls). Switch them to
/// `entry.file_type()` + live `fs::metadata(&path)`; never add new files here.
const LEGACY_DIR_ENTRY_METADATA: &[(&str, usize)] = &[];

/// Production files outside `dawsu-foundation` that still strip `\\?\` themselves.
/// Route them through `dawsu_foundation::path`; never add new files here.
const LEGACY_VERBATIM_PREFIX_STRIP: &[(&str, usize)] = &[("apps/native/src/overview_screen.rs", 1)];

fn rel_of(path: &Path) -> String {
    path.strip_prefix(workspace_root()).unwrap().to_string_lossy().replace('\\', "/")
}

/// The code part of a line: everything before a `//` comment.
fn code_part(line: &str) -> &str {
    line.split("//").next().unwrap_or("")
}

/// All `.rs` files under `dir` (NTFS-safe: `file_type()`, never `metadata()`).
fn rs_files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            out.extend(rs_files_under(&path));
        } else if kind.is_file() && path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    out.sort();
    out
}

/// `collect_production_rs_files`, minus test modules gated in a non-`mod.rs` parent
/// (`hitsound_only.rs` declaring `#[cfg(test)] mod tests;` lives in `hitsound_only/tests.rs`).
fn production_files(src: &Path) -> Vec<PathBuf> {
    let files = collect_production_rs_files(src);
    let mut gated = Vec::new();
    for path in &files {
        let is_mod_root = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| matches!(n, "lib.rs" | "main.rs" | "mod.rs"));
        if is_mod_root {
            continue;
        }
        let child_dir = path.with_extension("");
        for name in parent_gated_test_mods(&fs::read_to_string(path).unwrap()) {
            gated.push(child_dir.join(format!("{name}.rs")));
            gated.push(child_dir.join(name));
        }
    }
    files.into_iter().filter(|p| !gated.iter().any(|g| p.starts_with(g))).collect()
}

/// Every production `.rs` file of the workspace with its repo-relative path and text.
fn production_sources() -> Vec<(String, String)> {
    workspace_source_roots().into_iter().flat_map(|(_, src)| production_files(&src)).map(|path| (rel_of(&path), fs::read_to_string(&path).unwrap())).collect()
}

/// Standalone test files: `tests/**/*.rs` and every file under `src/` that is not production
/// (`src/tests/**`, parent-gated `#[cfg(test)] mod x;` files such as `src/tests.rs`).
fn standalone_test_files() -> Vec<PathBuf> {
    let root = workspace_root();
    let mut crate_dirs: Vec<PathBuf> = workspace_source_roots().into_iter().map(|(rel, _)| root.join(rel)).collect();
    crate_dirs.push(root.join("crates/dawsu-test-support"));
    let mut out = Vec::new();
    for dir in crate_dirs {
        out.extend(rs_files_under(&dir.join("tests")));
        let src = dir.join("src");
        let production: BTreeSet<PathBuf> = production_files(&src).into_iter().collect();
        out.extend(rs_files_under(&src).into_iter().filter(|p| !production.contains(p)));
    }
    out
}

/// 1-based lines of production code that call raw `fs::write(` / `std::fs::write(`.
fn raw_fs_write_lines(source: &str) -> Vec<usize> {
    non_test_lines(source).into_iter().filter(|(_, line)| code_part(line).contains("fs::write(")).map(|(line_no, _)| line_no).collect()
}

/// 1-based lines of production code that read `DirEntry::metadata` (`entry.metadata()`,
/// `e.metadata()`, `dir_entry\n    .metadata()`, `DirEntry::metadata`).
fn dir_entry_metadata_lines(source: &str) -> Vec<usize> {
    let mut code = String::new();
    let mut line_of_byte = Vec::new();
    for (line_no, line) in non_test_lines(source) {
        let part = code_part(&line);
        code.push_str(part);
        code.push('\n');
        line_of_byte.extend(std::iter::repeat_n(line_no, part.len() + 1));
    }
    let mut hits = BTreeSet::new();
    for (at, _) in code.match_indices("DirEntry::metadata") {
        hits.insert(line_of_byte[at]);
    }
    for (at, _) in code.match_indices(".metadata(") {
        let before = code[..at].trim_end().trim_end_matches('?');
        let start = before.char_indices().rev().find(|&(_, c)| !(c.is_ascii_alphanumeric() || c == '_')).map_or(0, |(i, c)| i + c.len_utf8());
        let receiver = &before[start..];
        if receiver == "e" || receiver.ends_with("entry") {
            hits.insert(line_of_byte[at]);
        }
    }
    hits.into_iter().collect()
}

/// 1-based lines of production code that strip `\\?\` by hand.
fn verbatim_prefix_strip_lines(source: &str) -> Vec<usize> {
    const PATTERNS: [&str; 4] = [r#"strip_prefix(r"\\?\"#, r#"trim_start_matches(r"\\?\"#, r#"strip_prefix("\\\\?\\"#, r#"trim_start_matches("\\\\?\\"#];
    non_test_lines(source)
        .into_iter()
        .filter(|(_, line)| {
            let compact: String = code_part(line).chars().filter(|c| !c.is_whitespace()).collect();
            PATTERNS.iter().any(|p| compact.contains(p))
        })
        .map(|(line_no, _)| line_no)
        .collect()
}

/// Words that name the removed Drum Detection or Node Graph features, matched per identifier
/// (case, `_` and `-` ignored), so `drums.rs`, `drum_view` and drum rows stay allowed.
fn removed_feature_words(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .filter(|word| {
            let key: String = word.chars().filter(|c| *c != '_' && *c != '-').map(|c| c.to_ascii_lowercase()).collect();
            key.contains("drumdetect") || key.contains("nodegraph")
        })
        .map(str::to_owned)
        .collect()
}

/// Compares per-file values with a cap and a legacy ratchet: a file over its allowance fails, and
/// a legacy entry whose file is gone or back within `cap` is stale.
fn ratchet_failures(rule: &str, values: &BTreeMap<String, usize>, legacy: &[(&str, usize)], cap: usize, margin: usize) -> Vec<String> {
    let legacy_map: BTreeMap<&str, usize> = legacy.iter().copied().collect();
    let mut failures = Vec::new();
    for (file, &value) in values {
        let allowed = legacy_map.get(file.as_str()).map_or(cap, |b| b + margin);
        if value > allowed {
            failures.push(format!("{file}: {rule}: {value} > allowed {allowed}"));
        }
    }
    for (file, _) in legacy {
        if values.get(*file).is_none_or(|&v| v <= cap) {
            failures.push(format!("{file}: {rule}: stale legacy entry (remove it now that the file complies)"));
        }
    }
    failures
}

/// Runs a per-line scanner over all production files and applies the hit-count ratchet.
fn hit_rule_failures(rule: &str, legacy: &[(&str, usize)], scan: fn(&str) -> Vec<usize>, skip: impl Fn(&str) -> bool) -> Vec<String> {
    let mut counts = BTreeMap::new();
    let mut hits = Vec::new();
    for (rel, text) in production_sources() {
        if skip(&rel) {
            continue;
        }
        let lines = scan(&text);
        if !lines.is_empty() {
            hits.push(format!("  {rel}: lines {lines:?}"));
            counts.insert(rel, lines.len());
        }
    }
    let mut failures = ratchet_failures(rule, &counts, legacy, 0, 0);
    if !failures.is_empty() {
        failures.push(format!("all current hits:\n{}", hits.join("\n")));
    }
    failures
}

#[test]
fn standalone_test_files_respect_loc_cap_and_ratchet() {
    let values: BTreeMap<String, usize> = standalone_test_files()
        .into_iter()
        .map(|p| {
            let loc = fs::read_to_string(&p).unwrap().lines().count();
            (rel_of(&p), loc)
        })
        .collect();
    assert!(values.contains_key("crates/dawsu-application/tests/architecture.rs"));
    let failures = ratchet_failures("standalone test file LOC (split the file)", &values, LEGACY_MAX_TEST_FILE_LOC, MAX_TEST_FILE_LOC, LEGACY_HOTFIX_MARGIN);
    assert!(failures.is_empty(), "test-file LOC cap ({MAX_TEST_FILE_LOC}) violations:\n{}", failures.join("\n"));
}

#[test]
fn no_new_raw_fs_write_in_production_code() {
    let failures = hit_rule_failures("raw `fs::write(` (use dawsu_foundation::safe_write)", LEGACY_RAW_FS_WRITE, raw_fs_write_lines, |rel| {
        rel == "crates/dawsu-foundation/src/safe_write.rs"
    });
    assert!(failures.is_empty(), "raw fs::write violations:\n{}", failures.join("\n"));
}

#[test]
fn no_new_dir_entry_metadata_in_production_code() {
    let failures =
        hit_rule_failures("`DirEntry::metadata` (use entry.file_type() + fs::metadata(&path))", LEGACY_DIR_ENTRY_METADATA, dir_entry_metadata_lines, |_| false);
    assert!(failures.is_empty(), "DirEntry::metadata violations:\n{}", failures.join("\n"));
}

#[test]
fn verbatim_prefix_is_stripped_only_in_dawsu_foundation() {
    let failures =
        hit_rule_failures(r"hand-written `\\?\` strip (use dawsu_foundation::path)", LEGACY_VERBATIM_PREFIX_STRIP, verbatim_prefix_strip_lines, |rel| {
            rel.starts_with("crates/dawsu-foundation/")
        });
    assert!(failures.is_empty(), r"\\?\ strip violations:{}{}", "\n", failures.join("\n"));
}

#[test]
fn drum_detection_and_node_graph_stay_removed() {
    let root = workspace_root();
    let mut found = Vec::new();
    for (rel, text) in production_sources() {
        for word in removed_feature_words(&rel) {
            found.push(format!("{rel}: file or module name `{word}`"));
        }
        for (line_no, line) in non_test_lines(&text) {
            for word in removed_feature_words(code_part(&line)) {
                found.push(format!("{rel}:{line_no}: `{word}`"));
            }
        }
    }
    let mut manifests = vec!["Cargo.toml".to_owned()];
    manifests.extend(workspace_source_roots().into_iter().map(|(rel, _)| format!("{rel}/Cargo.toml")));
    for manifest in manifests {
        let text = fs::read_to_string(root.join(&manifest)).unwrap();
        for (idx, line) in text.lines().enumerate() {
            for word in removed_feature_words(line.split('#').next().unwrap_or("")) {
                found.push(format!("{manifest}:{}: `{word}`", idx + 1));
            }
        }
    }
    assert!(found.is_empty(), "osu! RC forbids generative hitsound placement: Drum Detection and Node Graph stay removed:\n{}", found.join("\n"));
}

#[test]
fn rule_scanners_go_red_on_planted_samples() {
    // fs::write
    let planted = "fn save() {\n    std::fs::write(path, b\"x\").unwrap();\n    fs::write(p, s)?;\n}\n";
    assert_eq!(raw_fs_write_lines(planted), vec![2, 3]);
    let allowed = "// fs::write(p) in a comment\nfn f() { safe_write(p, b) }\n#[cfg(test)]\nmod tests {\n    fn t() { std::fs::write(p, b).unwrap(); }\n}\n";
    assert!(raw_fs_write_lines(allowed).is_empty());

    // DirEntry::metadata
    let planted = "fn scan() {\n    let m = entry.metadata().ok();\n    let n = e.metadata()?;\n    let o = dir_entry\n        .metadata()\n        .ok();\n    let f = std::fs::DirEntry::metadata;\n}\n";
    assert_eq!(dir_entry_metadata_lines(planted), vec![2, 3, 5, 7]);
    let allowed = "fn scan() {\n    // never `entry.metadata()`\n    let k = entry.file_type();\n    let m = fs::metadata(&path);\n    let f = file\n        .metadata();\n}\n";
    assert!(dir_entry_metadata_lines(allowed).is_empty());

    // \\?\ strip
    let planted = r#"fn key(p: &str) -> &str {
    p.strip_prefix(r"\\?\").unwrap_or(p)
}
fn k2(p: &str) -> &str { p.trim_start_matches("\\\\?\\") }
"#;
    assert_eq!(verbatim_prefix_strip_lines(planted), vec![2, 4]);
    let allowed = r#"fn key(p: &Path) -> String { dawsu_foundation::display_path(p) }
#[cfg(test)]
fn t(p: &str) -> &str { p.strip_prefix(r"\\?\").unwrap() }
"#;
    assert!(verbatim_prefix_strip_lines(allowed).is_empty());

    // Drum Detection / Node Graph
    for planted in ["mod drum_detect;", "struct DrumDetector;", "fn node_graph() {}", "NodeGraphPanel", "drum-detection = []", "\"nodeGraph\""] {
        assert!(!removed_feature_words(planted).is_empty(), "{planted}");
    }
    for allowed in ["mod drums;", "drum_view.rs", "DrumRow", "drum_rows_when_off", "node_count", "graph", "detect_onsets"] {
        assert!(removed_feature_words(allowed).is_empty(), "{allowed}");
    }

    // Ratchet: over cap, over legacy allowance, stale entry.
    let values: BTreeMap<String, usize> = [("a.rs".to_owned(), 1300), ("b.rs".to_owned(), 1230), ("c.rs".to_owned(), 900)].into_iter().collect();
    let legacy = [("b.rs", 1210), ("c.rs", 1250), ("gone.rs", 1300)];
    let failures = ratchet_failures("loc", &values, &legacy, 1200, 25);
    assert_eq!(failures.len(), 3, "{failures:#?}");
    assert!(failures[0].starts_with("a.rs"));
    assert!(failures[1].starts_with("c.rs") && failures[1].contains("stale"));
    assert!(failures[2].starts_with("gone.rs") && failures[2].contains("stale"));
    let hits: BTreeMap<String, usize> = [("x.rs".to_owned(), 2)].into_iter().collect();
    assert_eq!(ratchet_failures("hits", &hits, &[], 0, 0).len(), 1);
    assert!(ratchet_failures("hits", &hits, &[("x.rs", 2)], 0, 0).is_empty());
    assert_eq!(ratchet_failures("hits", &BTreeMap::new(), &[("x.rs", 2)], 0, 0).len(), 1);
}

// ---------------------------------------------------------------------------------------------
// GUI Test Helper (plan 2026-12-11-gui-test-helper, 3.9 items 1-2): the helper lives behind the
// `test-helper` feature of dawsu-native and never reaches a release build.
// ---------------------------------------------------------------------------------------------

const TEST_HELPER_FEATURE: &str = "test-helper";
const TEST_HELPER_CRATE: &str = "dawsu-test-helper";

/// The `[features]` table of a manifest: feature name to its entries (multi-line arrays allowed).
fn manifest_features(text: &str) -> BTreeMap<String, Vec<String>> {
    let mut features = BTreeMap::new();
    let mut in_features = false;
    let mut open: Option<(String, String)> = None;
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if let Some((name, mut acc)) = open.take() {
            acc.push_str(line);
            if line.contains(']') {
                features.insert(name, array_items(&acc));
            } else {
                open = Some((name, acc));
            }
            continue;
        }
        if line.starts_with('[') {
            in_features = line == "[features]";
            continue;
        }
        if !in_features {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let name = key.trim().trim_matches('"').to_owned();
            let value = value.trim().to_owned();
            if value.contains(']') {
                features.insert(name, array_items(&value));
            } else {
                open = Some((name, value));
            }
        }
    }
    features
}

/// The quoted items of a TOML string array such as `["a", "b"]`.
fn array_items(array: &str) -> Vec<String> {
    array.split('"').skip(1).step_by(2).map(str::to_owned).collect()
}

/// Every feature entry reachable from `start` (local features followed through their lists).
fn reachable_feature_entries(features: &BTreeMap<String, Vec<String>>, start: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![start.to_owned()];
    while let Some(feature) = stack.pop() {
        for entry in features.get(&feature).into_iter().flatten() {
            if seen.insert(entry.clone()) && features.contains_key(entry) {
                stack.push(entry.clone());
            }
        }
    }
    seen
}

/// The text that declares `name` as a production dependency: the inline value of
/// `name = ...` in a `[dependencies]` / `[target.*.dependencies]` table, or the body of a
/// `[dependencies.name]` table.
fn production_dependency_spec(text: &str, name: &str) -> Option<String> {
    let mut in_deps = false;
    let mut in_own_table = false;
    let mut own_table = String::new();
    let mut found = None;
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            let header = line.trim_matches(|c| c == '[' || c == ']').trim();
            in_deps = header == "dependencies" || (header.starts_with("target.") && header.ends_with(".dependencies"));
            in_own_table = header == format!("dependencies.{name}") || (header.starts_with("target.") && header.ends_with(&format!(".dependencies.{name}")));
            if in_own_table {
                found = Some(String::new());
            }
            continue;
        }
        if in_own_table {
            own_table.push_str(line);
            own_table.push('\n');
            found = Some(own_table.clone());
        } else if in_deps
            && let Some((key, value)) = line.split_once('=')
            && key.trim().trim_matches('"') == name
        {
            found = Some(value.trim().to_owned());
        }
    }
    found
}

/// Problems that would let the GUI Test Helper into a default (release) build of dawsu-native.
fn test_helper_manifest_problems(native_manifest: &str) -> Vec<String> {
    let mut problems = Vec::new();
    match production_dependency_spec(native_manifest, TEST_HELPER_CRATE) {
        None => problems.push(format!("`{TEST_HELPER_CRATE}` is not a dependency of dawsu-native")),
        Some(spec) => {
            let compact: String = spec.chars().filter(|c| !c.is_whitespace()).collect();
            if !compact.contains("optional=true") {
                problems.push(format!("`{TEST_HELPER_CRATE}` must be `optional = true` in dawsu-native, found: {spec}"));
            }
        }
    }
    let features = manifest_features(native_manifest);
    match features.get(TEST_HELPER_FEATURE) {
        None => problems.push(format!("dawsu-native has no `{TEST_HELPER_FEATURE}` feature")),
        Some(entries) if !entries.iter().any(|e| e == &format!("dep:{TEST_HELPER_CRATE}")) => {
            problems.push(format!("feature `{TEST_HELPER_FEATURE}` must turn on `dep:{TEST_HELPER_CRATE}`, found: {entries:?}"))
        }
        Some(_) => {}
    }
    for entry in reachable_feature_entries(&features, "default") {
        let crate_part = entry.trim_start_matches("dep:").split('/').next().unwrap_or("").trim_end_matches('?');
        if entry == TEST_HELPER_FEATURE || crate_part == TEST_HELPER_CRATE {
            problems.push(format!("`default` reaches `{entry}`: the GUI Test Helper would ship in release builds"));
        }
    }
    problems
}

/// Release-path files (`path`, text) that name the helper feature or crate.
fn release_path_hits(files: &[(String, String)]) -> Vec<String> {
    let mut hits = Vec::new();
    for (path, text) in files {
        for (idx, line) in text.lines().enumerate() {
            if line.contains(TEST_HELPER_FEATURE) {
                hits.push(format!("{path}:{}: {}", idx + 1, line.trim()));
            }
        }
    }
    hits
}

/// `checks.yml` may use the helper only in clippy, test, nextest and check commands, never in a
/// build or a `--release` step. Step names and comments may mention it.
fn checks_yml_test_helper_problems(text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        if !raw.contains(TEST_HELPER_FEATURE) {
            continue;
        }
        let line = raw.trim().trim_start_matches("- ").trim();
        if line.starts_with('#') || line.starts_with("name:") {
            continue;
        }
        let allowed_command = ["cargo clippy", "cargo test", "cargo nextest", "cargo check"].iter().any(|c| line.contains(c));
        if !allowed_command || line.contains("--release") || line.contains("cargo build") {
            problems.push(format!(".github/workflows/checks.yml:{}: {}", idx + 1, raw.trim()));
        }
    }
    problems
}

/// Text files of the release paths: `release.yml`, `tools/package-*.{ps1,sh}`, `installer/**`.
fn release_path_files() -> Vec<(String, String)> {
    let root = workspace_root();
    let mut paths = vec![root.join(".github/workflows/release.yml")];
    for entry in fs::read_dir(root.join("tools")).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type().is_ok_and(|t| t.is_file()) && name.starts_with("package-") && (name.ends_with(".ps1") || name.ends_with(".sh")) {
            paths.push(entry.path());
        }
    }
    let mut stack = vec![root.join("installer")];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push(entry.path()),
                Ok(t) if t.is_file() => paths.push(entry.path()),
                _ => {}
            }
        }
    }
    paths.sort();
    paths.into_iter().map(|p| (rel_of(&p), String::from_utf8_lossy(&fs::read(&p).unwrap()).into_owned())).collect()
}

#[test]
fn gui_test_helper_stays_out_of_release_builds() {
    let native = fs::read_to_string(workspace_root().join("apps/native/Cargo.toml")).unwrap();
    let problems = test_helper_manifest_problems(&native);
    assert!(problems.is_empty(), "GUI Test Helper feature wiring (plan 3.9 item 1):\n{}", problems.join("\n"));

    let files = release_path_files();
    assert!(files.iter().any(|(p, _)| p == ".github/workflows/release.yml"), "release.yml not scanned: {:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>());
    assert!(files.iter().any(|(p, _)| p == "tools/package-release.ps1"), "package-release.ps1 not scanned");
    let hits = release_path_hits(&files);
    assert!(hits.is_empty(), "release paths must never name `{TEST_HELPER_FEATURE}` (use DAWSU_TEST_HELPER_MARKER for scans):\n{}", hits.join("\n"));

    let checks = fs::read_to_string(workspace_root().join(".github/workflows/checks.yml")).unwrap();
    let problems = checks_yml_test_helper_problems(&checks);
    assert!(problems.is_empty(), "checks.yml may use `{TEST_HELPER_FEATURE}` only in clippy/test/check steps:\n{}", problems.join("\n"));
}

#[test]
fn gui_test_helper_release_scanners_go_red_on_planted_samples() {
    let good = "[features]\ndefault = [\"a\"]\na = []\ntest-helper = [\"dep:dawsu-test-helper\"]\n\n[dependencies]\ndawsu-test-helper = { path = \"../x\", optional = true }\n";
    assert!(test_helper_manifest_problems(good).is_empty(), "{:?}", test_helper_manifest_problems(good));
    let table_form = "[features]\ntest-helper = [\n    \"dep:dawsu-test-helper\",\n]\n\n[dependencies.dawsu-test-helper]\npath = \"../x\"\noptional = true\n";
    assert!(test_helper_manifest_problems(table_form).is_empty(), "{:?}", test_helper_manifest_problems(table_form));

    let planted = [
        // missing dependency and feature
        "[features]\ndefault = []\n",
        // not optional
        "[features]\ntest-helper = [\"dep:dawsu-test-helper\"]\n[dependencies]\ndawsu-test-helper = { path = \"../x\" }\n",
        // on by default
        "[features]\ndefault = [\"test-helper\"]\ntest-helper = [\"dep:dawsu-test-helper\"]\n[dependencies]\ndawsu-test-helper = { path = \"../x\", optional = true }\n",
        // on by default through another feature (multi-line list)
        "[features]\ndefault = [\n  \"a\",\n]\na = [\"b\"]\nb = [\"test-helper\"]\ntest-helper = [\"dep:dawsu-test-helper\"]\n[dependencies]\ndawsu-test-helper = { path = \"../x\", optional = true }\n",
        // the dependency turned on by default without the feature
        "[features]\ndefault = [\"dawsu-test-helper/x\"]\ntest-helper = [\"dep:dawsu-test-helper\"]\n[dependencies]\ndawsu-test-helper = { path = \"../x\", optional = true }\n",
        // the feature does not use the optional dependency
        "[features]\ntest-helper = []\n[dependencies]\ndawsu-test-helper = { path = \"../x\", optional = true }\n",
    ];
    for manifest in planted {
        assert!(!test_helper_manifest_problems(manifest).is_empty(), "planted manifest passed:\n{manifest}");
    }

    let files = vec![("tools/package-release.ps1".to_owned(), "cargo build --release -p dawsu-native --features test-helper\n".to_owned())];
    assert_eq!(release_path_hits(&files).len(), 1);
    let files = vec![("tools/package-release.ps1".to_owned(), "if (Select-String DAWSU_TEST_HELPER_MARKER) { throw }\n".to_owned())];
    assert!(release_path_hits(&files).is_empty());

    let ok = "      - name: Lint test-helper\n        run: cargo clippy -p dawsu-native --features test-helper --all-targets\n      # test-helper is never built for release\n      - run: cargo nextest run -p dawsu-native --features dawsu-native/test-helper\n";
    assert!(checks_yml_test_helper_problems(ok).is_empty(), "{:?}", checks_yml_test_helper_problems(ok));
    for bad in [
        "      - run: cargo build -p dawsu-native --release --features test-helper\n",
        "        run: cargo test --release -p dawsu-native --features test-helper\n",
        "        run: >\n          cargo build -p dawsu-native\n          --features test-helper\n",
    ] {
        assert!(!checks_yml_test_helper_problems(bad).is_empty(), "planted checks.yml passed:\n{bad}");
    }
}

#[test]
fn crates_declaring_architecture_tests_in_agents_md_have_them() {
    let root = workspace_root();
    for (rel, _) in workspace_source_roots() {
        let agents_path = root.join(rel).join("AGENTS.md");
        let Ok(agents) = fs::read_to_string(&agents_path) else {
            continue;
        };
        if agents.contains("`tests/architecture.rs`") {
            let test_path = root.join(rel).join("tests/architecture.rs");
            assert!(test_path.is_file(), "{} declares `tests/architecture.rs` without {}", agents_path.display(), test_path.display());
        }
    }
}

/// Checks that no workspace manifest enables `dawsu-vst3/mock-host` in production `[dependencies]`
/// or through `default` features.
fn mock_host_production_problems(manifest_rel: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let features = manifest_features(text);
    if manifest_rel == "crates/dawsu-vst3/Cargo.toml" {
        for entry in reachable_feature_entries(&features, "default") {
            if entry == "mock-host" {
                problems.push(format!("{manifest_rel}: `default` enables `mock-host`"));
            }
        }
        return problems;
    }
    if let Some(spec) = production_dependency_spec(text, "dawsu-vst3")
        && spec.contains("mock-host")
    {
        problems.push(format!("{manifest_rel}: production `[dependencies]` enables `dawsu-vst3/mock-host`: {spec}"));
    }
    for (feat, entries) in &features {
        for entry in entries {
            if entry == "dawsu-vst3/mock-host" || entry == "dawsu-vst3?/mock-host" {
                problems.push(format!("{manifest_rel}: feature `{feat}` enables `{entry}` (must stay `[dev-dependencies]` only)"));
            }
        }
    }
    problems
}

#[test]
fn vst3_mock_host_feature_stays_out_of_production_dependencies() {
    let root = workspace_root();
    let mut problems = Vec::new();
    for (rel, _) in workspace_source_roots() {
        let manifest_rel = format!("{rel}/Cargo.toml");
        let text = fs::read_to_string(root.join(&manifest_rel)).unwrap();
        problems.extend(mock_host_production_problems(&manifest_rel, &text));
    }
    assert!(problems.is_empty(), "dawsu-vst3/mock-host must stay dev-dependencies only:\n{}", problems.join("\n"));

    // Planted negative samples must go red.
    assert!(!mock_host_production_problems("crates/dawsu-vst3/Cargo.toml", "[features]\ndefault = [\"mock-host\"]\nmock-host = []\n").is_empty());
    assert!(
        !mock_host_production_problems(
            "crates/dawsu-application/Cargo.toml",
            "[dependencies]\ndawsu-vst3 = { path = \"../dawsu-vst3\", features = [\"mock-host\"] }\n",
        )
        .is_empty()
    );
    assert!(!mock_host_production_problems("crates/dawsu-application/Cargo.toml", "[features]\ndefault = [\"dawsu-vst3/mock-host\"]\n",).is_empty());
    assert!(
        mock_host_production_problems(
            "crates/dawsu-application/Cargo.toml",
            "[dependencies]\ndawsu-vst3 = { path = \"../dawsu-vst3\" }\n[dev-dependencies]\ndawsu-vst3 = { path = \"../dawsu-vst3\", features = [\"mock-host\"] }\n",
        )
        .is_empty()
    );
}
