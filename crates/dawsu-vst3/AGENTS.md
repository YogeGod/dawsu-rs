# dawsu-vst3

Layer 4 VST3 & Mixer FX engine: owns `Vst3Manager` (plug-in discovery, single-pick scan cache, isolated sidecar sessions, MIDI preview/bounce, drum export planner), instance-owned `Arc<PluginWarningQueue>` warnings, `BounceCancelToken`, and `MixerFxManager` (insert chains, weighted-DAG PDC routing, A/B banks, Single-Window Swap + Pin, undo/redo, and SHM effect processors).

- Depend only on `dawsu-audio`, `dawsu-audio-instruments`, `dawsu-foundation`, `dawsu-hitsounding`, `serde`, and `serde_json` (enforced by `tests/crates/dawsu-vst3/architecture.rs`). Never depend on `dawsu-application` or a UI toolkit.
- Keep `PluginWarningQueue` strictly instance-owned (`Arc<PluginWarningQueue>` on `Vst3Manager`, passed explicitly to workers) — never reintroduce process-global or thread-local warning statics.
- Gate `TestEffectHost`, `LiveBackend::Mock`, and test strip-insert helpers behind `#[cfg(any(test, feature = "mock-host"))]`; `mock-host` is opt-in for `[dev-dependencies]` only and must never be enabled in production `[dependencies]` or `default` features.
- Keep audio-thread teardown safe: remove/undo/redo/restore must push the rebuilt `MixerFxGraph` before unloading stale sidecar slots (`unload_slots_live`).
- Never send Win32 `OWNER` (`GWLP_HWNDPARENT`) to sidecar editors (`set_owner_hwnd` stays a no-op).
- Keep every `.rs` file <=600 target / <=800 hard non-test LOC.
