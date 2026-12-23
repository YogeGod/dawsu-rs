//! Pinned downloads, SHA-256 verification, and unpacking of what they hold.

use crate::{
    ORT_PACKAGE_SHA256, ORT_PACKAGE_SIZE, ORT_PACKAGE_URL, ORT_RELEASE_VERSION, atomic_rename, file_matches_sha256, hex, models_dir, unique_temp_path,
};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// Per-operation timeout (headers + each streaming body read), so large pinned files continue
/// streaming on slow links while hung sockets abort cleanly.
const HTTP_IO_TIMEOUT: Duration = Duration::from_secs(60);

/// Expected shared library filename for ONNX Runtime on the current OS.
pub fn onnxruntime_lib_filename() -> &'static str {
    if cfg!(target_os = "windows") {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    }
}

/// Where this platform's library sits inside the pinned NuGet package, with its SHA-256 and size.
/// The hashes are of the files in `ORT_PACKAGE_URL` (checked 2026-11-24).
pub fn onnxruntime_package_entry() -> Result<(&'static str, &'static str, u64), String> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    return Ok(("runtimes/win-x64/native/onnxruntime.dll", "579b636403983254346a5c1d80bd28f1519cd1e284cd204f8d4ff41f8d711559", 12_418_080));
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    return Ok(("runtimes/win-arm64/native/onnxruntime.dll", "79281671a386ed1baab9dbdbb09fe55f99577011472e9526cf9d0b468bb6bcc7", 12_679_728));
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    return Ok(("runtimes/osx-arm64/native/libonnxruntime.dylib", "6c2f8af5def6e533f17383a4f07dc4eabbd4807d242a478b69f62fcfbe3c1dd3", 33_514_304));
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    return Ok(("runtimes/osx-x64/native/libonnxruntime.dylib", "c3b6c4eb78c7f4b52fb51bfff605176a01cee050f829326bb073ddd22fb42849", 37_737_280));
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    return Ok(("runtimes/linux-x64/native/libonnxruntime.so", "3da6146e14e7b8aaec625dde11d6114c7457c87a5f93d744897da8781e35c673", 21_042_416));
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    return Ok(("runtimes/linux-arm64/native/libonnxruntime.so", "0afd69a0ae38c5099fd0e8604dda398ac43dee67cd9c6394b5142b19e82528de", 17_643_256));
    #[allow(unreachable_code)]
    Err("Automatic ONNX Runtime download is not available for this CPU/OS. Set ORT_DYLIB_PATH to your local onnxruntime library.".into())
}

/// The ONNX Runtime library dawsu! may load: the file named by `ORT_DYLIB_PATH` (the user's own
/// explicit choice), else the pinned library next to the executable or in `<app_data>/models/`.
/// A library elsewhere on the system (`PATH`, System32, `/usr/lib`) is never loaded: Windows ships
/// its own older `onnxruntime.dll`, and an unknown version or a planted file must not run.
/// `verify` checks the pinned library's SHA-256; without it only its size is compared, which is
/// cheap enough for the status the dialog polls.
pub fn find_onnxruntime_library(data_root: &Path, verify: bool) -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("ORT_DYLIB_PATH") {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Some(p);
        }
    }
    let (_, expected, size) = onnxruntime_package_entry().ok()?;
    let filename = onnxruntime_lib_filename();
    let next_to_exe = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join(filename)));
    next_to_exe
        .into_iter()
        .chain([models_dir(data_root).join(filename)])
        .find(|candidate| fs::metadata(candidate).is_ok_and(|m| m.is_file() && m.len() == size) && (!verify || file_matches_sha256(candidate, expected)))
}

fn build_http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent("dawsu-stem-separation/1.0")
        .connect_timeout(HTTP_CONNECT_TIMEOUT)
        .timeout(HTTP_IO_TIMEOUT)
        .build()
        .map_err(|e| format!("Could not start download client: {e}"))
}

