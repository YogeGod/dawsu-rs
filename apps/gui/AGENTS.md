# dawsu-native (`apps/gui`)

Pure-Rust `eframe`/`egui` desktop frontend (Layer 7): rendering, input routing, layout chrome, dialogs, and OS file pickers (`rfd`).

- May reference `dawsu-foundation`, `dawsu-editor`, `dawsu-application`, `dawsu-hitsounding`, `dawsu-updater`, `dawsu-ui`, `eframe`, `image`, `rfd`, `serde`, and `serde_json`; `dawsu-test-helper` only as an optional dependency behind the `test-helper` feature (test builds; code in `src/test_helper/`, never in `default`).
- Must never reference: `dawsu-osu-format`, `dawsu-audio`, `dawsu-audio-instruments`, `dawsu-keysounding`, or `dawsu-editor-composer` directly — go through `dawsu-application`.
- Use `dawsu-ui` for shared controls, colours, sizing and palette state. Keep font registration, desktop widget integration and scheme persistence here. Preserve the public `dawsu_native::theme` exports used by the workbench.
- Keep domain and editing logic in the workspace crates. Read editor state via `ViewStateToken` + `SceneSnapshot` and mutate it via `Application` commands and methods. Use `dawsu-updater` for update networking, verification, and launch.
- Keep `eframe::App::update` strictly non-blocking (<16 ms): no `thread::sleep`, synchronous image decode, full-folder scans, pipe reads, or raw `fs::write` over live files; cap GPU texture caches.
- Module cap: <=600 target, 800 hard non-test LOC per `.rs` file (`#[cfg(test)]` excluded). Split the files over the cap (`timeline.rs`, `lib.rs`, `roll.rs`, `prefs.rs`, `inspector.rs`) into cohesive submodules before adding features (+25 LOC hotfix margin in ratchet).
- Cover new UI flows in `tests/apps/gui/unit/smoke_tests/` (`egui_kittest`). Changes to saving or exporting maps also get a manual check on a copied map before the merge (root `AGENTS.md`, Native GUI check).
- Spec images: render real-UI mockups (test-only `tests/apps/gui/unit/mockups/`) per [docs/MOCKUPS.md](../../docs/MOCKUPS.md).
- New egui companion crate: check it targets egui 0.37 (same minor) before adding it; mixed minors give duplicate `egui::Ui` types.
