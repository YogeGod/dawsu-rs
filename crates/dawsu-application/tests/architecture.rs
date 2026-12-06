//! Workspace-wide structural guardrails:
//! - Layer dependency boundaries across all workspace crates (including zero deps in `dawsu-foundation`).
//! - External dependency freeze on `dawsu-application`.
//! - No `OnceLock<Result<` in production code across the workspace.
//! - `Application` raw `pub` field ratchet (no new raw `pub` view fields).
//! - Single workspace-wide 800 non-test LOC cap + legacy file ratchet (+25 LOC hotfix margin).
//! - Standalone test files <= 1,200 LOC; no raw `fs::write(`, `DirEntry::metadata` or hand-written
//!   `\\?\` strips in production code (legacy ratchets); Drum Detection / Node Graph stay removed.

use dawsu_test_support::rust_source::{
    cargo_production_dependencies, collect_production_rs_files, non_test_lines, non_test_loc,
    parent_gated_test_mods,
};
use dawsu_test_support::workspace_root;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_NON_TEST_LOC: usize = 800;
const LEGACY_HOTFIX_MARGIN: usize = 25;

/// Legacy production `.rs` files that exceeded 800 non-test LOC when this ratchet was added.
/// Shrink baselines whenever a file is split; never add new files here.
const LEGACY_MAX_NON_TEST_LOC: &[(&str, usize)] = &[
    ("apps/native/src/export.rs", 1349),
    ("apps/native/src/inspector.rs", 919),
    ("apps/native/src/lib.rs", 1435),
    ("apps/native/src/mixer.rs", 897),
    ("apps/native/src/prefs.rs", 1013),
    ("apps/native/src/roll.rs", 1140),
    ("apps/native/src/start.rs", 1447),
    ("apps/native/src/timeline.rs", 1950),
    ("crates/dawsu-application/src/app_drum_vst.rs", 1095),
    ("crates/dawsu-application/src/app_editing.rs", 1051),
    ("crates/dawsu-application/src/app_playback.rs", 763),
    ("crates/dawsu-application/src/app_save_io.rs", 3296),
    ("crates/dawsu-application/src/async_jobs.rs", 862),
    ("crates/dawsu-application/src/base_layer.rs", 1488),
    ("crates/dawsu-application/src/commands.rs", 868),
    ("crates/dawsu-application/src/document.rs", 966),
    ("crates/dawsu-application/src/drum_editing.rs", 843),
    ("crates/dawsu-application/src/drum_view.rs", 1260),
    ("crates/dawsu-application/src/export.rs", 1089),
    ("crates/dawsu-application/src/keysound_session.rs", 2488),
    ("crates/dawsu-application/src/lib.rs", 1199),
    ("crates/dawsu-application/src/mixer_fx.rs", 1474),
    ("crates/dawsu-application/src/mixes.rs", 1763),
    ("crates/dawsu-application/src/output.rs", 2378),
    ("crates/dawsu-application/src/recovery.rs", 880),
    ("crates/dawsu-application/src/sound_sets.rs", 1681),
    ("crates/dawsu-application/src/view.rs", 956),
    ("crates/dawsu-application/src/vst3.rs", 1352),
    ("crates/dawsu-audio-instruments/src/sfz.rs", 872),
    ("crates/dawsu-audio/src/lib.rs", 2758),
    ("crates/dawsu-editor-composer/src/lib.rs", 1283),
    ("crates/dawsu-editor/src/tools.rs", 899),
    ("crates/dawsu-foundation/src/midi.rs", 925),
    ("crates/dawsu-hitsounding/src/copy.rs", 1023),
    ("crates/dawsu-hitsounding/src/model.rs", 845),
    ("crates/dawsu-osu-format/src/file.rs", 978),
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
        "crates/dawsu-stems",
        "crates/dawsu-songs",
        "crates/dawsu-media-pool",
        "crates/dawsu-updater",
        "crates/dawsu-editor",
        "crates/dawsu-editor-composer",
        "crates/dawsu-application",
        "apps/native",
        "apps/ui-workbench",
    ];
    crates
        .into_iter()
        .map(|rel| (rel, root.join(rel).join("src")))
        .collect()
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
        (
            "crates/dawsu-hitsounding",
            &["dawsu-foundation", "dawsu-osu-format"],
        ),
        (
            "crates/dawsu-keysounding",
            &["dawsu-foundation", "dawsu-osu-format", "dawsu-hitsounding"],
        ),
        // Layer 4 · Engines
        ("crates/dawsu-audio", &["dawsu-foundation"]),
        ("crates/dawsu-export", &["dawsu-foundation", "dawsu-osu-format"]),
        ("crates/dawsu-audio-instruments", &["dawsu-foundation"]),
        ("crates/dawsu-stems", &["dawsu-foundation"]),
        ("crates/dawsu-media-pool", &["dawsu-foundation", "dawsu-audio"]),
        ("crates/dawsu-updater", &["dawsu-foundation"]),
        // Layer 5 · Editing
        ("crates/dawsu-editor", &["dawsu-foundation"]),
        (
            "crates/dawsu-editor-composer",
            &[
                "dawsu-foundation",
                "dawsu-editor",
                "dawsu-hitsounding",
                "dawsu-keysounding",
            ],
        ),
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
                "dawsu-stems",
                "dawsu-songs",
                "dawsu-media-pool",
            ],
        ),
        // Layer 7 · UI
        (
            "apps/native",
            &[
                "dawsu-foundation",
                "dawsu-editor",
                "dawsu-application",
                "dawsu-hitsounding",
                "dawsu-updater",
            ],
        ),
        (
            "apps/ui-workbench",
            &[
                "dawsu-foundation",
                "dawsu-application",
                "dawsu-native",
            ],
        ),
    ];

    for &(crate_path, allowed) in cases {
        let text = fs::read_to_string(workspace_root().join(crate_path).join("Cargo.toml"))
            .unwrap();
        let deps = dependency_names(&text);
        if crate_path == "crates/dawsu-foundation" {
            assert!(
                deps.is_empty(),
                "dawsu-foundation must have zero dependencies (stdlib only), found: {deps:?}"
            );
            continue;
        }
        for dep in deps {
            if dep.starts_with("dawsu-") {
                assert!(
                    allowed.contains(&dep.as_str()),
                    "forbidden reference '{dep}' in {crate_path}"
                );
            }
        }
    }
}

