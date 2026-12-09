# AGENTS.md — `dawsu-sample-editor`

Layer 4 pure-Rust offline hitsound DSP engine.

- **Allowed internal deps:** `dawsu-foundation`, `dawsu-audio` only. No UI, no VST3 process hosting, no beatmap/document types, no filesystem I/O.
- **Safety invariants:**
  - Always sanitize `NaN`/`Inf` to `0.0` on input and output.
  - Cap input duration (`<= 30 s` in Phase D1) and downsample `> 48 kHz` sources via anti-aliased Kaiser-windowed sinc resampling.
  - Run DC-offset removal strictly *before* Fade-In/Fade-Out so fade endpoints remain exact `0.0`.
  - Keep every `.rs` file <= 800 non-test LOC (target <= 550).
