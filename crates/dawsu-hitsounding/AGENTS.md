# dawsu-hitsounding

Layer 3 hitsound domain: hitsound model, compile/decompile, osu!lazer geometry/slider/timing parity (`lazer/`), multi-diff Copy & Generate, volume envelope/raster, slider-end mute, cross-diff integrity, canonical lane/sample naming (`rules.rs`), drum maps & Cradle/GGD parser (`drums*`), and sound-set core types.

- Depend only on `dawsu-foundation`, `dawsu-osu-format` (workspace boundary enforced by `crates/dawsu-test-support/tests/architecture.rs`), `roxmltree`, `serde`, and `serde_json`. Keep audio playback, file dialogs, and UI out of this crate.
- Respect osu! Ranking Criteria: never add automated hitsound placement (enforced by `architecture.rs`); preserve 5% slider-end mutes and byte-identical untouched `.osu` lines.
- Keep canonical lane/sample naming (`lane_name`, `project_lane_key`, `slot_name`, `played_beatmap_files`) centralized in `rules.rs` so `dawsu-export`, `dawsu-sound-sets`, `dawsu-editor-composer`, and `dawsu-application` share one source of truth.
- Verify timing, slider, combo, or hitsound rule changes with `cargo test -p dawsu-hitsounding --locked` and `tools/lazer-oracle` (`.agents/skills/osu-oracle-workflow/SKILL.md`).
- Split legacy/near-cap files (`copy.rs`, `model.rs`, `compile.rs`, `drums.rs`) into submodules before expanding them.
