# dawsu-editor-composer

Layer 5 editing composer: manual timeline editing operations, batch transforms (`batch.rs`), lane/colour edits (`lane_edit.rs`, `colors.rs`), sound-set hitnormal actions (`sound_sets.rs`), and range/volume workflows (`workflows.rs`) built on `dawsu-editor`.

- Depend only on `dawsu-foundation`, `dawsu-editor`, `dawsu-hitsounding` (and `dawsu-keysounding` if needed; enforced by `tests/architecture/architecture.rs`). Never depend on audio, `dawsu-application`, or UI toolkits.
- Route every document mutation through `EditHistory` so multi-hit, batch, and sound-set actions undo and redo cleanly in one step.
- Keep the `ToolTarget` implementation in `src/tools.rs` and lane, selection and moment volume edits in `src/volume.rs`.
- Verify changes with `cargo test -p dawsu-editor-composer --locked`.
