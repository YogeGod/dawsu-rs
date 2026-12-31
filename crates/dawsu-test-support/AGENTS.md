# dawsu-test-support

Test-only workspace helper crate (never shipped; `dev-dependencies` only): worktree-safe `workspace_root()`, disposable scratch folders, oracle JSON (`serde_json` with `float_roundtrip`), and Rust source scanning (`rust_source.rs` powering `tests/architecture/architecture.rs`).

- Depend only on `dawsu-foundation` and `serde_json`. Never add `dawsu-test-support` as a normal `[dependencies]` entry of any shipped crate or app.
- Keep `workspace_root()` resolving from runtime `CARGO_MANIFEST_DIR` first so a shared `CARGO_TARGET_DIR` across worktrees never reads fixtures from a deleted checkout.
- Keep `rust_source.rs` scanners accurate on comments, `#[cfg(test)]` blocks, and test attributes in source files; guard changes with planted red-case unit tests.
- `tests/architecture/` at the workspace root holds the checks that read other crates' source as text. The gate always runs this crate, so a test that scans another crate belongs here, not in `dawsu-application`.
- Keep all fixture helpers operating strictly on scratch copies — never mutate `tests/fixtures/` or external corpora.
