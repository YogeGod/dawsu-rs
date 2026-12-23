# dawsu-application

Thin use-case orchestrator (Layer 6): owns `Application` session state (9 cohesive `pub(crate)` sub-structs in `app_state.rs`, zero raw `pub` fields), command dispatch, async worker coordination, and O(1) `ViewStateToken` / `SceneSnapshot` projections.

- May reference workspace Layers 1–5 crates, `serde`, `serde_json`, and stdlib. Keep heavy native, ML, HTTP, and archive dependencies in their owning crates. Delegate VST3 sidecar lifecycle, plugin warning queues, bounce cancellation, and Mixer FX state/SHM processing to `dawsu-vst3`; `.osu` diffing, read-back verification, offline mixdown/encoding, export option DTOs, index allocation, and Hitsound-only export to `dawsu-export`; and sound-set library/placement/link planning to `dawsu-sound-sets`.
- Must never reference: `egui`, `eframe`, `rfd`, `image`, or any UI toolkit.
- Keep `Application` view fields encapsulated (`legacy_pub_fields` is empty, `Application` stays at `<= 15` top-level sub-struct fields) and bump `view_revision` on every UI-visible mutation.
- Do not build new self-contained domain engines here — extract cohesive domains (`dawsu-songs`, `dawsu-export`, `dawsu-sound-sets`, `dawsu-vst3`) into sibling crates with their own `AGENTS.md` and `tests/architecture.rs`.
- Use `dawsu-songs` for Songs indexes and queries, and `dawsu-media-pool` for audio-file indexes and metadata queries. Keep Media Pool location selection, sample analysis, preview and import here.
- Module cap: `<= 600` target, `800` hard non-test LOC per `.rs` file (`#[cfg(test)]` excluded; standalone test files `<= 1,200` LOC). `dawsu-application` has **zero** remaining `LEGACY_MAX_NON_TEST_LOC` entries — keep every production file `<= 800` non-test LOC by splitting focused submodules first.
- `.dawsuhs` project files (`project_file`): a new store in the data folder that belongs to a map goes on the list in `project_file/stores.rs`, and a new session field gets a decision in `project_file/paths.rs`. Raise `project_file::FORMAT` whenever an older build would lose something. Never put a full path in the file or trust one from it.
- Persist user/project files via `dawsu_foundation::safe_write`; guard background in-flight flags with drop guards; never use `OnceLock<Result<...>>`.
