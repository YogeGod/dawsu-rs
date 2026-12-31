# dawsu-sound-sets

Layer 4 sound-set domain engine: owns `.dawsuset` library indexing/lookup/versioning and lazy update prompts (`library`), Save selection validation and item preparation (`save`), per-mapset snapshot records (`snapshot`), D6b moved-hitnormal/snapshot/rerender planning (`placement`), project link build/restore/acceptance (`links`), and the built-in hitsound pack presets (`pack_presets`: `hitsound-packs/*.json` slot mappings, their generated drum maps and `CREDITS.md`; mapping only, never pack audio).

- `.dawsuset` format model, parsing, and low-level snapshot/placement maths stay in `dawsu-hitsounding::sound_sets`.
- Application owns only session glue: `Application` state, undo/redo, pending files, audio decode, `view_revision`, and disk writes.
- Keep `compute_update_prompts` lazy on `load_entries` (zero disk reads during 60 Hz poll while scanning or up-to-date) and gate D6b snapshot fallback retries strictly on `snapshot.files.is_empty() && previous.is_some()`.
- Depend only on `dawsu-foundation`, `dawsu-osu-format`, `dawsu-hitsounding`, `serde`, `serde_json` (checked by `tests/crates/dawsu-sound-sets/architecture.rs`). Never on `dawsu-application` or a UI toolkit.
- Keep persisted JSON field names (snapshot record, project links) stable. Write files only through `dawsu_foundation::safe_write`. Never trust `DirEntry::metadata()`; read live `fs::metadata`. Test with scratch folders.
