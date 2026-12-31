# dawsu-foundation

Layer 1 shared primitives: atomic file writes (`safe_write`), canonical path helpers (`path`), time (`time`), sample/cue vocabulary (`samples`, `cue`), MIDI (`midi`), hashing (`digest`), and FFT (`fft`).

- Depend on the Rust standard library only — zero third-party or workspace dependencies (enforced by `tests/architecture/architecture.rs`).
- Route all workspace persisted file writes through `safe_write` and all `\\?\` verbatim-prefix stripping through `path` (`display_path`, `plain_os_path`).
- Keep MIDI types and timing in `src/midi.rs`, parsing in `src/midi/parse.rs` and encoding in `src/midi/encode.rs`.
- Verify changes with `cargo test -p dawsu-foundation --locked`.
