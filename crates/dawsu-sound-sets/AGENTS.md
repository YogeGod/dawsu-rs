# dawsu-sound-sets

- Own the sound-set library around `.dawsuset` files: reading set files, the library index and list, library file names and ids, Save selection as sound set (the library write), the per-mapset snapshot record, and the link record kept in the project.
- `.dawsuset` model, parsing, snapshot planning and placement maths stay in `dawsu-hitsounding::sound_sets`.
- Application owns the glue: `Application` state, undo, pending files, sample decode, lane keys of the project file and `view_revision`.
- Depend only on `dawsu-foundation`, `dawsu-osu-format`, `dawsu-hitsounding`, `serde`, `serde_json` (checked by `tests/architecture.rs`). Never on `dawsu-application` or a UI toolkit.
- Keep persisted JSON field names (snapshot record, project links) stable. Write files only through `dawsu_foundation::safe_write`. Never trust `DirEntry::metadata()`; read live `fs::metadata`. Test with scratch folders.