#[test]
fn dawsu_application_does_not_add_new_external_dependencies() {
    let allowed_external = [
        "serde",
        "serde_json",
    ];
    let text = fs::read_to_string(
        workspace_root()
            .join("crates/dawsu-application/Cargo.toml"),
    )
    .unwrap();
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
            let rel = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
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
    assert!(
        violations.is_empty(),
        "never cache fallible init in OnceLock<Result<...>>:\n{}",
        violations.join("\n")
    );
}

#[test]
fn application_struct_does_not_add_new_raw_pub_fields() {
    let legacy_pub_fields = [
        "waveform",
        "keymap",
        "midi_recorder",
        "keysounds",
        "keysound_history",
        "bounce_cancel",
        "vst3",
        "mixer_fx",
    ];
    let text = fs::read_to_string(
        workspace_root().join("crates/dawsu-application/src/lib.rs"),
    )
    .unwrap();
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
                unexpected.push(format!(
                    "crates/dawsu-application/src/lib.rs:{line_no}: raw `pub {field}` on Application (use `pub(crate)` + ViewStateToken)"
                ));
            }
        }
    }

    assert!(found_struct, "could not locate `pub struct Application` in lib.rs");
    let stale: Vec<&str> = legacy_pub_fields
        .into_iter()
        .filter(|f| !seen_legacy.contains(f))
        .collect();
    assert!(
        stale.is_empty(),
        "stale legacy_pub_fields entries (ratchet down list now that fields are encapsulated): {stale:?}"
    );
    assert!(
        unexpected.is_empty(),
        "new raw `pub` field(s) added to Application:\n{}",
        unexpected.join("\n")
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
            let rel = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let text = fs::read_to_string(&path).unwrap();
            let loc = non_test_loc(&text);
            if let Some(&baseline) = legacy_map.get(rel.as_str()) {
                seen_legacy.insert(
                    *legacy_map.keys().find(|k| **k == rel).unwrap(),
                    loc,
                );
                let max_allowed = baseline + LEGACY_HOTFIX_MARGIN;
                if loc > max_allowed {
                    failures.push(format!(
                        "{rel}: {loc} non-test LOC exceeds legacy ceiling {max_allowed} (baseline {baseline} + {LEGACY_HOTFIX_MARGIN} hotfix margin); split a submodule instead"
                    ));
                }
            } else if loc > MAX_NON_TEST_LOC {
                failures.push(format!(
                    "{rel}: {loc} non-test LOC exceeds hard cap {MAX_NON_TEST_LOC}; split into focused submodules"
                ));
            }
        }
    }

    for &legacy_path in legacy_map.keys() {
        if !seen_legacy.contains_key(legacy_path) {
            failures.push(format!(
                "stale entry in LEGACY_MAX_NON_TEST_LOC (file removed or renamed): {legacy_path}"
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "non-test LOC cap ({MAX_NON_TEST_LOC}) / legacy ratchet violations:\n{}",
        failures.join("\n")
    );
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
const LEGACY_MAX_TEST_FILE_LOC: &[(&str, usize)] = &[
    ("apps/native/src/smoke_tests/wave1_bugs.rs", 1218),
    ("crates/dawsu-application/src/tests/project_workflow_a.rs", 2521),
    ("crates/dawsu-application/src/tests/project_workflow_b.rs", 2509),
    ("crates/dawsu-updater/src/tests.rs", 1219),
];

/// Production files that still call raw `fs::write(` (number of calls). Convert them to
/// `dawsu_foundation::safe_write` and lower or remove the entry; never add new files here.
const LEGACY_RAW_FS_WRITE: &[(&str, usize)] = &[
    ("crates/dawsu-application/src/keysound_session.rs", 1),
    ("crates/dawsu-application/src/midi_import.rs", 1),
    ("crates/dawsu-application/src/practice.rs", 3),
];

/// Production files that still read `DirEntry::metadata` (number of calls). Switch them to
/// `entry.file_type()` + live `fs::metadata(&path)`; never add new files here.
const LEGACY_DIR_ENTRY_METADATA: &[(&str, usize)] = &[
    ("crates/dawsu-application/src/app_drum_vst.rs", 1),
    ("crates/dawsu-application/src/keysound_session.rs", 1),
    ("crates/dawsu-application/src/osu_link.rs", 1),
    ("crates/dawsu-application/src/pending.rs", 1),
    ("crates/dawsu-application/src/sound_sets.rs", 2),
    ("crates/dawsu-application/src/sweep.rs", 1),
];

/// Production files outside `dawsu-foundation` that still strip `\\?\` themselves.
/// Route them through `dawsu_foundation::path`; never add new files here.
const LEGACY_VERBATIM_PREFIX_STRIP: &[(&str, usize)] = &[("apps/native/src/overview_screen.rs", 1)];

fn rel_of(path: &Path) -> String {
    path.strip_prefix(workspace_root())
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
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
        let is_mod_root = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| matches!(n, "lib.rs" | "main.rs" | "mod.rs"));
        if is_mod_root {
            continue;
        }
        let child_dir = path.with_extension("");
        for name in parent_gated_test_mods(&fs::read_to_string(path).unwrap()) {
            gated.push(child_dir.join(format!("{name}.rs")));
            gated.push(child_dir.join(name));
        }
    }
    files
        .into_iter()
        .filter(|p| !gated.iter().any(|g| p.starts_with(g)))
        .collect()
}

/// Every production `.rs` file of the workspace with its repo-relative path and text.
fn production_sources() -> Vec<(String, String)> {
    workspace_source_roots()
        .into_iter()
        .flat_map(|(_, src)| production_files(&src))
        .map(|path| (rel_of(&path), fs::read_to_string(&path).unwrap()))
        .collect()
}

/// Standalone test files: `tests/**/*.rs` and every file under `src/` that is not production
/// (`src/tests/**`, parent-gated `#[cfg(test)] mod x;` files such as `src/tests.rs`).
fn standalone_test_files() -> Vec<PathBuf> {
    let root = workspace_root();
    let mut crate_dirs: Vec<PathBuf> = workspace_source_roots()
        .into_iter()
        .map(|(rel, _)| root.join(rel))
        .collect();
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
    non_test_lines(source)
        .into_iter()
        .filter(|(_, line)| code_part(line).contains("fs::write("))
        .map(|(line_no, _)| line_no)
        .collect()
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
        let start = before
            .char_indices()
            .rev()
            .find(|&(_, c)| !(c.is_ascii_alphanumeric() || c == '_'))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let receiver = &before[start..];
        if receiver == "e" || receiver.ends_with("entry") {
            hits.insert(line_of_byte[at]);
        }
    }
    hits.into_iter().collect()
}

