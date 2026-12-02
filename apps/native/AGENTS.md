# dawsu-native (`apps/native`)

Pure-Rust `eframe`/`egui` desktop frontend (Layer 7): rendering, input routing, layout chrome, dialogs, and OS file pickers (`rfd`).

- May reference: `dawsu-foundation`, `dawsu-editor`, `dawsu-application`, `dawsu-hitsounding`, `eframe`, `image`, `rfd`, `serde`, `serde_json`.
- Must never reference: `dawsu-osu-format`, `dawsu-audio`, `dawsu-audio-instruments`, `dawsu-graph*`, `dawsu-keysounding`, or `dawsu-editor-composer`/`nodal` directly — go through `dawsu-application`.
- Zero domain/editing/networking/crypto logic here. Read state via `ViewStateToken` + `SceneSnapshot`; mutate only via `Application` commands/methods. (`src/updater.rs` is legacy debt slated for `dawsu-updater`.)
- Keep `eframe::App::update` strictly non-blocking (<16 ms): no `thread::sleep`, synchronous image decode, full-folder scans, pipe reads, or raw `fs::write` over live files; cap GPU texture caches.
- Module cap: <=600 target, 800 hard non-test LOC per `.rs` file (`#[cfg(test)]` excluded). Split large views (`timeline.rs`, `export.rs`, `start.rs`, `main.rs`, `inspector.rs`) into cohesive submodules before adding features (+25 LOC hotfix margin in ratchet).
- Cover new UI flows in `src/smoke_tests.rs` (`egui_kittest`) alongside manual copied-map checks for OS window/audio/picker behavior.
