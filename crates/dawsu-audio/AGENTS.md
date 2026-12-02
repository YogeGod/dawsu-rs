# dawsu-audio

Real-time audio decoding, mixing, clock/DLL, PDC, and platform output backends (Layer 4 · Engines).

- May reference: `dawsu-foundation`, `cpal`, `symphonia`, `signalsmith-stretch`, `serde`, and Win32/ASIO cfg-gated backends.
- Must never reference: `dawsu-osu-format`, `dawsu-hitsounding`, `dawsu-keysounding`, `dawsu-editor*`, `dawsu-graph*`, `dawsu-application`, or any UI toolkit.
- Real-time callback safety: zero heap allocations, locks, or blocking syscalls on the audio callback thread (verified by `tests/rt_no_alloc.rs`); communicate via lock-free SPSC rings (`src/ring.rs`).
- DSP & Win32 safety: sanitize `NaN`/`Inf` to `0.0` before and after limiting/DSP; declare Win32 event handles *before* COM audio clients that borrow them (`Release()` before `CloseHandle()`).
- Module cap: <=600 target, 800 hard non-test LOC per `.rs` file (`#[cfg(test)]` excluded). Do not add features to `src/lib.rs` (legacy monolith) — extract decoder, mixer, playback engine, telemetry, and device enumeration into dedicated modules first (+25 LOC hotfix margin in ratchet).
