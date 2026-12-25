# dawsu-application

Thin use-case orchestrator (Layer 6): owns `Application` session state (9 cohesive `pub(crate)` sub-structs in `app_state.rs`, zero raw `pub` fields), command dispatch, async worker coordination, and O(1) `ViewStateToken` / `SceneSnapshot` projections.

- May reference workspace Layers 1–5 crates, `serde`, `serde_json`, and stdlib. Keep heavy native, ML, HTTP, and archive dependencies in their owning crates. Delegate VST3 sidecar lifecycle, plugin warning queues, bounce cancellation, and Mixer FX state/SHM processing to `dawsu-vst3`; `.osu` diffing, read-back verification, offline mixdown/encoding, export option DTOs, index allocation, and Hitsound-only export to `dawsu-export`; and sound-set library/placement/link planning to `dawsu-sound-sets`.
- Must never reference: `egui`, `eframe`, `rfd`, `image`, or any UI toolkit.
- Keep `Application` view fields encapsulated (`legacy_pub_fields` is empty, `Application` stays at `<= 15` top-level sub-struct fields) and bump `view_revision` on every UI-visible mutation.
- Do not build new self-contained domain engines here — extract cohesive domains (`dawsu-songs`, `dawsu-export`, `dawsu-sound-sets`, `dawsu-vst3`) into sibling crates with their own `AGENTS.md` and architecture test.
- Use `dawsu-songs` for Songs indexes and queries, and `dawsu-media-pool` for audio-file indexes and metadata queries. Keep Media Pool location selection, sample analysis, preview and import here.
- Module cap: `<= 600` target, `800` hard non-test LOC per `.rs` file (`#[cfg(test)]` excluded; standalone test files `<= 1,200` LOC). `dawsu-application` has **zero** remaining `LEGACY_MAX_NON_TEST_LOC` entries — keep every production file `<= 800` non-test LOC by splitting focused submodules first.
- `.dawsuhs` project files (`project_file`): a new store in the data folder that belongs to a map goes on the list in `project_file/stores.rs`, and a new session field gets a decision in `project_file/paths.rs`. Raise `project_file::FORMAT` whenever an older build would lose something. Never put a full path in the file or trust one from it.
- A map that was renamed or moved (`project_file/moved`): each open looks for its earlier records on the worker and renames them before `load`. A new store also gets its place in `places_of_mapset` or `places_of_map` in `project_file/stores.rs`, and in `rename_rows` when it has rows per difficulty.
- An open project (`open_project`) is a normal map in a working folder, so other code needs no special case. A new session field also gets a decision in `open_project/content.rs`: work or view. Anything that writes the osu! folder, or tells osu! to reload, checks `project_file()` first. `ProjectSave` is the whole Save sequence: a new step after Save goes in it, and `is_busy` stays true until the file is written. Only Export to osu! (`project_file/to_osu`) writes the osu! folder for a project: `plan` reads and lists, `write` does exactly that plan under the journal.
- Persist user/project files via `dawsu_foundation::safe_write`; guard background in-flight flags with drop guards; never use `OnceLock<Result<...>>`.

## Tests

- **One program for the integration tests:** put a new file in `tests/it/` and add it to `tests/it/main.rs`. Every other file directly in `tests/` becomes a program of its own that links the whole application again.
