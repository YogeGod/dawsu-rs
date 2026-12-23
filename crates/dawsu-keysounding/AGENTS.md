# dawsu-keysounding

Layer 3 keysound domain: `KeysoundProject` model, piano-roll note editing (`editing.rs`), chord conflict detection/resolution (`chords/`), MIDI import with velocity & CC64 sustain (`midi_import.rs`), gameplay sync preview, and `[Keysounds]` difficulty planning (`generate.rs`).

- Depend only on `dawsu-foundation`, `dawsu-osu-format`, `dawsu-hitsounding` (workspace boundary enforced by `crates/dawsu-test-support/tests/architecture.rs`), `serde`, and `serde_json`. Never depend on audio threads, VST3 hosts, `dawsu-application`, or UI toolkits.
- Keep editing transforms deterministic and side-effect free so `dawsu-application` owns undo history and async audio bounce cleanly.
- Preserve CC64 sustain semantics (sound duration only — never shift note or gameplay object timestamps) and chord deduplication/flattening rules.
- Verify changes with `cargo test -p dawsu-keysounding --locked`.
