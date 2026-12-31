# dawsu-sample-analysis

- Own the pure sample analysis engines: the acoustic and filename drum classifier (`drum_classify`), sample fingerprints with the `.dawsufp` cache, tags and similarity ranking (`sample_fingerprint`), and the FFT spectrum and pitch analyser (`spectrum`).
- Boundary rationale: these are self-contained analysis engines with no session state; `crates/dawsu-application/AGENTS.md` says such engines must not be built in the orchestrator.
- Application owns the glue: Drum Map assembly from lanes, background jobs, caches tied to `Application` state and `view_revision`. It re-exports these modules so `apps/gui` paths stay the same.
- Depend only on `dawsu-foundation`, `dawsu-audio` (sample decode), `serde`, `serde_json` (checked by `tests/crates/dawsu-sample-analysis/architecture.rs`). Never on `dawsu-application` or a UI toolkit.
- Analysis only: nothing here may generate or place hits (osu! RC). Write cache files only through `dawsu_foundation::safe_write`. Keep the `.dawsufp` JSON field names stable. Test with scratch folders.
- **GPT-6.3 Astra writes the code that decides what a sound is (owner, 2026-12-25):** `drum_classify` here and the Drum Map auto-detect in `dawsu-application`.
  - **Answer key: the name the maker gave the sound** (a drum map, the name inside the file, the file name). The ear is a second opinion: blind on 49 named drums, Astra had 39 and 38 right in two runs, dawsu! 40, with different mistakes. A sound without a maker's name counts only when ear and dawsu! agree (9 of 10 right). Ask the owner about the rest, at most five at a time.
  - **Score before and after on whole kits that the rules were not tuned on**, per kind of drum, and put both numbers in the PR.
