use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::path::{Component, Path};

use crate::install::is_installed_copy;
use crate::transport::curl_https_bytes;
use crate::{CURRENT_VERSION, MAX_SHA256SUMS_BYTES};

const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/YogeGod/dawsu-rs/releases/latest";
/// Release list queried by pre-release builds (`/releases/latest` never returns pre-releases).
const RELEASE_LIST_API_URL: &str =
    "https://api.github.com/repos/YogeGod/dawsu-rs/releases?per_page=10";
/// Maximum allowed release list response size (2 MiB).
pub(super) const MAX_RELEASE_LIST_BYTES: u64 = 2 * 1024 * 1024;
const RELEASE_ASSET_URL_PREFIX: &str = "https://github.com/YogeGod/dawsu-rs/releases/download/";

/// Parsed semantic version (`MAJOR.MINOR.PATCH[-PRERELEASE][+BUILD]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<PreId>,
}

/// A dot-separated pre-release identifier per SemVer 2.0.0.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PreId {
    Numeric(u64),
    Alpha(String),
}

impl Ord for PreId {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            // SemVer 2.0.0 §11.4.3: numeric identifiers always have lower precedence than non-numeric.
            (Self::Numeric(_), Self::Alpha(_)) => Ordering::Less,
            (Self::Alpha(_), Self::Numeric(_)) => Ordering::Greater,
            (Self::Alpha(a), Self::Alpha(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                // Stable release has higher precedence than a pre-release of the same core version.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Parses a semantic version string with optional leading `v`/`V`, pre-release, and build metadata.
pub(super) fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);

    // Strip `+build` metadata (ignored for version precedence).
    let without_build = stripped.split('+').next()?;
    let (core, pre_str) = match without_build.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (without_build, None),
    };

    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }

    let mut pre = Vec::new();
    if let Some(pre_str) = pre_str {
        if pre_str.is_empty() {
            return None;
        }
        for id in pre_str.split('.') {
            if id.is_empty() {
                return None;
            }
            if id.bytes().all(|b| b.is_ascii_digit()) {
                pre.push(PreId::Numeric(id.parse::<u64>().ok()?));
            } else {
                pre.push(PreId::Alpha(id.to_string()));
            }
        }
    }

    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

/// Picks the GitHub Releases endpoint for the running build: a build whose own version has a
/// pre-release part asks for the release list, a stable build keeps `/releases/latest`.
pub(super) fn release_api_url(current: &str) -> &'static str {
    if parse_semver(current).is_some_and(|v| !v.pre.is_empty()) {
        RELEASE_LIST_API_URL
    } else {
        LATEST_RELEASE_API_URL
    }
}

/// Returns `true` when `candidate` is strictly newer than `current`.
pub(super) fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedRelease {
    pub tag_name: String,
    pub version: String,
    pub release_url: String,
    pub notes: String,
    pub installer_url: Option<String>,
    pub portable_url: Option<String>,
    pub sha256sums_url: Option<String>,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub is_installed: bool,
    pub release_url: String,
    pub notes: String,
    pub installer_url: Option<String>,
    pub installer_name: Option<String>,
    pub portable_url: Option<String>,
    pub sha256sums_url: Option<String>,
}

#[derive(Deserialize)]
struct GitHubReleasePayload {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAssetPayload>,
}

#[derive(Deserialize)]
struct GitHubAssetPayload {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub(super) fn require_https(url: &str, field: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.starts_with("https://") {
        Ok(trimmed.to_string())
    } else {
        Err(format!("Refusing non-HTTPS URL for {field}."))
    }
}

/// Parses a GitHub Releases API JSON payload and matches installer, portable ZIP, and `SHA256SUMS.txt`.
pub(super) fn parse_github_release(json_str: &str) -> Result<ParsedRelease, String> {
    let payload: GitHubReleasePayload =
        serde_json::from_str(json_str).map_err(|e| format!("Invalid release JSON: {e}"))?;
    release_from_payload(payload)
}

/// Parses a GitHub `/releases` list and returns the highest-semver release that is not a draft
/// and has a valid tag.
pub(super) fn pick_newest_release(json_str: &str) -> Result<ParsedRelease, String> {
    let payloads: Vec<GitHubReleasePayload> =
        serde_json::from_str(json_str).map_err(|e| format!("Invalid release list JSON: {e}"))?;
    let newest = payloads
        .into_iter()
        .filter(|p| !p.draft)
        .filter_map(|p| parse_semver(&p.tag_name).map(|v| (v, p)))
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, p)| p)
        .ok_or("No published release with a valid version tag was found.")?;
    release_from_payload(newest)
}

fn release_from_payload(payload: GitHubReleasePayload) -> Result<ParsedRelease, String> {
    let tag_name = payload.tag_name.trim().to_string();
    if parse_semver(&tag_name).is_none() {
        return Err(format!("Release tag '{tag_name}' is not a valid semver."));
    }
    let version = tag_name
        .strip_prefix('v')
        .or_else(|| tag_name.strip_prefix('V'))
        .unwrap_or(&tag_name)
        .to_string();
    let release_url = require_https(&payload.html_url, "html_url")?;
    let notes = payload.body.unwrap_or_default().trim().to_string();

    let mut assets = Vec::with_capacity(payload.assets.len());
    for raw in payload.assets {
        let Ok(download_url) = require_https(&raw.browser_download_url, &raw.name) else {
            continue;
        };
        assets.push(ReleaseAsset {
            name: raw.name,
            download_url,
            size: raw.size,
        });
    }

    let sha256sums_url = assets
        .iter()
        .find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower == "sha256sums.txt" || lower.ends_with("sha256sums.txt")
        })
        .map(|a| a.download_url.clone());

    let (installer_url, portable_url) = select_platform_assets(
        &assets,
        platform_token(std::env::consts::OS, std::env::consts::ARCH),
    );

    Ok(ParsedRelease {
        tag_name,
        version,
        release_url,
        notes,
        installer_url,
        portable_url,
        sha256sums_url,
        assets,
    })
}

