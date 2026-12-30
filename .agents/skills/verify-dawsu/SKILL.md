---
name: verify-dawsu
description: Verify the dawsu! Rust workspace before a commit, pull request, or release. Run Cargo checks and report actual test counts, corpus coverage, and any separately tested native GUI checks.
---

# Verify dawsu!

Run from the Rust checkout root with the toolchain in `rust-toolchain.toml`. Use the checkout's build notes for local prerequisites. Keep logs and test artifacts in scratch or ignored output directories.

## Fixture coverage

- Use the checked-in save pack and lazer oracle results under `tests/fixtures/`.
- For real-map tests, use `DAWSU_CORPUS` only when it names a verified directory of copied maps. A real directory and a nonzero map count are required. Use a copy for the current checkout or worktree. Keep links and the live osu! Songs folder outside the test path.
- Check the test's fixture requirements before running a corpus comparison. Use `DAWSU_DRUM_CORPUS` for copied drum fixtures and prepare optional oracle data when those checks are in scope. Record the inputs actually exercised.
- Capture test output with `--show-output`. Some corpus tests report a skip and return successfully when their inputs are absent. Report these as skipped coverage alongside Cargo's counts.

## Checks

Run `node tools/verify-handoff.mjs --auto` (`--nextest` uses `cargo-nextest`; see gitignored `AGENTS.local.md` if present for machine-local build cache and CI notes).

- **Local gate required:** Run it whenever Rust, Cargo, asset, or config files change.
- **What `--auto` leaves out:** For changes inside `crates/`, `apps/`, `tests/ui-workbench/` or the Rust tests in `tests/architecture/`, it tests the changed crates, the crates that use them, and `dawsu-test-support` (its tests scan every crate). It leaves out the editor build, stops after a failed format check, Clippy or structure test, and runs the GUI Test Helper tests only when helper code changed. It starts from the last commit of the branch that passed. GitHub runs every step in full. Without `--auto`, the script checks everything; use that for a release.
- **Single gate owner:** Implementer runs targeted tests during TDD plus the gate once before handoff; `/ready-review` runs only touched tests unless editing code; orchestrator skips re-running an unchanged green gate.

Individual commands (what `verify-handoff.mjs` wraps without `--auto`):

1. **Rust Clippy (CI gate):** `cargo clippy --workspace --all-targets --locked -- -D warnings`.
2. **Rust workspace tests:** `cargo test --workspace --locked` (add `-- --show-output` when auditing skipped corpus tests). For targeted `--release` unit benchmarks/tests (e.g. `songs_index_bench_5000`), pass `--lib` (`cargo test -p <crate> --lib --release --locked -- --ignored ...`) so Cargo does not recompile every integration test binary in release mode.
3. **Native editor build:** `cargo build -p dawsu-native --profile test --locked` (`verify-handoff.mjs` auto-resolves `CARGO_TARGET_DIR` / `cargo metadata` `target_directory` and pre-starts `sccache --start-server` on Windows). When building while a running `dawsu-native` locks a shared target dir or in parallel worktrees, override `CARGO_TARGET_DIR=<worktree>/target`.
4. **Native GUI smoke check (UI/workflow changes):** Automated headless smoke tests run inside `cargo test` via `egui_kittest` (`apps/native/src/smoke_tests/`). For changes to saving or exporting maps, also run the manual checklist on a copied map in built `dawsu-native` before the merge and record results in the PR. For other window and picker flows, and for sound that only the running app shows, name in the PR what the owner can try in the installed app after the merge. Name the checklist or list actions, expected and actual results. Mark unavailable checks unverified.
5. **osu!lazer oracle (format/timing/hitsound/fixture changes):** `dotnet run -c Release --project tools/lazer-oracle -- tests/fixtures/lazer-oracle tests/fixtures/save-pack tests/fixtures/oracle-cases`.
6. **Listening test (a change that can sound wrong while every test is green):** GPT-6.3 Astra follows [listening-test.md](listening-test.md).
7. Record any actual native window, picker, playback, or osu! import checks separately.

Run long commands in the background when supported and collect their final exit codes. Use `--offline` when the required dependencies are already cached and the session calls for an offline run.

## Report

For each command, include the result and observed passed, failed, ignored, or skipped counts where applicable. Name the first failing test or build error. Report corpus and native coverage separately with the fixture or platform used. Verify a suspected pre-existing failure against the plan's base in an independent checkout before assigning that cause. End with whether the evidence meets the plan's checks.
