use serde::Serialize;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use crate::MAX_SHA256SUMS_BYTES;
use crate::install::{
    UpdatePackageKind, VerifiedDownload, is_portable_install, updates_dir,
    validate_flat_portable_zip,
};
use crate::release::{
    ParsedRelease, asset_filename_from_url, require_release_asset_url, sanitize_semver_dir,
};
use crate::transport::{curl_https_bytes, curl_https_to_file};

/// Maximum allowed installer download size (256 MiB).
const MAX_INSTALLER_BYTES: u64 = 256 * 1024 * 1024;

static PART_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadedUpdate {
    pub version: String,
    pub installer_path: String,
    pub sha256: String,
    pub size_bytes: u64,
}

/// Computes the lowercase hex SHA-256 digest of `bytes` (FIPS 180-4, pure Rust).
pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(bytes.len() + 72);
    padded.extend_from_slice(bytes);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

pub(super) fn is_valid_sha256_hex(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Looks up `filename` in a `SHA256SUMS.txt` manifest (`<hash>  <filename>` or `<hash> *<filename>`).
pub(super) fn parse_sha256sums(text: &str, filename: &str) -> Option<String> {
    let target = filename.trim();
    if target.is_empty() {
        return None;
    }
    let target_base = target.rsplit(['/', '\\']).next().unwrap_or(target);
    let mut case_insensitive_match = None;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let hash = parts.next()?.trim();
        let rest = parts.next()?.trim();
        let entry_name = rest.strip_prefix('*').unwrap_or(rest).trim();
        if !is_valid_sha256_hex(hash) || entry_name.is_empty() {
            continue;
        }
        let entry_base = entry_name.rsplit(['/', '\\']).next().unwrap_or(entry_name);
        if entry_name == target || entry_base == target_base {
            return Some(hash.to_ascii_lowercase());
        }
        if case_insensitive_match.is_none() && entry_base.eq_ignore_ascii_case(target_base) {
            case_insensitive_match = Some(hash.to_ascii_lowercase());
        }
    }

    case_insensitive_match
}

/// Reads a file within the installer size limit and computes its SHA-256 digest.
fn sha256_file_hex(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("Could not read file for SHA-256: {e}"))?;
    let mut buf = Vec::new();
    let meta = file
        .metadata()
        .map_err(|e| format!("Could not stat file: {e}"))?;
    if meta.len() > MAX_INSTALLER_BYTES {
        return Err("Downloaded file exceeds maximum allowed installer size.".into());
    }
    buf.reserve(meta.len() as usize);
    let mut chunk = [0u8; 65_536];
    loop {
        let n = file
            .read(&mut chunk)
            .map_err(|e| format!("Could not read file: {e}"))?;
        if n == 0 {
            break;
        }
        if (buf.len() as u64) + (n as u64) > MAX_INSTALLER_BYTES {
            return Err("Downloaded file exceeds maximum allowed installer size.".into());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    Ok(sha256_hex(&buf))
}

pub(super) fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<(), String> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    if !is_valid_sha256_hex(&expected) {
        return Err("Expected SHA-256 digest must be 64 hexadecimal characters.".into());
    }
    let actual = sha256_file_hex(path)?;
    let mut diff = 0u8;
    for (a, b) in actual.bytes().zip(expected.bytes()) {
        diff |= a ^ b;
    }
    if diff == 0 {
        Ok(())
    } else {
        Err(format!(
            "SHA-256 mismatch: expected {expected}, got {actual}."
        ))
    }
}

/// Downloads `SHA256SUMS.txt` and the release installer from a Rust-fetched `ParsedRelease`
/// over HTTPS, verifies the SHA-256 digest on disk before moving into place, and deletes the
/// temp file on any mismatch.
pub fn download_and_verify_release(
    data_root: &Path,
    release: &ParsedRelease,
) -> Result<(DownloadedUpdate, VerifiedDownload), String> {
    let prefer_portable = std::env::current_exe()
        .ok()
        .is_some_and(|exe| is_portable_install(&exe));
    download_and_verify_release_with(
        data_root,
        release,
        prefer_portable,
        curl_https_bytes,
        curl_https_to_file,
    )
}

/// `download_and_verify_release` with the HTTPS transport injected (tests pass local fakes).
pub(super) fn download_and_verify_release_with(
    data_root: &Path,
    release: &ParsedRelease,
    prefer_portable: bool,
    fetch_bytes: impl FnOnce(&str, &str, bool, u64, u64, Option<&str>) -> Result<Vec<u8>, String>,
    fetch_file: impl FnOnce(&str, &Path, &str, u64, u64) -> Result<(), String>,
) -> Result<(DownloadedUpdate, VerifiedDownload), String> {
    let (package_url, kind) = if prefer_portable && release.portable_url.is_some() {
        (
            release.portable_url.as_deref().unwrap(),
            UpdatePackageKind::PortableZip,
        )
    } else if let Some(url) = release.installer_url.as_deref() {
        (url, UpdatePackageKind::Installer)
    } else if let Some(url) = release.portable_url.as_deref() {
        (url, UpdatePackageKind::PortableZip)
    } else {
        return Err("This release does not include an installer or portable ZIP.".to_string());
    };
    let sha256sums_url = release
        .sha256sums_url
        .as_deref()
        .ok_or_else(|| "This release does not include SHA256SUMS.txt.".to_string())?;
    let installer_url = require_release_asset_url(package_url, "update package")?;
    let sha256sums_url = require_release_asset_url(sha256sums_url, "SHA256SUMS.txt")?;

    let safe_version = sanitize_semver_dir(&release.version)?;
    let filename = asset_filename_from_url(&installer_url)
        .ok_or_else(|| "Update URL does not end with a valid filename.".to_string())?;
    let sums_bytes = fetch_bytes(
        &sha256sums_url,
        "SHA256SUMS.txt download",
        false,
        20,
        MAX_SHA256SUMS_BYTES,
        None,
    )?;
    let sums_text = String::from_utf8(sums_bytes)
        .map_err(|e| format!("SHA256SUMS.txt is not valid UTF-8: {e}"))?;
    let expected_hex = parse_sha256sums(&sums_text, &filename).ok_or_else(|| {
        format!("SHA256SUMS.txt does not list a checksum for {filename}. Refusing to install.")
    })?;

    let target_dir = updates_dir(data_root).join(&safe_version);
    fs::create_dir_all(&target_dir).map_err(|e| format!("Could not create updates folder: {e}"))?;
    let seq = PART_COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
    let tmp = target_dir.join(format!("{filename}.{}.{seq}.part", std::process::id()));
    fetch_file(
        &installer_url,
        &tmp,
        "Update package download",
        180,
        MAX_INSTALLER_BYTES,
    )?;

    if let Err(e) = verify_file_sha256(&tmp, &expected_hex) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if kind == UpdatePackageKind::PortableZip {
        let zip_bytes = fs::read(&tmp).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("Could not read downloaded portable ZIP: {e}")
        })?;
        if let Err(e) = validate_flat_portable_zip(&zip_bytes) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
    }
    let size_bytes = fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    let dest = target_dir.join(&filename);
    if let Err(e) = dawsu_foundation::safe_write::rename_waiting(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not finalize downloaded update: {e}"));
    }

    let ui_result = DownloadedUpdate {
        version: safe_version.clone(),
        installer_path: dest.to_string_lossy().into_owned(),
        sha256: expected_hex.clone(),
        size_bytes,
    };
    let verified = VerifiedDownload {
        version: safe_version,
        path: dest,
        expected_sha256: expected_hex,
        kind,
    };
    Ok((ui_result, verified))
}
