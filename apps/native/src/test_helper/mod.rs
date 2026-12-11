//! GUI Test Helper (plan `2026-12-11-gui-test-helper`): test builds only, behind the
//! `test-helper` feature. The channel, protocol and CLI live in `dawsu-test-helper`; this
//! module holds the in-app parts (panel, mascot, picker, recorder) from S2 on.

// The panel and its worker use the channel crate from S2 on; until then this keeps cargo's
// unused-dependency check quiet in test builds.
use dawsu_test_helper as _;

/// The commit this test build was made from: `DAWSU_BUILD_COMMIT` as `tools/make-test-build.ps1`
/// sets it (`<sha>` or `<sha>-dirty`), or `unknown` (see `apps/native/build.rs`).
#[cfg_attr(not(test), expect(dead_code, reason = "shown by the helper panel and sent in `hello` from S2 on"))]
pub(crate) fn build_id() -> &'static str {
    env!("DAWSU_BUILD_COMMIT")
}

#[cfg(test)]
mod tests {
    #[test]
    fn build_id_is_the_build_commit_or_unknown() {
        // Same rule as `apps/native/build.rs`: 1-64 ASCII letters, digits or `-`, else `unknown`.
        let commit = std::env::var("DAWSU_BUILD_COMMIT").unwrap_or_default();
        let commit = commit.trim();
        let valid = !commit.is_empty() && commit.len() <= 64 && commit.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        assert_eq!(super::build_id(), if valid { commit } else { "unknown" });
    }
}
