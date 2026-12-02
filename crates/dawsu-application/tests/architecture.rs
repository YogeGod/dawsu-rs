//! Workspace-wide structural guardrails:
//! - Layer dependency boundaries across all workspace crates (including zero deps in `dawsu-foundation`).
//! - External dependency freeze on `dawsu-application`.
//! - No `OnceLock<Result<` in production code (1-entry legacy allowlist for `stem_separation.rs`).
//! - `Application` raw `pub` field ratchet (no new raw `pub` view fields).
//! - Single workspace-wide 800 non-test LOC cap + legacy file ratchet (+25 LOC hotfix margin).

use dawsu_test_support::rust_source::{
    cargo_production_dependencies, collect_production_rs_files, non_test_lines, non_test_loc,
};
use dawsu_test_support::workspace_root;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

const MAX_NON_TEST_LOC: usize = 800;
const LEGACY_HOTFIX_MARGIN: usize = 25;

/// Legacy production `.rs` files that exceeded 800 non-test LOC when this ratchet was added.
/// Shrink baselines whenever a file is split; never add new files here.
const LEGACY_MAX_NON_TEST_LOC: &[(&str, usize)] = &[
    ("apps/native/src/drum_detect.rs", 901),
    ("apps/native/src/export.rs", 1927),
    ("apps/native/src/graph_window.rs", 1256),
    ("apps/native/src/inspector.rs", 1461),
    ("apps/native/src/main.rs", 1548),
    ("apps/native/src/mixer.rs", 897),
    ("apps/native/src/prefs.rs", 1013),
    ("apps/native/src/roll.rs", 1140),
    ("apps/native/src/start.rs", 1447),
    ("apps/native/src/timeline.rs", 1980),
    ("apps/native/src/updater.rs", 1305),
    ("crates/dawsu-application/src/app_drum_vst.rs", 1095),
    ("crates/dawsu-application/src/app_editing.rs", 1051),
    ("crates/dawsu-application/src/app_playback.rs", 883),
    ("crates/dawsu-application/src/app_save_io.rs", 3296),
    ("crates/dawsu-application/src/async_jobs.rs", 862),
    ("crates/dawsu-application/src/base_layer.rs", 1488),
    ("crates/dawsu-application/src/commands.rs", 868),
    ("crates/dawsu-application/src/desktop_services.rs", 927),
    ("crates/dawsu-application/src/document.rs", 966),
    ("crates/dawsu-application/src/drum_editing.rs", 843),
    ("crates/dawsu-application/src/drum_view.rs", 1324),
    ("crates/dawsu-application/src/export.rs", 1089),
    ("crates/dawsu-application/src/keysound_session.rs", 2488),
    ("crates/dawsu-application/src/lib.rs", 1362),
    ("crates/dawsu-application/src/mixer_fx.rs", 1474),
    ("crates/dawsu-application/src/mixes.rs", 1809),
    ("crates/dawsu-application/src/node_graph.rs", 1611),
    ("crates/dawsu-application/src/output.rs", 2378),
    ("crates/dawsu-application/src/recovery.rs", 880),
    ("crates/dawsu-application/src/songs_filter.rs", 1461),
    ("crates/dawsu-application/src/songs_index.rs", 2136),
    ("crates/dawsu-application/src/sound_sets.rs", 1681),
    ("crates/dawsu-application/src/stem_separation.rs", 1187),
    ("crates/dawsu-application/src/view.rs", 956),
    ("crates/dawsu-application/src/vst3.rs", 1352),
    ("crates/dawsu-audio-instruments/src/sfz.rs", 872),
    ("crates/dawsu-audio/src/lib.rs", 2895),
    ("crates/dawsu-editor-composer/src/lib.rs", 1283),
    ("crates/dawsu-editor/src/tools.rs", 899),
    ("crates/dawsu-foundation/src/midi.rs", 925),
    ("crates/dawsu-hitsounding/src/copy.rs", 1092),
    ("crates/dawsu-hitsounding/src/drums.rs", 1083),
    ("crates/dawsu-hitsounding/src/model.rs", 845),
    ("crates/dawsu-osu-format/src/file.rs", 978),
];

fn workspace_source_roots() -> Vec<(&'static str, PathBuf)> {
    let root = workspace_root();
    let crates = [
        "crates/dawsu-foundation",
        "crates/dawsu-osu-format",
        "crates/dawsu-hitsounding",
        "crates/dawsu-keysounding",
        "crates/dawsu-audio",
        "crates/dawsu-audio-instruments",
        "crates/dawsu-graph",
        "crates/dawsu-graph-audio",
        "crates/dawsu-editor",
        "crates/dawsu-editor-composer",
        "crates/dawsu-editor-nodal",
        "crates/dawsu-application",
        "apps/native",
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
    let cases: [(&str, &[&str]); 13] = [
        // Layer 1 · Foundation
        ("crates/dawsu-foundation", &[]),
        // Layer 2 · osu! adapters
        ("crates/dawsu-osu-format", &["dawsu-foundation"]),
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
        ("crates/dawsu-audio-instruments", &["dawsu-foundation"]),
        ("crates/dawsu-graph", &["dawsu-foundation"]),
        (
            "crates/dawsu-graph-audio",
            &["dawsu-foundation", "dawsu-graph"],
        ),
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
        (
            "crates/dawsu-editor-nodal",
            &[
                "dawsu-foundation",
                "dawsu-editor",
                "dawsu-graph",
                "dawsu-hitsounding",
                "dawsu-editor-composer",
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
                "dawsu-audio-instruments",
                "dawsu-graph",
                "dawsu-graph-audio",
                "dawsu-editor-nodal",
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
            ],
        ),
    ];

    for (crate_path, allowed) in cases {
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
        "ort",
        "reqwest",
        "serde",
        "serde_json",
        "sha2",
        "vorbis_rs",
        "zip",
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
    // Legacy 1-entry ratchet: remove once `stem_separation.rs` drops `OnceLock<Result<...>>`.
    let legacy_allowed = ["crates/dawsu-application/src/stem_separation.rs"];
    let root = workspace_root();
    let mut violations = Vec::new();
    let mut seen_legacy = BTreeSet::new();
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
                    if let Some(&allowed) = legacy_allowed.iter().find(|&&p| p == rel) {
                        seen_legacy.insert(allowed);
                    } else {
                        violations.push(format!("{rel}:{line_no}: {line}"));
                    }
                }
            }
        }
    }
    let stale: Vec<&str> = legacy_allowed
        .into_iter()
        .filter(|p| !seen_legacy.contains(p))
        .collect();
    assert!(
        stale.is_empty(),
        "stale legacy_allowed entries in no_oncelock_result_in_production_code (remove them): {stale:?}"
    );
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