/// 1-based lines of production code that strip `\\?\` by hand.
fn verbatim_prefix_strip_lines(source: &str) -> Vec<usize> {
    const PATTERNS: [&str; 4] = [
        r#"strip_prefix(r"\\?\"#,
        r#"trim_start_matches(r"\\?\"#,
        r#"strip_prefix("\\\\?\\"#,
        r#"trim_start_matches("\\\\?\\"#,
    ];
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
            let key: String = word
                .chars()
                .filter(|c| *c != '_' && *c != '-')
                .map(|c| c.to_ascii_lowercase())
                .collect();
            key.contains("drumdetect") || key.contains("nodegraph")
        })
        .map(str::to_owned)
        .collect()
}

/// Compares per-file values with a cap and a legacy ratchet: a file over its allowance fails, and
/// a legacy entry whose file is gone or back within `cap` is stale.
fn ratchet_failures(
    rule: &str,
    values: &BTreeMap<String, usize>,
    legacy: &[(&str, usize)],
    cap: usize,
    margin: usize,
) -> Vec<String> {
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
            failures.push(format!(
                "{file}: {rule}: stale legacy entry (remove it now that the file complies)"
            ));
        }
    }
    failures
}

/// Runs a per-line scanner over all production files and applies the hit-count ratchet.
fn hit_rule_failures(
    rule: &str,
    legacy: &[(&str, usize)],
    scan: fn(&str) -> Vec<usize>,
    skip: impl Fn(&str) -> bool,
) -> Vec<String> {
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
    let failures = ratchet_failures(
        "standalone test file LOC (split the file)",
        &values,
        LEGACY_MAX_TEST_FILE_LOC,
        MAX_TEST_FILE_LOC,
        LEGACY_HOTFIX_MARGIN,
    );
    assert!(
        failures.is_empty(),
        "test-file LOC cap ({MAX_TEST_FILE_LOC}) violations:\n{}",
        failures.join("\n")
    );
}

