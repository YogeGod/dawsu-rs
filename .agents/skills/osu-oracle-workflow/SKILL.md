---
name: osu-oracle-workflow
description: osu!lazer and Mapset Verifier oracle workflows: authoring tests/fixtures/oracle-cases/*.osu, regenerating lazer-oracle snapshots, running --audio priming checks, bumping LazerOracle.csproj + packages.lock.json, or running tools/mv-oracle.
---

# osu! Oracle Workflow

Authoritative schemas, case catalogs, and env/flag defaults live in the repo's tool files (`tools/lazer-oracle/Program.cs`, `tools/lazer-oracle/README.md`, `tests/fixtures/oracle-cases/README.md`, `tools/mv-oracle/README.md`). This skill covers exact commands, cross-file invariants, and completion gates.

## 1. Author `tests/fixtures/oracle-cases/*.osu`

Every `.osu` under `tests/fixtures/oracle-cases/` is marked `-text` in `.gitattributes`, uses CRLF line endings, and is auto-discovered by `crates/dawsu-hitsounding/tests/oracle.rs`, `crates/dawsu-hitsounding/tests/generate.rs`, and `crates/dawsu-application/tests/mv_cases.rs`.

### Hand-made cases

1. Create a minimal `osu file format v14` map targeting one rule the save pack omits (copy the header shape from `tests/fixtures/oracle-cases/before-first-line.osu` and preserve CRLF bytes).
2. Update the exact case count in `crates/dawsu-hitsounding/tests/oracle.rs` (`the_hand_made_slider_velocity_cases_match_lazer`, `assert_eq!(oracle_case_files().len(), ...)`).
3. Add a one-line entry in `tests/fixtures/oracle-cases/README.md`.
4. Regenerate committed snapshots (Section 2) so `header.input_sha256` matches the new raw bytes.

### Rasterizer cases (`raster-*.osu`)

Generate `raster-*.osu` files from Rust; edit the Rust case definitions rather than editing the `.osu` files directly.

1. Name every case with a `"raster-"` prefix and avoid other `"raster-` string literals in `crates/dawsu-hitsounding/tests/volume_raster.rs` (`oracle.rs` asserts `writer.matches("\"raster-").count() == cases.len()`).
2. Add or update the case in `raster_cases()` inside `crates/dawsu-hitsounding/tests/volume_raster.rs`, keeping `VolumeEnvelope::new(vec![pt(...)])` on a **single line** before `\n        ),` (`oracle.rs`'s `raster_case_curves_match_the_ones_that_wrote_the_outputs` formats `curve.points` into a single-line string and checks literal substring containment in `volume_raster.rs`).
3. Add the matching `(name, curve, kept_sounds, covered_count)` entry to `raster_cases()` inside `crates/dawsu-hitsounding/tests/oracle.rs`.
4. Update both `assert_eq!(cases.len(), ...)` guards (`volume_raster.rs` and `oracle.rs`), the total `oracle_case_files().len()` count in `oracle.rs`, and `tests/fixtures/oracle-cases/README.md`.
5. Write the `.osu` bytes with `DAWSU_WRITE_RASTER_CASES` set:
   - POSIX: `DAWSU_WRITE_RASTER_CASES=1 cargo test -p dawsu-hitsounding --locked --test volume_raster rasterizer_output_matches_committed_oracle_inputs`
   - PowerShell: `try { $env:DAWSU_WRITE_RASTER_CASES="1"; cargo test -p dawsu-hitsounding --locked --test volume_raster rasterizer_output_matches_committed_oracle_inputs } finally { Remove-Item Env:DAWSU_WRITE_RASTER_CASES -ErrorAction SilentlyContinue }; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }`
6. Regenerate committed snapshots (Section 2).

**Done when:** `.osu` files, `tests/fixtures/oracle-cases/README.md`, updated count assertions, and regenerated `tests/fixtures/lazer-oracle/oracle-cases/*.osu.json` are aligned, and `cargo test -p dawsu-hitsounding --locked --test oracle --test volume_raster --test generate` passes with zero mismatches.

## 2. Regenerate `lazer-oracle` snapshots

Requires the .NET SDK matching `<TargetFramework>` in `tools/lazer-oracle/LazerOracle.csproj`.

### Committed fixtures (save pack + oracle cases)

1. If you changed the JSON schema in `tools/lazer-oracle/Program.cs`, increment `ResultFormatVersion` first.
2. Run from the repo root with **both** input directories:
   ```
   dotnet run -c Release --project tools/lazer-oracle -- tests/fixtures/lazer-oracle tests/fixtures/save-pack tests/fixtures/oracle-cases
   ```
   The tool stages output and replaces the entire output directory on success (`Directory.Delete` + `Directory.Move`); passing only one input folder deletes the other group's snapshots.
3. Verify consumers:
   ```
   cargo test -p dawsu-hitsounding --locked --test oracle
   ```
   `dawsu_test_support::oracle_result` checks `header.input_sha256` against raw `.osu` bytes, so any EOL or byte edit requires re-running step 2.

### Uncommitted local corpus

Write third-party corpus results under git-ignored `target/` and run against a read-only flat copy of the maps (`the_local_corpus_matches_lazer` reads `<workspace_root>/target/lazer-oracle-corpus/<basename-of-DAWSU_CORPUS>` regardless of `CARGO_TARGET_DIR`, scans only top-level `*.osu` files, and asserts the 10 Spike B map prefixes in `crates/dawsu-hitsounding/tests/oracle.rs`).

1. Run from the active checkout root with the corpus folder whose basename matches `DAWSU_CORPUS`:
   ```
   dotnet run -c Release --project tools/lazer-oracle -- target/lazer-oracle-corpus <copied-corpus-dir>
   ```
2. Run the corpus comparison with `--show-output` so a silent skip is visible:
   - POSIX: `DAWSU_CORPUS=<copied-corpus-dir> cargo test -p dawsu-hitsounding --locked --test oracle the_local_corpus_matches_lazer -- --show-output`
   - PowerShell: `try { $env:DAWSU_CORPUS="<copied-corpus-dir>"; cargo test -p dawsu-hitsounding --locked --test oracle the_local_corpus_matches_lazer -- --show-output } finally { Remove-Item Env:DAWSU_CORPUS -ErrorAction SilentlyContinue }; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }`

**Done when:** Both `tests/fixtures/lazer-oracle/save-pack/` and `tests/fixtures/lazer-oracle/oracle-cases/` are intact, every diff in `tests/fixtures/lazer-oracle/` is accounted for, and `cargo test -p dawsu-hitsounding --locked --test oracle` passes (plus `corpus: N maps compared, 0 with mismatches` when running the corpus check).

## 3. Run `--audio` priming checks

`--audio` decodes `.mp3`, `.ogg`, and `.wav` files with BASS configured like osu!lazer (`BASS_CONFIG_MP3_OLDGAPS=1`, `Decode | Prescan | Float`; exact thresholds and JSON fields are in `tools/lazer-oracle/Program.cs` and `tools/lazer-oracle/README.md`).

1. Write outputs under git-ignored `target/` (keep third-party songs uncommitted; commit only CC0 or self-generated fixtures if adding a permanent regression test):
   ```
   dotnet run -c Release --project tools/lazer-oracle -- --audio target/lazer-oracle-audio <song-or-fixture-dir>
   ```
2. Confirm `header.mp3_oldgaps` is `1` in every generated JSON.
3. Compare `sample_rate`, `channels`, `decoded_frames`, and `first_frame_above` against `crates/dawsu-audio/src/decode.rs` (run any `--audio` parity test in `crates/dawsu-audio/tests/` if present, otherwise inspect or run a targeted comparison; watch for MP3 priming divergence between `BASS_CONFIG_MP3_OLDGAPS=1` and gapless decoding).

**Done when:** `--audio` exits `0`, every generated JSON shows `mp3_oldgaps: 1`, and every checked track's `sample_rate`, `channels`, `decoded_frames`, and `first_frame_above` either match `dawsu-audio` within the task's tolerance or have the exact frame/ms delta recorded.

## 4. Bump `LazerOracle.csproj` and `packages.lock.json`

Moving the osu!lazer pin keeps all four rulesets locked to one exact release and lands together with its regenerated snapshots in a single commit (ADRs 0026 and 0032).

1. Update all five `PackageReference` versions in `tools/lazer-oracle/LazerOracle.csproj` to the same target release (`ppy.osu.Game`, `ppy.osu.Game.Rulesets.Osu`, `Taiko`, `Catch`, `Mania`). Match `<TargetFramework>` to the .NET version that release targets.
2. Re-evaluate and verify the NuGet lock file:
   ```
   dotnet restore tools/lazer-oracle/LazerOracle.csproj --force-evaluate
   dotnet restore tools/lazer-oracle/LazerOracle.csproj --locked-mode
   ```
   Leave known NuGet vulnerability warnings on transitive packages untouched unless the new lazer release updates them (`tools/lazer-oracle/README.md`).
3. Regenerate all committed snapshots (Section 2).
4. Audit `git diff tests/fixtures/lazer-oracle/` beyond `header.lazer_version`. Any changed hit-object timing, slider value, sample, or lookup name signals a behavioral shift in lazer: update and verify the matching Rust code (lazer ports live across `crates/dawsu-hitsounding`, `crates/dawsu-osu-format`, `crates/dawsu-editor`, `crates/dawsu-application`, and `crates/dawsu-songs`), and stop for approval before changing `.osu` serialization semantics.
5. Run `git grep` for the previous lazer release version and commit SHA across `tools/lazer-oracle/`, `docs/`, and `THIRD-PARTY-NOTICES.md`, updating every active pin note (update `THIRD-PARTY-NOTICES.md` when ported Rust code also advances).
6. Commit `LazerOracle.csproj`, `packages.lock.json`, `tests/fixtures/lazer-oracle/**`, and matching Rust/doc changes together.

**Done when:** `dotnet restore tools/lazer-oracle/LazerOracle.csproj --locked-mode` succeeds, all committed snapshots show the new `header.lazer_version`, every non-header snapshot diff is accounted for, pin notes are updated, and `cargo test -p dawsu-hitsounding -p dawsu-osu-format --locked` passes (plus the full workspace gate via `verify-dawsu` if Rust code changed).

## 5. Run `tools/mv-oracle` (Mapset Verifier)

Mapset Verifier (MV) is GPL-3.0. Run it strictly as an external local process over loopback HTTP (`tools/mv-oracle/server.mjs`) and consume only its JSON output; keep MV source code and message strings out of `dawsu!` crates. Currently Windows-only (`win-x64`, `MapsetVerifier.exe`, `taskkill`, and hardcoded `E:/dawsu-build/tmp`); see `tools/mv-oracle/README.md` for machine-local env/flag defaults.

1. **Build MV once per pin** (`MV_SHA` in `tools/mv-oracle/oracle.mjs`; exits `2` `SKIP` if `MV_SOURCE_DIR` or `dotnet` is missing; first build needs NuGet network):
   ```
   node tools/mv-oracle/build.mjs
   ```
2. **Generate before/after cases** (`save`, `edit`, and `hsspread` write paths; wipe guards refuse non-empty `MV_CASES_DIR` without `manifest.txt` or non-empty sibling `work/` without `inputs/`):
   ```
   cargo test -p dawsu-application --locked --test mv_cases -- --ignored --nocapture
   ```
3. **Run the oracle and its unit tests:**
   ```
   node tools/mv-oracle/run.mjs
   node --test tools/mv-oracle/oracle.test.mjs
   ```

### Results, allowlist, and pin bumps

- **Exit codes (`run.mjs`):** `0` when `failed === 0` (verify `passed > 0` — an all-skipped run or `--allow-skip` also exits `0`), `1` on any new `Problem`/`Warning`/`Error` or `after/` HTTP error/timeout, `2` when MV exe or cases are missing.
- **Allowlist:** `tools/mv-oracle/expected-new-issues.json` (`{ "case", "key", "reason" }`, `"case": "*"` matches all cases, one occurrence cancelled per entry). Obtain explicit owner approval before adding any entry.
- **Pin bumps:** Update `MV_SHA` in `tools/mv-oracle/oracle.mjs` and the pinned SHA notes in `tools/mv-oracle/README.md`, rebuild (`build.mjs`), re-run steps 2–3, and commit `expected-new-issues.json` with the new pin.

**Done when:** `node tools/mv-oracle/run.mjs` (without `--allow-skip`) exits `0` with `passed > 0` and `0 failed`, every `SKIP`ped case in `target/mv-oracle/report.json` is audited, any allowlist additions are owner-approved, and `node --test tools/mv-oracle/oracle.test.mjs` passes.