/// Release asset name token for a platform (`tools/package-release.ps1` names assets
/// `dawsu-v<version>-windows-x64-{setup.exe,portable.zip}`). Platforms without published
/// packages return `None`.
pub(super) fn platform_token(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("windows", "x86_64") => Some("windows-x64"),
        _ => None,
    }
}

/// Returns `(installer_url, portable_url)` for the assets that carry `token`. With no token,
/// nothing matches, so the UI only offers the release page.
pub(super) fn select_platform_assets(
    assets: &[ReleaseAsset],
    token: Option<&str>,
) -> (Option<String>, Option<String>) {
    let Some(token) = token.filter(|t| !t.is_empty()) else {
        return (None, None);
    };
    let token = token.to_ascii_lowercase();
    let find = |is_match: &dyn Fn(&str) -> bool| {
        assets
            .iter()
            .find(|a| {
                let lower = a.name.to_ascii_lowercase();
                lower.contains(&token) && is_match(&lower)
            })
            .map(|a| a.download_url.clone())
    };
    let installer =
        find(&|n| n.ends_with(".exe") && (n.contains("setup") || n.contains("installer")));
    let portable = find(&|n| n.ends_with(".zip") && n.contains("portable"));
    (installer, portable)
}

pub(super) fn require_release_asset_url(url: &str, field: &str) -> Result<String, String> {
    let trimmed = require_https(url, field)?;
    if !trimmed.starts_with(RELEASE_ASSET_URL_PREFIX) {
        return Err(format!(
            "Refusing {field} URL outside {RELEASE_ASSET_URL_PREFIX}."
        ));
    }
    Ok(trimmed)
}

pub(super) fn validate_safe_filename(name: &str) -> Result<String, String> {
    let clean = name.trim();
    if clean.is_empty()
        || clean.contains(['/', '\\', ':', '\0'])
        || clean.contains("..")
        || clean.bytes().any(|b| b.is_ascii_control())
    {
        return Err("Invalid installer filename.".into());
    }
    let mut comps = Path::new(clean).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(clean.to_string()),
        _ => Err("Invalid installer filename.".into()),
    }
}

pub(super) fn sanitize_semver_dir(version: &str) -> Result<String, String> {
    let parsed =
        parse_semver(version).ok_or_else(|| format!("Invalid update version '{version}'."))?;
    let mut out = format!("{}.{}.{}", parsed.major, parsed.minor, parsed.patch);
    if !parsed.pre.is_empty() {
        out.push('-');
        for (i, id) in parsed.pre.iter().enumerate() {
            if i > 0 {
                out.push('.');
            }
            match id {
                PreId::Numeric(n) => out.push_str(&n.to_string()),
                PreId::Alpha(s) => {
                    if !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                        return Err(format!(
                            "Invalid pre-release identifier in version '{version}'."
                        ));
                    }
                    out.push_str(s);
                }
            }
        }
    }
    Ok(out)
}

pub(super) fn asset_filename_from_url(url: &str) -> Option<String> {
    let without_query = url.split(['?', '#']).next()?;
    let name = without_query.rsplit('/').next()?.trim();
    validate_safe_filename(name).ok()
}

/// Builds the UI-facing update check result from the current version and parsed release.
pub(super) fn build_update_result(
    current_version: &str,
    release: ParsedRelease,
) -> UpdateCheckResult {
    let update_available = is_newer_version(current_version, &release.version);
    let installer_name = release
        .installer_url
        .as_deref()
        .and_then(asset_filename_from_url);
    UpdateCheckResult {
        current_version: current_version.to_string(),
        latest_version: release.version,
        update_available,
        is_installed: is_installed_copy(),
        release_url: release.release_url,
        notes: release.notes,
        installer_url: release.installer_url,
        installer_name,
        portable_url: release.portable_url,
        sha256sums_url: release.sha256sums_url,
    }
}

/// Fetches the latest release JSON from GitHub Releases over HTTPS with a short timeout.
/// Returns the display result and the parsed release for `download_and_verify_release`.
pub fn check_latest_release_parsed() -> Result<(UpdateCheckResult, ParsedRelease), String> {
    let url = release_api_url(CURRENT_VERSION);
    let is_list = url == RELEASE_LIST_API_URL;
    let max_bytes = if is_list {
        MAX_RELEASE_LIST_BYTES
    } else {
        MAX_SHA256SUMS_BYTES
    };
    let stdout = curl_https_bytes(
        url,
        "GitHub Releases check",
        true,
        8,
        max_bytes,
        Some("application/vnd.github+json"),
    )?;
    let body = String::from_utf8(stdout)
        .map_err(|e| format!("GitHub Releases returned non-UTF-8 response: {e}"))?;
    let parsed = if is_list {
        pick_newest_release(&body)?
    } else {
        parse_github_release(&body)?
    };
    let result = build_update_result(CURRENT_VERSION, parsed.clone());
    Ok((result, parsed))
}
