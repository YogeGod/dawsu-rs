# dawsu-stems

On-demand local CPU drum stem separation using HT-Demucs ONNX (Layer 4 · Engines).

- May reference: `dawsu-foundation`, `ort`, `reqwest`, `sha2`, `zip`, and stdlib.
- Must never reference: `dawsu-osu-format`, `dawsu-hitsounding`, `dawsu-keysounding`, `dawsu-audio*`, `dawsu-editor*`, `dawsu-application`, or any UI toolkit (except `dawsu-audio` in `[dev-dependencies]` for WAV roundtrip tests).
- Never write into osu! mapset folders — model, runtime, and separated stem WAVs live under caller-supplied `<app_data>`.
- Pin and verify SHA-256 + byte size before installing downloaded runtimes, models or free SoundFonts (`download_folder_atomic`); persist via `dawsu_foundation::safe_write::rename_waiting` and configure HTTP connect/I/O timeouts.
- Never cache fallible ONNX Runtime initialization in `OnceLock<Result<...>>`; keep init retryable via `Mutex<Option<...>>`.
- Module cap: <=600 target, 800 hard non-test LOC per `.rs` file (`#[cfg(test)]` excluded).
