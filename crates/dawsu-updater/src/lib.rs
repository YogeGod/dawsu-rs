//! GitHub Releases checks, SHA-256 verified downloads, and install-on-exit staging.
//!
//! Call release checks and downloads on a background worker. This crate performs no
//! network requests until a caller invokes one of those operations.

mod download;
mod install;
mod release;
mod transport;

pub use download::{DownloadedUpdate, download_and_verify_release};
pub use install::{StagedUpdate, UpdatePackageKind, VerifiedDownload, is_installed_copy};
pub use release::{ParsedRelease, ReleaseAsset, UpdateCheckResult, check_latest_release_parsed};

/// Application version inherited from the workspace package.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Maximum allowed `SHA256SUMS.txt` size (1 MiB).
const MAX_SHA256SUMS_BYTES: u64 = 1024 * 1024;

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-updater/unit/tests.rs"]
mod tests;
