# dawsu-sample-analysis

- Own the pure sample analysis engines: the acoustic and filename drum classifier (`drum_classify`), sample fingerprints with the `.dawsufp` cache, tags and similarity ranking (`sample_fingerprint`), and the FFT spectrum and pitch analyser (`spectrum`).
- Boundary rationale: these are self-contained analysis engines with no session state; `crates/dawsu-application/AGENTS.md` says such engines must not be built in the orchestrator.
- Application owns the glue: Drum Map assembly from lanes, background jobs, caches tied to `Application` state and `view_revision`. It re-exports these modules so `apps/native` paths stay the same.
- Depend only on `dawsu-foundation`, `dawsu-audio` (sample decode), `serde`, `serde_json` (checked by `tests/architecture.rs`). Never on `dawsu-application` or a UI toolkit.
- Analysis only: nothing here may generate or place hits (osu! RC). Write cache files only through `dawsu_foundation::safe_write`. Keep the `.dawsufp` JSON field names stable. Test with scratch folders.
