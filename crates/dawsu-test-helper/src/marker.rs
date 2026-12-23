//! The test-build marker (plan 3.9 item 4). An editor exe that links this crate holds these
//! bytes. `tools/package-release.ps1`, `tools/package-linux.sh`, `tools/package-macos.sh` and
//! `release.yml` refuse to ship an exe that holds them (also with `-SkipBuild`), and
//! `tools/make-test-build.ps1` checks that a test exe has them. `tools/verify-handoff.test.mjs`
//! reads the bytes from this file, so change the scans together with them.
//!
//! The scans look for the bytes, never for the feature name: release paths must not name it
//! (`crates/dawsu-test-support/tests/architecture.rs`).

/// The marker bytes. `#[used]` keeps them in the object file; [`keep`] keeps them through the
/// linker, which may drop an unreferenced static.
#[used]
pub static DAWSU_TEST_HELPER_MARKER: [u8; 24] = *b"DAWSU_TEST_HELPER_MARKER";

/// Reads the marker so it stays in the exe. Called when the app takes its helper lock
/// ([`crate::AppLock::acquire`]), which every test build does at start.
pub fn keep() -> &'static [u8] {
    std::hint::black_box(&DAWSU_TEST_HELPER_MARKER)
}
