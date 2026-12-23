# dawsu-audio-instruments

Layer 4 instrument engine: pure-Rust `.sf2`/`.sfz` samplers, live MIDI input (`midir`), offline bounce helpers, VST3 plugin scanner, and Protocol v4 (`DVH4`) shared-memory/pipe client (`host.rs`, `shm.rs`) for `native/vst3-host`.

- Depend only on `dawsu-foundation` (workspace boundary enforced by `crates/dawsu-test-support/tests/architecture.rs`), `midir`, `serde`, and `serde_json`. Never depend on `dawsu-application` or UI toolkits.
- Keep `ShmBlock`, `ShmEvent`, `ShmProcessContext`, flags, and stdin/stdout control commands in exact lockstep with `native/vst3-host/host.cpp`.
- Unsafe & IPC safety: never form `&mut` over cross-process shared memory (use raw field pointers); never hold `&*ptr` across `&mut *ptr`; sanitize `NaN`/`Inf` to `0.0`; keep `OWNER` unused (never attach cross-process `GWLP_HWNDPARENT`, which deadlocks UI threads); avoid double-wrapping `HostError::Crashed` after timeouts.
- Keep `sfz.rs`, `scanner.rs`, and `host.rs` within the 800 non-test LOC cap by extracting submodules before growing them.
- Verify changes with `cargo test -p dawsu-audio-instruments --locked`.
