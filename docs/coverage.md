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

"Lines" are instrumented lines, inline `#[cfg(test)]` modules included. Without the headless UI tests in
`apps/native/src/smoke_tests/` the total is **81.42%** lines (87 929 / 107 991).

Tables per crate and per file: this file at commit edda3c21.
