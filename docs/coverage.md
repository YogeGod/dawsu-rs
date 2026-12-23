# Test coverage snapshot (2026-12-04)

A one-time line-coverage measurement with `cargo-llvm-cov`. It is **not a gate** and nothing in CI runs it.
Measured on `main` at `301f42c`, Windows 11, `cargo-llvm-cov 0.9.3`, `cargo-nextest 0.9.152`,
rustup component `llvm-tools-preview`.

## Commands

```sh
# One-time setup
cargo install cargo-llvm-cov --locked
rustup component add llvm-tools-preview

# Coverage run (separate target dir, so the normal build cache stays untouched)
CARGO_LLVM_COV_TARGET_DIR=E:/dawsu-build/cov-target \
  cargo llvm-cov nextest --workspace --summary-only --no-fail-fast

# Further reports from the same profile data (no test re-run)
CARGO_LLVM_COV_TARGET_DIR=E:/dawsu-build/cov-target cargo llvm-cov report --json --summary-only --output-path cov-summary.json
CARGO_LLVM_COV_TARGET_DIR=E:/dawsu-build/cov-target cargo llvm-cov report --lcov --output-path lcov.info
CARGO_LLVM_COV_TARGET_DIR=E:/dawsu-build/cov-target cargo llvm-cov report --html --output-dir html
# (the HTML entry page lands at html/html/index.html)

# Baseline for comparison
cargo nextest run --workspace --no-fail-fast
```

The reports themselves are not committed.

## Cost

| Run | Build | Tests (nextest Summary) | Wall total | Result |
|---|---|---|---|---|
| Normal `cargo nextest run --workspace` (warm shared cache) | 3m 53s | 64.9 s | 5m 13s | 1766 passed, 11 skipped |
| `cargo llvm-cov nextest --workspace` (warm `cov-target`, second run) | 2m 47s | 44.5 s | 3m 46s | 1766 passed, 11 skipped |
| `cargo llvm-cov nextest --workspace` (cold `cov-target`, first run) | 8m 49s | 54.1 s | 10m 09s | 1766 passed, 11 skipped |

- Both warm runs rebuilt the same 17 workspace crates (dependencies stayed cached), and the normal run first
  waited on a lock in the shared build directory. With one run each on a machine shared with other work, these
  numbers do not measure the coverage overhead; they only show it is not large. The cold row is the one-time
  cost of filling a fresh `cov-target`.
- Wall times include build, tests and report, and come from one run each on a machine shared with other work.
  In these runs the instrumented tests did not take longer than the normal ones.
- The warm re-run gave 82.04% lines (20 592 uncovered, against 20 582 in the first run); the numbers below come
  from the first run.
- Disk: `E:/dawsu-build/cov-target` is **14.5 GB** after the run. Delete it when it is no longer needed.
- There was no `[profile.test]` when these numbers were measured, so `test` inherited `[profile.dev]` (`opt-level = 1`, dependencies `opt-level = 3`,
  debuginfo on). Cargo prints it as `optimized + debuginfo`. All runs used it.

## Totals

| Metric | Covered | Total | Coverage |
|---|---|---|---|
| Lines | 94 060 | 114 642 | **82.05%** |
| Regions | 131 051 | 159 803 | 82.01% |
| Functions | 11 408 | 14 201 | 80.33% |

## Per crate (line coverage, lowest first)

| Crate | Files | Lines | Uncovered | Coverage |
|---|---|---|---|---|
| apps/ui-workbench | 2 | 167 | 73 | 56.3% |
| crates/dawsu-updater | 4 | 897 | 368 | 59.0% |
| crates/dawsu-stems | 4 | 769 | 209 | 72.8% |
| crates/dawsu-export | 2 | 305 | 73 | 76.1% |
| crates/dawsu-audio | 13 | 5 505 | 1 212 | 78.0% |
| apps/native | 113 | 36 264 | 7 952 | 78.1% |
| crates/dawsu-editor-composer | 6 | 2 336 | 412 | 82.4% |
| crates/dawsu-application | 78 | 46 226 | 8 133 | 82.4% |
| crates/dawsu-audio-instruments | 9 | 3 954 | 593 | 85.0% |
| crates/dawsu-media-pool | 3 | 744 | 97 | 87.0% |
| crates/dawsu-foundation | 10 | 1 207 | 132 | 89.1% |
| crates/dawsu-osu-format | 6 | 1 176 | 123 | 89.5% |
| crates/dawsu-keysounding | 5 | 1 888 | 163 | 91.4% |
| crates/dawsu-hitsounding | 28 | 6 510 | 560 | 91.4% |
| crates/dawsu-songs | 7 | 3 538 | 284 | 92.0% |
| crates/dawsu-editor | 14 | 2 447 | 157 | 93.6% |
| crates/dawsu-test-support | 2 | 709 | 41 | 94.2% |

