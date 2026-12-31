# dawsu-audio

Real-time audio decoding, mixing, clock/DLL, PDC, and platform output backends (Layer 4 · Engines).

- May reference: `dawsu-foundation`, `cpal`, `symphonia`, `signalsmith-stretch`, `serde`, and Win32/ASIO cfg-gated backends.
- Must never reference: `dawsu-osu-format`, `dawsu-hitsounding`, `dawsu-keysounding`, `dawsu-editor*`, `dawsu-application`, or any UI toolkit.
- Real-time callback safety: zero heap allocations, locks, or blocking syscalls on the audio callback thread (verified by `tests/crates/dawsu-audio/rt_no_alloc.rs`); communicate via lock-free SPSC rings (`src/ring.rs`).
- DSP & Win32 safety: sanitize `NaN`/`Inf` to `0.0` before and after limiting/DSP; declare Win32 event handles *before* COM audio clients that borrow them (`Release()` before `CloseHandle()`).
- Module cap: <=600 target, 800 hard non-test LOC per `.rs` file (`#[cfg(test)]` excluded). Keep `src/lib.rs` as a thin re-export facade and place new features in focused submodules (`output.rs`, `stretcher.rs`, `fx_graph.rs`, `mixer.rs`, `engine.rs`, `stream_render.rs`, `decode.rs`).
