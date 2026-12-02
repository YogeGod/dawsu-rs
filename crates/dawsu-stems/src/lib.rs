//! Optional, on-demand local CPU drum stem separation using HT-Demucs ONNX.
//!
//! Zero files are ever written to the osu! mapset folder:
//! - Downloaded model & ONNX Runtime library live under `<app_data>/models/`.
//! - Separated drum stems live under `<app_data>/stems/<song-sha256>-drums.wav`.
//! - Network requests happen ONLY when the caller invokes download helpers.

pub mod audio;
pub mod download;
pub mod onnx;

pub use audio::{
    chunk_starts, interleaved_to_stereo_44100, resample_stereo_linear, separate_stereo_chunks,
    write_stereo_wav_atomic,
};
pub use download::{
    download_file_atomic, ensure_onnxruntime_library, find_onnxruntime_library,
    onnxruntime_lib_filename, onnxruntime_package_entry,
};
pub use onnx::run_htdemucs_onnx;

use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const TARGET_SAMPLE_RATE: u32 = 44_100;
/// HT-Demucs fixed input window length: 7.8 s at 44,100 Hz.
pub const CHUNK_SAMPLES: usize = 343_980;
/// 25% overlap between consecutive chunks (`CHUNK_SAMPLES * 3 / 4`).
pub const HOP_SAMPLES: usize = 257_985;
/// Default HT-Demucs fp16-weights ONNX model (166 MB).
pub const DEFAULT_MODEL_FILENAME: &str = "htdemucs_fp16weights.onnx";
/// Pinned to one revision of the repository, so the address always serves the same file.
pub const DEFAULT_MODEL_URL: &str = "https://huggingface.co/StemSplitio/htdemucs-onnx/resolve/d54ed9eb60e258ea82131c6ee14578628816456a/htdemucs_fp16weights.onnx";
/// SHA-256 and size of the pinned model (the repository's LFS object id). A download or a cached
/// copy that differs is refused, so a changed or damaged file is never run.
pub const DEFAULT_MODEL_SHA256: &str =
    "d05c269d0178d2a72ad484b10b11dd370193fc923201c3b27a99f848745db70a";
pub const DEFAULT_MODEL_SIZE: u64 = 165_612_636;
/// Official Microsoft ONNX Runtime release version for on-demand dynamic loading.
pub const ORT_RELEASE_VERSION: &str = "1.22.0";
/// Microsoft's official NuGet package of that release. One package holds the native library for
/// every supported platform, and nuget.org publishes its hash, so it is pinned here and checked
/// before anything is unpacked (its SHA-512 matched nuget.org's catalog entry on 2026-11-24).
pub const ORT_PACKAGE_URL: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.22.0/microsoft.ml.onnxruntime.1.22.0.nupkg";
pub const ORT_PACKAGE_SHA256: &str =
    "d571e63a2329baacb713f441e65ad75284de354db6e1ac435fe4bebbb417986a";
pub const ORT_PACKAGE_SIZE: u64 = 121_402_697;

static ATOMIC_TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Directory inside `<app_data>` where the optional ONNX model & runtime live.
pub fn models_dir(data_root: &Path) -> PathBuf {
    data_root.join("models")
}

/// Directory inside `<app_data>` where separated drum stem WAVs are cached.
pub fn stems_dir(data_root: &Path) -> PathBuf {
    data_root.join("stems")
}

/// Default path for the downloaded HT-Demucs ONNX model.
pub fn default_model_path(data_root: &Path) -> PathBuf {
    models_dir(data_root).join(DEFAULT_MODEL_FILENAME)
}

/// Deterministic cache path `<app_data>/stems/<song-sha256>-drums.wav`.
pub fn stem_cache_path(data_root: &Path, song_sha256: &str) -> PathBuf {
    stems_dir(data_root).join(format!("{song_sha256}-drums.wav"))
}

pub(crate) fn hex(digest: &[u8]) -> String {
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Whether the file at `path` has exactly this SHA-256 (lowercase hex). A missing or unreadable
/// file does not match.
pub fn file_matches_sha256(path: &Path, expected_hex: &str) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => return false,
        }
    }
    hex(&hasher.finalize()) == expected_hex
}

/// Computes lowercase hex SHA-256 of a file by streaming in 64 KiB chunks.
pub fn file_sha256_hex(path: &Path) -> Result<String, String> {
    let file = File::open(path)
        .map_err(|e| format!("Could not read song file for stem cache key: {e}"))?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Could not hash song file: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

pub(crate) fn unique_temp_path(target: &Path) -> PathBuf {
    let seq = ATOMIC_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "tmp".into());
    target.with_file_name(format!(".{name}.tmp.{pid}.{seq}"))
}

pub(crate) fn atomic_rename(tmp: &Path, dest: &Path) -> io::Result<()> {
    dawsu_foundation::safe_write::rename_waiting(tmp, dest)
        .map_err(|e| io::Error::other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use std::fs;

    fn sha256_of(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
    }

    #[test]
    fn file_matches_sha256_only_for_the_exact_bytes() {
        let scratch = Scratch::new("stem-sha256-match");
        let file = scratch.path("model.onnx");
        fs::write(&file, b"pinned bytes").unwrap();
        assert!(file_matches_sha256(&file, &sha256_of(b"pinned bytes")));
        assert!(!file_matches_sha256(&file, &sha256_of(b"other bytes")));
        assert!(!file_matches_sha256(
            &scratch.path("missing.onnx"),
            &sha256_of(b"pinned bytes")
        ));
    }

    #[test]
    fn pinned_download_constants_are_well_formed() {
        for hash in [DEFAULT_MODEL_SHA256, ORT_PACKAGE_SHA256] {
            assert_eq!(hash.len(), 64);
            assert!(
                hash.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            );
        }
        assert!(
            DEFAULT_MODEL_URL.starts_with("https://")
                && !DEFAULT_MODEL_URL.contains("/resolve/main/")
        );
        assert!(
            ORT_PACKAGE_URL.starts_with("https://api.nuget.org/")
                && ORT_PACKAGE_URL.contains(ORT_RELEASE_VERSION)
        );
    }
}