#[test]
fn no_new_raw_fs_write_in_production_code() {
    let failures = hit_rule_failures(
        "raw `fs::write(` (use dawsu_foundation::safe_write)",
        LEGACY_RAW_FS_WRITE,
        raw_fs_write_lines,
        |rel| rel == "crates/dawsu-foundation/src/safe_write.rs",
    );
    assert!(failures.is_empty(), "raw fs::write violations:\n{}", failures.join("\n"));
}

#[test]
fn no_new_dir_entry_metadata_in_production_code() {
    let failures = hit_rule_failures(
        "`DirEntry::metadata` (use entry.file_type() + fs::metadata(&path))",
        LEGACY_DIR_ENTRY_METADATA,
        dir_entry_metadata_lines,
        |_| false,
    );
    assert!(failures.is_empty(), "DirEntry::metadata violations:\n{}", failures.join("\n"));
}

#[test]
fn verbatim_prefix_is_stripped_only_in_dawsu_foundation() {
    let failures = hit_rule_failures(
        r"hand-written `\\?\` strip (use dawsu_foundation::path)",
        LEGACY_VERBATIM_PREFIX_STRIP,
        verbatim_prefix_strip_lines,
        |rel| rel.starts_with("crates/dawsu-foundation/"),
    );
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
    manifests.extend(
        workspace_source_roots()
            .into_iter()
            .map(|(rel, _)| format!("{rel}/Cargo.toml")),
    );
    for manifest in manifests {
        let text = fs::read_to_string(root.join(&manifest)).unwrap();
        for (idx, line) in text.lines().enumerate() {
            for word in removed_feature_words(line.split('#').next().unwrap_or("")) {
                found.push(format!("{manifest}:{}: `{word}`", idx + 1));
            }
        }
    }
    assert!(
        found.is_empty(),
        "osu! RC forbids generative hitsound placement: Drum Detection and Node Graph stay removed:\n{}",
        found.join("\n")
    );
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
    for planted in [
        "mod drum_detect;",
        "struct DrumDetector;",
        "fn node_graph() {}",
        "NodeGraphPanel",
        "drum-detection = []",
        "\"nodeGraph\"",
    ] {
        assert!(!removed_feature_words(planted).is_empty(), "{planted}");
    }
    for allowed in [
        "mod drums;",
        "drum_view.rs",
        "DrumRow",
        "drum_rows_when_off",
        "node_count",
        "graph",
        "detect_onsets",
    ] {
        assert!(removed_feature_words(allowed).is_empty(), "{allowed}");
    }

    // Ratchet: over cap, over legacy allowance, stale entry.
    let values: BTreeMap<String, usize> = [
        ("a.rs".to_owned(), 1300),
        ("b.rs".to_owned(), 1230),
        ("c.rs".to_owned(), 900),
    ]
    .into_iter()
    .collect();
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
