//! A store that is not on the list in `stores.rs` fails here.

use super::*;
use dawsu_test_support::{rust_source, workspace_root};
use std::collections::BTreeSet;

/// The production files that name something in the data folder after a map or its folder. A new
/// one is a new store: add it to `stores.rs` (packed, or not packed and why), then here.
const KEYED_BY_MAP: &[&str] = &[
    "dawsu-application/src/app_drum_vst/bounce.rs",
    "dawsu-application/src/base_layer/mod.rs",
    "dawsu-application/src/export/last_export.rs",
    "dawsu-application/src/export/transaction/journal.rs",
    "dawsu-application/src/export_manifest.rs",
    "dawsu-application/src/generate_receipt.rs",
    "dawsu-application/src/keysound_session/persistence.rs",
    "dawsu-application/src/mapset_overview/volume_curves.rs",
    "dawsu-application/src/original_snapshot.rs",
    "dawsu-application/src/original_snapshot/recovery_set.rs",
    "dawsu-application/src/pending.rs",
    "dawsu-application/src/pending/ownership.rs",
    "dawsu-application/src/project.rs",
    // The list itself.
    "dawsu-application/src/project_file/stores.rs",
    "dawsu-sound-sets/src/snapshot.rs",
];

#[test]
fn every_file_that_keys_data_by_a_map_is_known() {
    let crates = workspace_root().join("crates");
    let mut found = BTreeSet::new();
    for name in ["dawsu-application", "dawsu-sound-sets", "dawsu-export", "dawsu-vst3", "dawsu-live-sync", "dawsu-stems"] {
        for path in rust_source::collect_production_rs_files(&crates.join(name).join("src")) {
            let source = std::fs::read_to_string(&path).unwrap();
            let keyed = rust_source::non_test_lines(&source).iter().any(|(_, line)| {
                let code = line.split("//").next().unwrap_or("");
                code.contains("path_digest(") || code.contains("mapset_key(") || code.contains("sha256_hex(") && code.contains("to_string_lossy()")
            });
            let name = path.strip_prefix(&crates).unwrap().to_string_lossy().replace('\\', "/");
            // Test modules that a file other than `mod.rs` declares are listed as production files.
            if keyed && !name.contains("/tests/") && !name.ends_with("tests.rs") {
                found.insert(name);
            }
        }
    }
    let known: BTreeSet<String> = KEYED_BY_MAP.iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(found, known, "a new store must be in project_file/stores.rs");
}

/// Everything a full session leaves in the data folder is on one of the two lists.
#[test]
fn every_folder_dawsu_makes_for_a_map_is_on_the_list() {
    let scratch = Scratch::new("project-file-store-list");
    let here = Computer::new(&scratch, "here");
    let map = mapset(&scratch);
    fill_records(&here, &map);
    let mut app = crate::Application::headless_with_projects(here.data.clone());
    app.request_open(map);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while app.jobs.busy {
        app.poll();
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.command("addNumberedLayer");
    app.save();
    while app.jobs.busy {
        app.poll();
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let listed: BTreeSet<&str> = stores::PACKED.iter().copied().chain(stores::NOT_PACKED.iter().map(|(name, _)| *name)).collect();
    let made: Vec<String> = std::fs::read_dir(&here.data).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(made.len() > 5, "{made:?}");
    for name in made {
        assert!(listed.contains(name.as_str()), "{name} is not in project_file/stores.rs");
    }
}
