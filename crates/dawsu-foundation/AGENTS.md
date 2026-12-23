# dawsu-foundation

Layer 1 shared primitives: atomic file writes (`safe_write`), canonical path helpers (`path`), time (`time`, `TimeOrderedList`), sample/cue vocabulary (`samples`, `cue`), MIDI (`midi`), hashing (`digest`), and FFT (`fft`).

- Depend on the Rust standard library only — zero third-party or workspace dependencies (enforced by `crates/dawsu-test-support/tests/architecture.rs`).
- Route all workspace persisted file writes through `safe_write` and all `\\?\` verbatim-prefix stripping through `path` (`display_path`, `plain_os_path`).
- Keep `src/midi.rs` (legacy >800 LOC ratchet) split into focused submodules before adding features.
- Verify changes with `cargo test -p dawsu-foundation --locked`.
