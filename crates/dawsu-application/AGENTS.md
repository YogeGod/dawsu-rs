# dawsu-application

Thin use-case orchestrator (Layer 6): owns `Application` session state, command dispatch, async worker coordination, and O(1) `ViewStateToken` / `SceneSnapshot` projections.

- May reference workspace Layers 1–5 crates, `serde`, `serde_json`, and stdlib. Keep heavy native, ML, HTTP, and archive dependencies in their owning crates. Delegate `.osu` diffing, read-back verification, offline mixdown/encoding, index allocation, and Hitsound-only export to `dawsu-export`, and sound-set library/placement/link planning to `dawsu-sound-sets`.
- Must never reference: `egui`, `eframe`, `rfd`, `image`, or any UI toolkit.
- Keep `Application` view fields `pub(crate)` and bump `view_revision` on every UI-visible mutation (ratchet down legacy `pub` fields in `src/lib.rs`, never add new ones).
- Do not build new self-contained domain engines here — extract cohesive domains (`dawsu-songs`, `dawsu-export`, `dawsu-sound-sets`) into sibling crates with their own `AGENTS.md` and `tests/architecture.rs`.
- Use `dawsu-songs` for Songs indexes and queries, and `dawsu-media-pool` for audio-file indexes and metadata queries. Keep Media Pool location selection, sample analysis, preview and import here.
- Module cap: <=600 target, 800 hard non-test LOC per `.rs` file (`#[cfg(test)]` excluded). Never expand existing >800-LOC files (`output.rs`, `mixes.rs`, `keysound_session.rs`, `export.rs`, etc.) for new features — split focused submodules first (+25 LOC emergency hotfix margin in ratchet).
- Persist user/project files via `dawsu_foundation::safe_write`; guard background in-flight flags with drop guards; never use `OnceLock<Result<...>>`.
