# dawsu-export

Layer 4 output engine: owns audio encoding (`vorbis`, `mixdown`), custom sample index allocation (`mix_index`), bounded `.osu` line diffing (`osu_diff`), 4-part read-back verification (`verify`), and isolated Hitsound-only folder export (`hitsound_only`).

- Preserve encoder profiles, stream serials, PCM scaling (`* 32768.0` for WAV16 mixdown), and output bytes used for mix reuse. Sanitize non-finite (`NaN`/`Inf`) samples to `0.0` and guard WAV RIFF size overflow and zero channels/rate.
- Compare encoders on the same platform. Test file workflows on scratch copies.
- Enforce `check_map_path` + canonical root containment before reading or writing relative mapset paths (`has_contents`, `hitsound_only`). Check all names before creating output, reuse byte-identical files, and publish new files with `dawsu_foundation::safe_write`.
- Keep `PlannedFile` verification/cache internals private; preserve 3-stage fail-fast pre-write verification order (`verify_planned_files_pre_write`).
- Depend only on `dawsu-audio`, `dawsu-foundation`, `dawsu-hitsounding`, `dawsu-osu-format`, `serde`, `vorbis_rs` (enforced by `tests/crates/dawsu-export/architecture.rs`). Never depend on `dawsu-application` or a UI toolkit.