/// Downloads `url` to `dest` through a temporary file. The bytes are hashed as they arrive, and
/// the file only takes the name `dest` when its size and SHA-256 equal `expected`; otherwise the
/// temporary file is removed and nothing is installed.
pub fn download_file_atomic(
    url: &str,
    dest: &Path,
    expected: (&str, u64),
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<(), String> {
    let (expected_sha256, expected_size) = expected;
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".into());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create cache folder: {e}"))?;
    }

    let client = build_http_client()?;

    let mut response = client.get(url).send().map_err(|e| format!("Download failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Download failed with HTTP status {}.", response.status()));
    }

    let total_bytes = response.content_length().or(Some(expected_size));
    let tmp = unique_temp_path(dest);
    let write_result = (|| -> Result<(), String> {
        let mut out = BufWriter::new(File::create(&tmp).map_err(|e| format!("Could not create temp file: {e}"))?);
        let mut hasher = Sha256::new();
        let mut downloaded = 0u64;
        let mut buf = [0u8; 64 * 1024];
        on_progress(0, total_bytes);
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err("Cancelled".into());
            }
            let n = response.read(&mut buf).map_err(|e| format!("Download interrupted: {e}"))?;
            if n == 0 {
                break;
            }
            downloaded += n as u64;
            if downloaded > expected_size {
                return Err(checksum_refusal(url));
            }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n]).map_err(|e| format!("Could not write downloaded file: {e}"))?;
            on_progress(downloaded, total_bytes);
        }
        out.flush().map_err(|e| format!("Could not finish writing file: {e}"))?;
        drop(out);
        if downloaded != expected_size || hex(&hasher.finalize()) != expected_sha256 {
            return Err(checksum_refusal(url));
        }
        atomic_rename(&tmp, dest).map_err(|e| format!("Could not save downloaded file: {e}"))?;
        Ok(())
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_result
}

/// Downloads the pinned zip at `url` and unpacks it as the folder `dest`, which gets that name
/// only when all of its files are there.
pub fn download_folder_atomic(
    url: &str,
    dest: &Path,
    expected: (&str, u64),
    cancel: &AtomicBool,
    on_progress: impl FnMut(u64, Option<u64>),
) -> Result<(), String> {
    // Its own name: a cancelled download of the same folder may still be stopping.
    let package = unique_temp_path(&dest.with_extension("zip"));
    let result = download_file_atomic(url, &package, expected, cancel, on_progress).and_then(|()| unpack_folder(&package, dest, cancel));
    let _ = fs::remove_file(&package);
    result
}

fn unpack_folder(package: &Path, dest: &Path, cancel: &AtomicBool) -> Result<(), String> {
    let file = File::open(package).map_err(|e| format!("Could not open the download: {e}"))?;
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| format!("Could not read the download: {e}"))?;
    let tmp = unique_temp_path(dest);
    let result = (0..zip.len()).try_for_each(|index| unpack_entry(&mut zip, index, &tmp, cancel)).and_then(|()| {
        if cancel.load(Ordering::SeqCst) {
            return Err("Cancelled".into());
        }
        replace_folder(&tmp, dest).map_err(|e| format!("Could not save the unpacked folder: {e}"))
    });
    if result.is_err() {
        let _ = fs::remove_dir_all(&tmp);
    }
    result
}

fn unpack_entry(zip: &mut zip::ZipArchive<BufReader<File>>, index: usize, to: &Path, cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::SeqCst) {
        return Err("Cancelled".into());
    }
    let failed = |e: io::Error| format!("Could not unpack the download: {e}");
    let mut entry = zip.by_index(index).map_err(|e| failed(e.into()))?;
    let path = to.join(entry.enclosed_name().ok_or("The download has a file outside its folder.")?);
    if entry.is_dir() {
        return fs::create_dir_all(path).map_err(failed);
    }
    path.parent().map_or(Ok(()), fs::create_dir_all).map_err(failed)?;
    io::copy(&mut entry, &mut File::create(path).map_err(failed)?).map_err(failed)?;
    Ok(())
}

/// Gives the complete folder `new` the name `dest`. A folder of that name, with files missing,
/// goes away only after that.
fn replace_folder(new: &Path, dest: &Path) -> io::Result<()> {
    if !dest.exists() {
        return atomic_rename(new, dest);
    }
    let old = unique_temp_path(dest);
    atomic_rename(dest, &old)?;
    if let Err(error) = atomic_rename(new, dest) {
        let _ = atomic_rename(&old, dest);
        return Err(error);
    }
    let _ = fs::remove_dir_all(&old);
    Ok(())
}

