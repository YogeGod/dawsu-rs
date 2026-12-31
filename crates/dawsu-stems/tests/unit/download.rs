use super::*;
use dawsu_foundation::digest::sha256_hex as sha256_of;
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
