# dawsu-test-helper

GUI Test Helper, test builds only (plan `2026-12-11-gui-test-helper`): message protocol, drop-folder IO, app lock, idea folder rules, `dawsu-helper` CLI (Claude Code side).

- Boundary: dev-tool domain with own file format + lifecycle. No egui, no editor state, no audio. UI lives in `apps/native/src/test_helper/`.
- Allowed deps: `dawsu-foundation`, `serde`, `serde_json`, `image` (`png`, `gif` only; owner approved `gif` + `color_quant` for test builds only), stdlib.
- Never in a release: dawsu-native takes this crate only as `optional = true` behind `test-helper`, never in `default`. No release path (`release.yml`, `tools/package-*`, `installer/`) may name `test-helper`. Enforced by `crates/dawsu-application/tests/architecture.rs` and `tools/verify-handoff.test.mjs` (`cargo tree`: no `dawsu-test-helper`, `gif`, `color_quant` in a default build).
- Marker: `marker.rs` holds `DAWSU_TEST_HELPER_MARKER` bytes, kept through the linker by `marker::keep()` in `AppLock::acquire`. `package-release.ps1`, `package-linux.sh`, `package-macos.sh` and `release.yml` refuse an exe holding them (also `-SkipBuild`); `make-test-build.ps1` requires them. Scans use the bytes, never the feature name. Change bytes and scans together; `verify-handoff.test.mjs` reads the bytes from `marker.rs`.
- Test builds only via `tools/make-test-build.ps1` (own `--target-dir`, never `<repo>\target`).
- Channel rules: write with `safe_write::create` (never replace); read only names matching `^\d{13}-\d+-\d+-[a-z_]+\.json$`; claim with a hard link into `claimed\` (a Windows `fs::rename` through an open handle lets two readers win); at most once; 64 KiB cap; unknown kinds skipped.
- Inbound messages carry ids, never paths. Check every id with its allowlist; resolve idea folders only through `resolve_idea_dir` (containment check). Never create a missing idea folder. Inbound messages never run programs, open URLs or touch map folders.
- Bug folders (`recording.rs`, `bug.rs`): crop first, then PNG `Fast` + `Adaptive` (never `Default`); keep only box PNGs, 64 MiB cap; new folder via `create_dir` (never reuse), files via `safe_write::create`; map path only, never map or audio bytes.
- Checklist (`checklist.rs`, `checklist/`): only `dawsu-helper checklist build` writes `checklist.json` and `builds.json`, list first, `builds.json` last (only for a new build). git runs as `git --no-pager -C <repo> -c core.quotepath=off`. Tick key is the item's own `(build key, hash)`; a dirty build key is `<sha>-dirty-<fingerprint8>`. A moved CHANGELOG bullet is not new. Run-log heading variants are fixtures in `tests/fixtures/run-logs/`; add a fixture before changing the parser.
- NTFS: scan with `entry.file_type()`, size with live `fs::metadata(&path)`.
- Tests offline, in `Scratch` folders only. Verify: `cargo nextest run -p dawsu-test-helper`. Feature on (gate step 4d + CI): `cargo clippy -p dawsu-native -p dawsu-test-helper --features dawsu-native/test-helper --all-targets --locked -- -D warnings` and `cargo test` (or `nextest run`) with the same `-p`/`--features`.
- Owner docs: `docs/wiki/GUI-Test-Helper.md` (privacy, test-build fidelity, 1920x1080 recording limit). Update it when behaviour the owner sees changes.
- Module cap: 600 non-test LOC target, 800 hard cap per Rust file.