"Lines" are instrumented lines in the report, not raw file lines. Inline `#[cfg(test)]` modules are counted and
are usually fully covered, so they push a file's percentage up. The `apps/native` row also includes the headless UI
tests in `apps/native/src/smoke_tests/*.rs` (22 files, 6 651 lines, 92.2%). Without those files the workspace
total is **81.42%** lines (87 929 / 107 991).

## Top 10 gaps

Both lists use the same filter: non-test files (no `tests/` dir, no `*_tests.rs`/`tests.rs`, no `smoke_tests/`)
with at least 150 instrumented lines.

### Lowest coverage (sorted by line coverage, lowest first)

| # | File | Lines | Uncovered | Coverage |
|---|---|---|---|---|
| 1 | apps/native/src/sound_sets.rs | 295 | 280 | 5.1% |
| 2 | apps/native/src/shared_base.rs | 412 | 352 | 14.6% |
| 3 | apps/native/src/bounce.rs | 340 | 285 | 16.2% |
| 4 | apps/native/src/popovers.rs | 152 | 127 | 16.4% |
| 5 | crates/dawsu-audio/src/mme.rs | 301 | 232 | 22.9% |
| 6 | apps/native/src/drum_vst.rs | 242 | 185 | 23.6% |
| 7 | crates/dawsu-audio/src/directsound.rs | 340 | 239 | 29.7% |
| 8 | apps/native/src/spectrum.rs | 157 | 101 | 35.7% |
| 9 | apps/native/src/stems.rs | 310 | 191 | 38.4% |
| 10 | apps/native/src/start.rs | 1 263 | 696 | 44.9% |

The MME and DirectSound backends need real audio devices, so low numbers there are expected.

### Most uncovered lines (sorted by uncovered line count, highest first)

| # | File | Lines | Uncovered | Coverage |
|---|---|---|---|---|
| 1 | apps/native/src/start.rs | 1 263 | 696 | 44.9% |
| 2 | crates/dawsu-application/src/keysound_session.rs | 2 797 | 652 | 76.7% |
| 3 | crates/dawsu-application/src/app_drum_vst.rs | 951 | 491 | 48.4% |
| 4 | crates/dawsu-audio/src/lib.rs | 2 959 | 480 | 83.8% |
| 5 | crates/dawsu-application/src/app_save_io.rs | 2 863 | 465 | 83.8% |
| 6 | apps/native/src/export.rs | 1 820 | 460 | 74.7% |
| 7 | apps/native/src/prefs.rs | 955 | 460 | 51.8% |
| 8 | crates/dawsu-application/src/mixer_fx.rs | 1 471 | 432 | 70.6% |
| 9 | crates/dawsu-application/src/drum_editing.rs | 782 | 409 | 47.7% |
| 10 | apps/native/src/inspector.rs | 822 | 397 | 51.7% |

## Earlier guesses, checked

| File | Lines | Uncovered | Coverage | Verdict |
|---|---|---|---|---|
| crates/dawsu-application/src/gain_recovery.rs | 240 | 16 | 93.3% | well covered |
| crates/dawsu-application/src/pending.rs | 563 | 56 | 90.1% | well covered |
| crates/dawsu-updater/src/transport.rs | 148 | 105 | 29.1% | real gap |
| crates/dawsu-updater/src/download.rs | 227 | 107 | 52.9% | real gap |
| crates/dawsu-audio/src/wasapi_low_latency.rs | 324 | 114 | 64.8% | partly (device-bound) |