fn checksum_refusal(url: &str) -> String {
    format!(
        "The downloaded file is not the one dawsu! expects, so it was not used ({url}). \
         Try again later; if it keeps happening, the file on the server has changed."
    )
}

/// Copies the zip entry named exactly `entry_name` to `dest_lib` through a temporary file, and
/// installs it only when its SHA-256 equals `expected_sha256`.
pub(crate) fn extract_runtime_from_package(package_path: &Path, entry_name: &str, expected_sha256: &str, dest_lib: &Path) -> Result<(), String> {
    let file = File::open(package_path).map_err(|e| format!("Could not open the ONNX Runtime package: {e}"))?;
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| format!("Could not read the ONNX Runtime package: {e}"))?;
    let mut entry = zip.by_name(entry_name).map_err(|_| "ONNX Runtime library was not found inside the downloaded package.".to_string())?;
    let tmp = unique_temp_path(dest_lib);
    let res = (|| -> Result<(), String> {
        let mut out = BufWriter::new(File::create(&tmp).map_err(|e| format!("Could not create runtime file: {e}"))?);
        io::copy(&mut entry, &mut out).map_err(|e| format!("Could not extract ONNX Runtime: {e}"))?;
        out.flush().map_err(|e| format!("Could not flush runtime file: {e}"))?;
        drop(out);
        if !file_matches_sha256(&tmp, expected_sha256) {
            return Err("The ONNX Runtime library in the package is not the one dawsu! expects, so it was not installed.".into());
        }
        atomic_rename(&tmp, dest_lib).map_err(|e| format!("Could not install ONNX Runtime: {e}"))
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

/// `on_progress` hears only about a real download: a cached runtime returns before it is called,
/// so the dialog never flashes 0%.
pub fn ensure_onnxruntime_library(data_root: &Path, cancel: &AtomicBool, mut on_progress: impl FnMut(u64, Option<u64>)) -> Result<PathBuf, String> {
    if let Some(existing) = find_onnxruntime_library(data_root, true) {
        return Ok(existing);
    }
    on_progress(0, Some(ORT_PACKAGE_SIZE));
    let (entry_name, lib_sha256, _) = onnxruntime_package_entry()?;
    let models = models_dir(data_root);
    fs::create_dir_all(&models).map_err(|e| format!("Could not create models folder: {e}"))?;
    let package_path = models.join(format!("onnxruntime-{ORT_RELEASE_VERSION}.nupkg"));
    let dest_lib = models.join(onnxruntime_lib_filename());

    download_file_atomic(ORT_PACKAGE_URL, &package_path, (ORT_PACKAGE_SHA256, ORT_PACKAGE_SIZE), cancel, on_progress)?;
    let extract_res = extract_runtime_from_package(&package_path, entry_name, lib_sha256, &dest_lib);
    let _ = fs::remove_file(&package_path);
    extract_res?;
    Ok(dest_lib)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    fn write_package(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, bytes) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    fn sha256_of(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
    }

    #[test]
    fn download_client_builds_with_configured_timeouts() {
        assert!(build_http_client().is_ok());
    }

    #[test]
    fn a_folder_download_appears_complete_or_not_at_all() {
        let scratch = Scratch::new("folder-download");
        let root = scratch.path("soundfonts");
        fs::create_dir_all(&root).unwrap();
        let (package, dest) = (root.join("Glass.zip"), root.join("Glass"));
        let go = AtomicBool::new(false);
        fs::write(&package, b"not a zip").unwrap();
        assert!(unpack_folder(&package, &dest, &go).is_err());
        write_package(&package, &[("Glass.sfz", b"<region>"), ("../outside.txt", b"no")]);
        assert!(unpack_folder(&package, &dest, &go).is_err());
        assert!(!dest.exists() && !root.join("outside.txt").exists());

        write_package(&package, &[("Glass.sfz", b"<region>"), ("samples/A#4.flac", b"sound")]);
        assert_eq!(unpack_folder(&package, &dest, &AtomicBool::new(true)), Err("Cancelled".into()));
        assert!(!dest.exists(), "cancelled while it unpacks");
        unpack_folder(&package, &dest, &go).unwrap();
        assert_eq!(fs::read(dest.join("samples/A#4.flac")).unwrap(), b"sound");

        // An incomplete folder is replaced as a whole, and stays as it was when that fails.
        fs::remove_file(dest.join("Glass.sfz")).unwrap();
        let broken = root.join("broken.zip");
        write_package(&broken, &[("Glass.sfz", b"<region>"), ("../outside.txt", b"no")]);
        assert!(unpack_folder(&broken, &dest, &go).is_err());
        assert!(!dest.join("Glass.sfz").exists() && dest.join("samples/A#4.flac").is_file());
        fs::remove_file(&broken).unwrap();
        unpack_folder(&package, &dest, &go).unwrap();
        assert!(dest.join("Glass.sfz").is_file(), "a missing file comes back");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2, "no temporary files stay");
    }

    #[test]
    fn package_extraction_installs_only_the_named_entry_with_the_pinned_hash() {
        let scratch = Scratch::new("stem-runtime-extract");
        let models = scratch.path("models");
        fs::create_dir_all(&models).unwrap();
        let package = models.join("onnxruntime.nupkg");
        let wanted: &[u8] = b"the x64 library";
        write_package(&package, &[("runtimes/win-arm64/native/onnxruntime.dll", b"the arm64 library"), ("runtimes/win-x64/native/onnxruntime.dll", wanted)]);
        let dest = models.join("onnxruntime.dll");

        // The exact entry is taken, not the first file with a matching name.
        extract_runtime_from_package(&package, "runtimes/win-x64/native/onnxruntime.dll", &sha256_of(wanted), &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), wanted);

        // A library whose hash differs is refused and nothing new is installed.
        fs::remove_file(&dest).unwrap();
        let err = extract_runtime_from_package(&package, "runtimes/win-arm64/native/onnxruntime.dll", &sha256_of(wanted), &dest).unwrap_err();
        assert!(err.contains("not the one dawsu! expects"), "{err}");
        assert!(!dest.exists());
        let leftovers: Vec<_> = fs::read_dir(&models)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "temporary files left behind: {leftovers:?}");

        // A missing entry is an error, not a silent success.
        assert!(extract_runtime_from_package(&package, "runtimes/osx-arm64/native/libonnxruntime.dylib", &sha256_of(wanted), &dest).is_err());
    }

    #[test]
    fn a_runtime_library_with_the_wrong_bytes_in_app_data_is_not_loaded() {
        if std::env::var_os("ORT_DYLIB_PATH").is_some() || onnxruntime_package_entry().is_err() {
            return; // An explicit user library, or no pinned build for this platform.
        }
        let scratch = Scratch::new("stem-runtime-find");
        let data_root = scratch.path("app_data");
        fs::create_dir_all(models_dir(&data_root)).unwrap();
        let (_, _, size) = onnxruntime_package_entry().unwrap();
        // Same size as the pinned library, different bytes: the size check passes, the hash fails.
        fs::write(models_dir(&data_root).join(onnxruntime_lib_filename()), vec![0u8; size as usize]).unwrap();
        assert!(find_onnxruntime_library(&data_root, true).is_none());
    }

    #[test]
    fn stem_separation_runtime_progress_starts_only_after_a_cache_miss() {
        if std::env::var_os("ORT_DYLIB_PATH").is_some() || onnxruntime_package_entry().is_err() {
            return; // An explicit user library, or no pinned build for this platform.
        }
        let scratch = Scratch::new("stem-runtime-progress");
        let data_root = scratch.path("app_data");
        // Cancelled up front, so the download stops before it touches the network.
        let cancel = AtomicBool::new(true);
        let mut calls = Vec::new();
        let err = ensure_onnxruntime_library(&data_root, &cancel, |done, total| calls.push((done, total))).unwrap_err();
        assert_eq!(err, "Cancelled");
        assert_eq!(calls, vec![(0, Some(ORT_PACKAGE_SIZE))]);
    }
}
