# dawsu-editor-composer

Layer 5 editing composer: manual timeline editing operations, batch transforms (`batch.rs`), lane/colour edits (`lane_edit.rs`, `colors.rs`), sound-set hitnormal actions (`sound_sets.rs`), and range/volume workflows (`workflows.rs`) built on `dawsu-editor`.

- Depend only on `dawsu-foundation`, `dawsu-editor`, `dawsu-hitsounding` (and `dawsu-keysounding` if needed; enforced by `crates/dawsu-test-support/tests/architecture.rs`). Never depend on audio, `dawsu-application`, or UI toolkits.
- Route every document mutation through `EditHistory` so multi-hit, batch, and sound-set actions undo and redo cleanly in one step.
- Split `src/lib.rs` (legacy >800 LOC ratchet with minimal headroom) into focused submodules before adding new methods.
- Verify changes with `cargo test -p dawsu-editor-composer --locked`.
