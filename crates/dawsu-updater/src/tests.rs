use std::fs;
use std::path::{Path, PathBuf};
#[cfg(target_os = "windows")]
use std::process::{Command, Stdio};

use super::{
    CURRENT_VERSION, DownloadedUpdate, ReleaseAsset, StagedUpdate, UpdatePackageKind,
    VerifiedDownload,
};
use crate::download::{is_valid_sha256_hex, parse_sha256sums, sha256_hex, verify_file_sha256};
use crate::install::{
    PORTABLE_RELAUNCH_PS, installer_launch_args, installer_shell_execute_path,
    is_installed_copy_at, portable_swap_script, strip_unc_prefix, updates_dir,
    validate_flat_portable_zip, validate_staged_installer_path,
};
use crate::release::{
    MAX_RELEASE_LIST_BYTES, build_update_result, is_newer_version, parse_github_release,
    parse_semver, pick_newest_release, platform_token, release_api_url, require_release_asset_url,
    sanitize_semver_dir, select_platform_assets, validate_safe_filename,
};
#[cfg(target_os = "windows")]
use crate::transport::collect_bounded_output;
use crate::transport::{BoundedRead, read_bounded};

/// Verifies `bytes` against an expected 64-character hex SHA-256 digest.
fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<(), String> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    if !is_valid_sha256_hex(&expected) {
        return Err("Expected SHA-256 digest must be 64 hexadecimal characters.".into());
    }
    let actual = sha256_hex(bytes);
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

/// Verifies `installer_bytes` against `sha256sums_text` for `filename` and atomically writes the
/// verified installer into `<data_root>/updates/<version>/<filename>`. If verification fails,
/// nothing is written (and any stray temp file is removed).
fn verify_and_write_installer(
    data_root: &Path,
    version: &str,
    filename: &str,
    installer_bytes: &[u8],
    sha256sums_text: &str,
) -> Result<DownloadedUpdate, String> {
    let safe_version = sanitize_semver_dir(version)?;
    let clean_name = validate_safe_filename(filename)?;
    let expected_hex = parse_sha256sums(sha256sums_text, &clean_name).ok_or_else(|| {
        format!("SHA256SUMS.txt does not list a checksum for {clean_name}. Refusing to install.")
    })?;
    verify_sha256(installer_bytes, &expected_hex)?;

    let target_dir = updates_dir(data_root).join(&safe_version);
    fs::create_dir_all(&target_dir).map_err(|e| format!("Could not create updates folder: {e}"))?;
    let dest = target_dir.join(&clean_name);
    dawsu_foundation::safe_write::write_new(&dest, installer_bytes)
        .map_err(|e| format!("Could not write downloaded installer: {e}"))?;

    Ok(DownloadedUpdate {
        version: safe_version,
        installer_path: dest.to_string_lossy().into_owned(),
        sha256: expected_hex,
        size_bytes: installer_bytes.len() as u64,
    })
}

#[test]
fn current_version_is_valid_and_not_the_stale_placeholder() {
    assert!(parse_semver(CURRENT_VERSION).is_some());
    assert_ne!(CURRENT_VERSION, "0.1.0");
    assert!(!is_newer_version(CURRENT_VERSION, CURRENT_VERSION));
}

#[test]
fn release_api_url_lists_releases_for_prerelease_builds_only() {
    assert_eq!(
        release_api_url("1.3.0-alpha.1"),
        "https://api.github.com/repos/YogeGod/dawsu-rs/releases?per_page=10"
    );
    assert_eq!(
        release_api_url("1.3.0"),
        "https://api.github.com/repos/YogeGod/dawsu-rs/releases/latest"
    );
    assert_eq!(MAX_RELEASE_LIST_BYTES, 2 * 1024 * 1024);
}

fn release_entry(tag: &str, draft: bool) -> String {
    format!(
        r#"{{"tag_name": "{tag}", "draft": {draft},
            "html_url": "https://github.com/YogeGod/dawsu-rs/releases/tag/{tag}",
            "body": "notes {tag}", "assets": []}}"#
    )
}

#[test]
fn pick_newest_release_skips_drafts_and_bad_tags() {
    // The draft and the bad tag would win if they were not filtered out.
    let list = format!(
        "[{}, {}, {}, {}, {}]",
        release_entry("v9.9.9", true),
        release_entry("v99-not-semver", false),
        release_entry("v1.3.0-alpha.1", false),
        release_entry("v1.3.0-alpha.10", false),
        release_entry("v1.2.0", false),
    );
    let picked = pick_newest_release(&list).expect("a valid release");
    assert_eq!(picked.tag_name, "v1.3.0-alpha.10");
    assert_eq!(picked.version, "1.3.0-alpha.10");
    assert_eq!(picked.notes, "notes v1.3.0-alpha.10");

    // `draft` is optional in the payload.
    let no_draft_field = r#"[{"tag_name": "v1.2.0",
        "html_url": "https://github.com/YogeGod/dawsu-rs/releases/tag/v1.2.0"}]"#;
    assert_eq!(
        pick_newest_release(no_draft_field).unwrap().version,
        "1.2.0"
    );

    // Stable release outranks pre-release of the same core version.
    let with_stable = format!(
        "[{}, {}]",
        release_entry("v1.3.0-alpha.10", false),
        release_entry("v1.3.0", false),
    );
    assert_eq!(pick_newest_release(&with_stable).unwrap().version, "1.3.0");
}

#[test]
fn pick_newest_release_errors_clearly_when_nothing_is_usable() {
    let empty = pick_newest_release("[]").expect_err("empty list must fail");
    assert!(empty.contains("No published release"), "{empty}");
    let none_valid = format!(
        "[{}, {}]",
        release_entry("v2.0.0", true),
        release_entry("nightly", false)
    );
    let err = pick_newest_release(&none_valid).expect_err("no usable release must fail");
    assert!(err.contains("No published release"), "{err}");
    assert!(pick_newest_release("{}").is_err());
}

#[test]
fn semver_comparison_handles_stable_prerelease_and_equal() {
    assert!(is_newer_version("0.1.9", "0.2.0"));
    assert!(is_newer_version("v0.1.9", "v0.2.0"));
    assert!(is_newer_version("0.2.0-alpha.1", "0.2.0-alpha.2"));
    assert!(is_newer_version("0.2.0-alpha.2", "0.2.0-alpha.10"));
    assert!(is_newer_version("0.2.0-alpha.1", "0.2.0-beta.1"));
    assert!(is_newer_version("0.2.0-alpha.1", "0.2.0"));
    assert!(is_newer_version("v0.2.0-alpha.1", "v0.2.0-alpha.2"));
    assert!(is_newer_version("1.0.0-beta.1", "v1.0.0"));
    assert!(is_newer_version("1.0.0-alpha.1", "1.0.0-beta.1"));
    assert!(is_newer_version("1.0.0-beta.2", "1.0.0-beta.10"));

    assert!(!is_newer_version("0.2.0-alpha.1", "0.2.0-alpha.1"));
    assert!(!is_newer_version("0.2.0-alpha.1", "0.2.0-alpha.1+build.42"));
    assert!(!is_newer_version("0.2.0-alpha.2", "0.2.0-alpha.1"));
    assert!(!is_newer_version("0.2.0", "0.2.0-alpha.1"));
    assert!(!is_newer_version("0.2.0", "0.2.0"));
    assert!(!is_newer_version("v0.2.0", "0.2.0"));
    assert!(!is_newer_version("0.2.0", "0.1.9"));
    assert!(!is_newer_version("1.0.0", "1.0.0-rc.1"));
    assert!(!is_newer_version("invalid", "0.2.0"));
    assert!(!is_newer_version("0.2.0", "not-a-version"));
    assert!(parse_semver("0.2.0-").is_none());
    assert!(parse_semver("0.2.0-alpha..1").is_none());
    assert_eq!(
        sanitize_semver_dir("v0.2.0-alpha.1").unwrap(),
        "0.2.0-alpha.1"
    );

    // Full roadmap prerelease ladder: alpha.1 < alpha.2 < beta.1 < beta.2 < rc.1 < release.
    let ladder = [
        "1.6.0-alpha.1",
        "1.6.0-alpha.2",
        "1.6.0-alpha.10",
        "1.6.0-beta.1",
        "1.6.0-beta.2",
        "1.6.0-rc.1",
        "1.6.0",
    ];
    for pair in ladder.windows(2) {
        assert!(
            is_newer_version(pair[0], pair[1]),
            "expected {} < {}",
            pair[0],
            pair[1]
        );
        assert!(
            !is_newer_version(pair[1], pair[0]),
            "expected {} not < {}",
            pair[1],
            pair[0]
        );
    }
}

#[cfg(target_os = "windows")]
#[test]
fn semver_pe_script_orders_prereleases_monotonically() {
    let script = include_str!("../../../tools/semver-pe.ps1");
    let check = format!(
        "{script}\n\
         $versions = @('1.6.0-alpha.1', '1.6.0-alpha.2', '1.6.0-alpha.10', '1.6.0-beta.1', '1.6.0-beta.2', '1.6.0-rc.1', '1.6.0')\n\
         $nums = $versions | ForEach-Object {{ ConvertTo-WindowsNumericVersion $_ }}\n\
         $nums -join ','"
    );
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &check])
        .output()
        .expect("run powershell for semver-pe.ps1");
    assert!(
        output.status.success(),
        "semver-pe.ps1 failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let actual = String::from_utf8_lossy(&output.stdout).trim().to_string();
    assert_eq!(
        actual,
        "1.6.0.1,1.6.0.2,1.6.0.10,1.6.0.10001,1.6.0.10002,1.6.0.20001,1.6.0.30000"
    );
}

#[test]
fn parses_synthetic_github_release_and_matches_assets() {
    let payload = r#"{
        "tag_name": "v0.3.0",
        "html_url": "https://github.com/YogeGod/dawsu-rs/releases/tag/v0.3.0",
        "body": "Installer, portable ZIP, and update checker.",
        "assets": [
            {
                "name": "dawsu-v0.3.0-windows-x64-setup.exe",
                "browser_download_url": "https://github.com/YogeGod/dawsu-rs/releases/download/v0.3.0/dawsu-v0.3.0-windows-x64-setup.exe",
                "size": 12345678
            },
            {
                "name": "dawsu-v0.3.0-windows-x64-portable.zip",
                "browser_download_url": "https://github.com/YogeGod/dawsu-rs/releases/download/v0.3.0/dawsu-v0.3.0-windows-x64-portable.zip",
                "size": 11223344
            },
            {
                "name": "SHA256SUMS.txt",
                "browser_download_url": "https://github.com/YogeGod/dawsu-rs/releases/download/v0.3.0/SHA256SUMS.txt",
                "size": 256
            }
        ]
    }"#;

    let parsed = parse_github_release(payload).expect("valid release JSON");
    assert_eq!(parsed.tag_name, "v0.3.0");
    assert_eq!(parsed.version, "0.3.0");
    let (installer_url, portable_url) =
        select_platform_assets(&parsed.assets, platform_token("windows", "x86_64"));
    assert_eq!(
        installer_url.as_deref(),
        Some(
            "https://github.com/YogeGod/dawsu-rs/releases/download/v0.3.0/dawsu-v0.3.0-windows-x64-setup.exe"
        )
    );
    assert_eq!(
        portable_url.as_deref(),
        Some(
            "https://github.com/YogeGod/dawsu-rs/releases/download/v0.3.0/dawsu-v0.3.0-windows-x64-portable.zip"
        )
    );
    // The host-bound parse uses the same filter for the running platform.
    assert_eq!(
        (parsed.installer_url.clone(), parsed.portable_url.clone()),
        select_platform_assets(
            &parsed.assets,
            platform_token(std::env::consts::OS, std::env::consts::ARCH)
        )
    );
    assert_eq!(
        parsed.sha256sums_url.as_deref(),
        Some("https://github.com/YogeGod/dawsu-rs/releases/download/v0.3.0/SHA256SUMS.txt")
    );

    let result = build_update_result("0.1.0", parsed);
    assert!(result.update_available);
    assert_eq!(result.current_version, "0.1.0");
    assert_eq!(result.latest_version, "0.3.0");
    assert_eq!(result.notes, "Installer, portable ZIP, and update checker.");
}

fn asset(name: &str) -> ReleaseAsset {
    ReleaseAsset {
        name: name.to_string(),
        download_url: format!(
            "https://github.com/YogeGod/dawsu-rs/releases/download/v1.3.0/{name}"
        ),
        size: 1,
    }
}

#[test]
fn platform_token_names_the_windows_release_assets() {
    assert_eq!(platform_token("windows", "x86_64"), Some("windows-x64"));
    assert_eq!(platform_token("windows", "aarch64"), None);
    assert_eq!(platform_token("macos", "aarch64"), None);
    assert_eq!(platform_token("linux", "x86_64"), None);
}

#[test]
fn asset_filter_requires_the_platform_token_and_never_picks_stray_files() {
    // Stray files come first so a fallback or first-match bug would pick them.
    let assets = vec![
        asset("foo.exe"),
        asset("foo.zip"),
        asset("tools-setup.exe"),
        asset("extras-portable.zip"),
        asset("dawsu-v1.3.0-windows-x64-setup.exe"),
        asset("dawsu-v1.3.0-windows-x64-portable.zip"),
        asset("SHA256SUMS.txt"),
    ];
    let url = |n: &str| Some(asset(n).download_url);
    assert_eq!(
        select_platform_assets(&assets, platform_token("windows", "x86_64")),
        (
            url("dawsu-v1.3.0-windows-x64-setup.exe"),
            url("dawsu-v1.3.0-windows-x64-portable.zip")
        )
    );
    for (os, arch) in [("macos", "aarch64"), ("linux", "x86_64")] {
        assert_eq!(
            select_platform_assets(&assets, platform_token(os, arch)),
            (None, None),
            "{os}/{arch} must get no package from Windows-only assets"
        );
    }
    let stray_only = vec![asset("foo.exe"), asset("foo.zip")];
    assert_eq!(
        select_platform_assets(&stray_only, platform_token("windows", "x86_64")),
        (None, None)
    );
    assert_eq!(select_platform_assets(&assets, Some("")), (None, None));
}

#[test]
fn bounded_read_enforces_cap_without_unbounded_allocation() {
    assert_eq!(
        read_bounded(std::io::Cursor::new(vec![b'a'; 16]), 16).unwrap(),
        BoundedRead::WithinLimit(vec![b'a'; 16])
    );
    assert_eq!(
        read_bounded(std::io::Cursor::new(vec![b'a'; 17]), 16).unwrap(),
        BoundedRead::Exceeded
    );
    assert_eq!(
        read_bounded(std::io::repeat(b'x'), 1024).unwrap(),
        BoundedRead::Exceeded
    );
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let child = Command::new("cmd")
            .args(["/C", "for /L %i in (1,1,5000) do @echo 0123456789"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(0x0800_0000)
            .spawn()
            .unwrap();
        let err = collect_bounded_output(child, "GitHub Releases check", true, 32)
            .expect_err("oversized stream must fail");
        assert!(err.contains("larger than allowed"), "{err}");
    }
}

#[test]
fn parse_sha256sums_and_verify_sha256_catch_tampering() {
    let data = b"dawsu release artifact bytes";
    let expected = sha256_hex(data);
    // Known NIST vector sanity check for "abc".
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let manifest = format!(
        "# dawsu! release checksums\n\
         {}  dawsu-v0.3.0-windows-x64-portable.zip\n\
         0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef *dawsu-v0.3.0-windows-x64-setup.exe\n",
        expected.to_ascii_uppercase()
    );

    let found = parse_sha256sums(&manifest, "dawsu-v0.3.0-windows-x64-portable.zip")
        .expect("should find portable zip digest");
    assert_eq!(found, expected);
    assert!(verify_sha256(data, &found).is_ok());

    let mut tampered = data.to_vec();
    tampered[0] ^= 0x01;
    let err = verify_sha256(&tampered, &found).expect_err("tampered bytes must fail");
    assert!(err.contains("SHA-256 mismatch"), "unexpected error: {err}");

    assert!(parse_sha256sums(&manifest, "missing-file.zip").is_none());
    assert!(verify_sha256(data, "not-hex").is_err());
}

#[test]
fn portable_swap_script_relaunches_renamed_exe_case_insensitively() {
    let script = portable_swap_script();
    let expand = script.find("Expand-Archive").expect("extracts the ZIP");
    let relaunch = script
        .find(PORTABLE_RELAUNCH_PS)
        .expect("ends with the relaunch step");
    assert!(expand < relaunch, "relaunch must run after extraction");
    assert!(script.ends_with(PORTABLE_RELAUNCH_PS));
    assert!(!script.contains('"'), "-Command mangles double quotes");
    for needle in [
        "$newExe = Join-Path $env:DAWSU_DIR 'dawsu.exe'",
        "if ((Test-Path -LiteralPath $newExe) -and ([IO.Path]::GetFileName($env:DAWSU_EXE) -ine 'dawsu.exe'))",
        "Remove-Item -LiteralPath $env:DAWSU_EXE -Force -ErrorAction SilentlyContinue; Start-Process -FilePath $newExe",
        "else { Start-Process -FilePath $env:DAWSU_EXE }",
    ] {
        assert!(PORTABLE_RELAUNCH_PS.contains(needle), "missing: {needle}");
    }
}

/// Runs the shipped relaunch step in Windows PowerShell with `Start-Process` swapped for an
/// echo, against real files: returns (launched path, whether the running exe still exists).
#[cfg(target_os = "windows")]
fn run_relaunch_step(tag: &str, running: &str, extracted: &[&str]) -> (String, bool) {
    let dir = temp_test_dir(tag);
    let exe = dir.join(running);
    fs::write(&exe, b"old").unwrap();
    for name in extracted {
        fs::write(dir.join(name), b"new").unwrap();
    }
    let script = PORTABLE_RELAUNCH_PS.replace("Start-Process -FilePath", "Write-Output");
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .env("DAWSU_DIR", &dir)
        .env("DAWSU_EXE", &exe)
        .output()
        .expect("run powershell");
    let still_there = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy() == running);
    let _ = fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let launched = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (
        Path::new(&launched)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(launched),
        still_there,
    )
}

#[cfg(target_os = "windows")]
#[test]
fn portable_relaunch_step_runs_correctly_in_powershell() {
    // Old name: the renamed dawsu.exe replaces it.
    assert_eq!(
        run_relaunch_step("relaunch-old-name", "dawsu-tauri.exe", &["dawsu.exe"]),
        ("dawsu.exe".to_string(), false)
    );
    // Already dawsu.exe: relaunch itself, delete nothing.
    assert_eq!(
        run_relaunch_step("relaunch-same-name", "dawsu.exe", &[]),
        ("dawsu.exe".to_string(), true)
    );
    // DAWSU.EXE is the same NTFS file as dawsu.exe: it must not delete itself.
    assert_eq!(
        run_relaunch_step("relaunch-upper-case", "DAWSU.EXE", &[]),
        ("DAWSU.EXE".to_string(), true)
    );
    // Old package without dawsu.exe: keep and relaunch the running exe.
    assert_eq!(
        run_relaunch_step("relaunch-no-new-exe", "dawsu-tauri.exe", &[]),
        ("dawsu-tauri.exe".to_string(), true)
    );
    // Paths containing spaces, brackets, and single quotes must not break relaunch.
    assert_eq!(
        run_relaunch_step(
            "relaunch [special] 'dir'",
            "dawsu-tauri.exe",
            &["dawsu.exe"]
        ),
        ("dawsu.exe".to_string(), false)
    );
}

fn temp_test_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dawsu-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn verify_and_write_installer_accepts_valid_hash_and_rejects_tampered_bytes() {
    let root = temp_test_dir("updater-verify-stage");
    let data_root = root.join("appdata");
    let installer_bytes = b"MZ-fake-inno-setup-binary-bytes";
    let digest = sha256_hex(installer_bytes);
    let sums = format!("{digest}  dawsu-v1.1.0-windows-x64-setup.exe\n");

    let ok = verify_and_write_installer(
        &data_root,
        "v1.1.0",
        "dawsu-v1.1.0-windows-x64-setup.exe",
        installer_bytes,
        &sums,
    )
    .expect("valid installer must verify and stage");
    assert_eq!(ok.version, "1.1.0");
    assert_eq!(ok.sha256, digest);
    assert_eq!(ok.size_bytes, installer_bytes.len() as u64);
    assert!(Path::new(&ok.installer_path).is_file());
    assert!(validate_staged_installer_path(&data_root, Path::new(&ok.installer_path)).is_ok());
    assert!(verify_file_sha256(Path::new(&ok.installer_path), &digest).is_ok());

    // Tampered bytes must be refused and leave no file in the new version folder.
    let mut tampered = installer_bytes.to_vec();
    tampered[0] ^= 0xff;
    let err = verify_and_write_installer(
        &data_root,
        "v1.2.0",
        "dawsu-v1.2.0-windows-x64-setup.exe",
        &tampered,
        &format!("{digest}  dawsu-v1.2.0-windows-x64-setup.exe\n"),
    )
    .expect_err("tampered installer must be rejected");
    assert!(err.contains("SHA-256 mismatch"), "{err}");
    assert!(!updates_dir(&data_root).join("1.2.0").exists());

    // Path outside updates folder must be refused.
    let outside = root.join("outside.exe");
    fs::write(&outside, b"bad").unwrap();
    assert!(validate_staged_installer_path(&data_root, &outside).is_err());

    // Filename sanitization rejects drive letters / ADS colons and traversal.
    assert!(validate_safe_filename("C:evil.exe").is_err());
    assert!(validate_safe_filename("foo.exe:bar").is_err());
    assert!(validate_safe_filename("../evil.exe").is_err());
    assert!(require_release_asset_url("https://evil.example/setup.exe", "installer").is_err());
    assert!(
        require_release_asset_url(
            "https://github.com/YogeGod/dawsu-rs/releases/download/v1.0.0/setup.exe",
            "installer",
        )
        .is_ok()
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn staged_update_state_and_installed_detection() {
    let root = temp_test_dir("updater-installed-check");
    let data_root = root.join("appdata");
    let ok = verify_and_write_installer(
        &data_root,
        "v1.1.0",
        "dawsu-v1.1.0-windows-x64-setup.exe",
        b"verified-installer-bytes",
        &format!(
            "{}  dawsu-v1.1.0-windows-x64-setup.exe\n",
            sha256_hex(b"verified-installer-bytes")
        ),
    )
    .unwrap();

    let staged = StagedUpdate::default();
    assert!(staged.take_armed().is_none());
    assert!(staged.arm_verified_download(&data_root).is_err());

    staged.record_download(VerifiedDownload {
        version: ok.version.clone(),
        path: PathBuf::from(&ok.installer_path),
        expected_sha256: ok.sha256.clone(),
        kind: UpdatePackageKind::Installer,
    });
    // Not armed yet -> take_armed is None.
    assert!(staged.take_armed().is_none());
    // Arm then clear -> take_armed is None.
    staged.arm_verified_download(&data_root).unwrap();
    staged.clear();
    assert!(staged.take_armed().is_none());
    // Arm then take -> returns once.
    staged.arm_verified_download(&data_root).unwrap();
    assert!(staged.take_armed().is_some());
    assert!(staged.take_armed().is_none());

    let portable_dir = root.join("portable");
    fs::create_dir_all(&portable_dir).unwrap();
    let portable_exe = portable_dir.join("dawsu.exe");
    fs::write(&portable_exe, b"exe").unwrap();
    assert!(!is_installed_copy_at(&portable_exe));

    if cfg!(target_os = "windows") {
        let installed_dir = root.join("installed");
        fs::create_dir_all(&installed_dir).unwrap();
        let installed_exe = installed_dir.join("dawsu.exe");
        fs::write(&installed_exe, b"exe").unwrap();
        fs::write(installed_dir.join("unins001.exe"), b"unins").unwrap();
        assert!(is_installed_copy_at(&installed_exe));
    }
    let _ = fs::remove_dir_all(&root);
}

fn build_minimal_zip(entries: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &name in entries {
        let offset = out.len() as u32;
        let nb = name.as_bytes();
        // Local file header
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&[0; 12]);
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        // Central directory header
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        cd.extend_from_slice(&[0; 12]);
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&[0; 8]);
        cd.extend_from_slice(&offset.to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let cd_offset = out.len() as u32;
    let cd_size = cd.len() as u32;
    out.extend_from_slice(&cd);
    // EOCD
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[test]
fn flat_portable_zip_validator_accepts_flat_and_rejects_traversal() {
    let good = build_minimal_zip(&["dawsu-tauri.exe", "README.txt"]);
    assert_eq!(
        validate_flat_portable_zip(&good).unwrap(),
        vec!["dawsu-tauri.exe", "README.txt"]
    );

    let evil = build_minimal_zip(&["../evil.exe"]);
    assert!(validate_flat_portable_zip(&evil).is_err());

    let deep = build_minimal_zip(&["a/b/c.dll"]);
    assert!(validate_flat_portable_zip(&deep).is_err());

    // Unix symlink (version_made_by OS=3, external attrs S_IFLNK = 0o120000 << 16) must be refused.
    let mut symlink_zip = build_minimal_zip(&["link"]);
    let cd_pos = symlink_zip
        .windows(4)
        .position(|w| w == b"PK\x01\x02")
        .unwrap();
    symlink_zip[cd_pos + 5] = 3;
    let sym_attr = (0o120777u32) << 16;
    symlink_zip[cd_pos + 38..cd_pos + 42].copy_from_slice(&sym_attr.to_le_bytes());
    assert!(
        validate_flat_portable_zip(&symlink_zip)
            .unwrap_err()
            .contains("symlink")
    );

    assert_eq!(
        strip_unc_prefix(Path::new(r"\\?\C:\Tools\dawsu.exe")),
        r"C:\Tools\dawsu.exe"
    );
    assert_eq!(
        strip_unc_prefix(Path::new(r"\\?\UNC\server\share\dawsu.exe")),
        r"\\server\share\dawsu.exe"
    );
}

#[test]
fn installer_shell_execute_path_strips_extended_unc_prefixes() {
    assert_eq!(
        installer_shell_execute_path(Path::new(
            r"\\?\C:\Users\Alice\AppData\Local\Temp\dawsu-setup.exe"
        )),
        r"C:\Users\Alice\AppData\Local\Temp\dawsu-setup.exe"
    );
    assert_eq!(
        installer_shell_execute_path(Path::new(r"\\?\UNC\fileserver\updates\dawsu setup.exe")),
        r"\\fileserver\updates\dawsu setup.exe"
    );
    assert_eq!(
        installer_shell_execute_path(Path::new(r"C:\Users\Alice\dawsu-setup.exe")),
        r"C:\Users\Alice\dawsu-setup.exe"
    );

    // End to end: the canonicalized staged path (`\\?\` on Windows) reaches ShellExecuteW plain.
    let root = temp_test_dir("updater-shell-execute-path");
    let data_root = root.join("appdata");
    let staged_dir = updates_dir(&data_root).join("1.1.0");
    fs::create_dir_all(&staged_dir).unwrap();
    let staged = staged_dir.join("dawsu-v1.1.0-windows-x64-setup.exe");
    fs::write(&staged, b"MZ").unwrap();
    let canon = validate_staged_installer_path(&data_root, &staged).unwrap();
    let shell_path = installer_shell_execute_path(&canon);
    assert!(!shell_path.starts_with(r"\\?\"), "{shell_path}");
    assert!(
        shell_path.ends_with("dawsu-v1.1.0-windows-x64-setup.exe"),
        "{shell_path}"
    );
    assert!(Path::new(&shell_path).is_file(), "{shell_path}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn installer_launch_args_trigger_inno_silent_relaunch_without_restart_manager() {
    let args = installer_launch_args();
    #[cfg(target_os = "windows")]
    {
        for required in ["/SILENT", "/CLOSEAPPLICATIONS", "/relaunch=1"] {
            assert!(args.contains(&required), "missing {required} in {args:?}");
        }
        assert!(
            !args.contains(&"/RESTARTAPPLICATIONS"),
            "/RESTARTAPPLICATIONS overrides RestartApplications=no: {args:?}"
        );
    }
    #[cfg(not(target_os = "windows"))]
    assert!(args.is_empty(), "{args:?}");

    // The installer script must keep the matching switches.
    let iss = include_str!("../../../installer/dawsu.iss");
    assert!(iss.contains("RestartApplications=no"));
    assert!(iss.contains("{param:relaunch|0}"));
}

// --- transport.rs: curl command shape, HTTPS refusal, bounded child output (no network) ---

fn curl_args(timeout: u64, max: u64, accept: Option<&str>) -> Vec<String> {
    crate::transport::build_curl_command(timeout, max, accept)
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

fn has_pair(args: &[String], flag: &str, value: &str) -> bool {
    args.windows(2).any(|w| w[0] == flag && w[1] == value)
}

#[test]
fn curl_command_pins_https_redirect_size_and_header_limits() {
    let cmd = crate::transport::build_curl_command(7, 1234, None);
    let program = cmd.get_program().to_string_lossy().into_owned();
    assert_eq!(program, if cfg!(windows) { "curl.exe" } else { "curl" });

    let args = curl_args(7, 1234, None);
    for flag in ["--silent", "--show-error", "--fail", "--location"] {
        assert!(args.iter().any(|a| a == flag), "missing {flag}: {args:?}");
    }
    assert!(has_pair(&args, "--max-redirs", "5"), "{args:?}");
    assert!(has_pair(&args, "--max-time", "7"), "{args:?}");
    assert!(has_pair(&args, "--max-filesize", "1234"), "{args:?}");
    assert!(has_pair(&args, "--proto", "=https"), "{args:?}");
    assert!(has_pair(&args, "--proto-redir", "=https"), "{args:?}");
    assert!(
        has_pair(
            &args,
            "-H",
            &format!("User-Agent: dawsu-updater/{CURRENT_VERSION}")
        ),
        "{args:?}"
    );
    assert!(!args.iter().any(|a| a.starts_with("Accept:")), "{args:?}");

    let with_accept = curl_args(7, 1234, Some("application/vnd.github+json"));
    assert!(
        has_pair(&with_accept, "-H", "Accept: application/vnd.github+json"),
        "{with_accept:?}"
    );
}

#[test]
fn curl_transport_refuses_non_https_urls_before_spawning() {
    let err = crate::transport::curl_https_bytes(
        "http://github.com/x",
        "GitHub Releases check",
        true,
        5,
        16,
        None,
    )
    .expect_err("plain HTTP must be refused");
    assert_eq!(err, "Refusing non-HTTPS URL for GitHub Releases check.");

    let root = temp_test_dir("updater-transport-http");
    let dest = root.join("out.bin");
    let err = crate::transport::curl_https_to_file(
        "  ftp://example.com/x.exe",
        &dest,
        "Update package download",
        5,
        16,
    )
    .expect_err("non-HTTPS download must be refused");
    assert_eq!(err, "Refusing non-HTTPS URL for Update package download.");
    assert!(!dest.exists());
    let _ = fs::remove_dir_all(&root);
}

#[cfg(target_os = "windows")]
fn cmd_child(script: &str, stdout: Stdio, stderr: Stdio) -> std::process::Child {
    use std::os::windows::process::CommandExt;
    Command::new("cmd")
        .args(["/C", script])
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .creation_flags(0x0800_0000)
        .spawn()
        .unwrap()
}

#[cfg(target_os = "windows")]
#[test]
fn bounded_output_reports_success_and_curl_failures() {
    let piped = || cmd_child("echo hello", Stdio::piped(), Stdio::piped());
    let out = collect_bounded_output(piped(), "ctx", false, 1024).expect("success");
    assert_eq!(String::from_utf8_lossy(&out).trim(), "hello");

    let err = collect_bounded_output(
        cmd_child("echo boom 1>&2 & exit /b 3", Stdio::piped(), Stdio::piped()),
        "SHA256SUMS.txt download",
        false,
        1024,
    )
    .expect_err("non-zero exit must fail");
    assert_eq!(err, "SHA256SUMS.txt download failed: boom");

    let err = collect_bounded_output(
        cmd_child("exit /b 2", Stdio::piped(), Stdio::piped()),
        "ctx",
        false,
        1024,
    )
    .expect_err("non-zero exit must fail");
    assert!(err.starts_with("ctx failed (status "), "{err}");

    let not_found = "echo curl: (22) The requested URL returned error: 404 1>&2 & exit /b 22";
    let err = collect_bounded_output(
        cmd_child(not_found, Stdio::piped(), Stdio::piped()),
        "GitHub Releases check",
        true,
        1024,
    )
    .expect_err("404 must fail");
    assert!(err.starts_with("No public release was found"), "{err}");

    // The friendly 404 text is only for the release check; downloads keep curl's message.
    let err = collect_bounded_output(
        cmd_child(not_found, Stdio::piped(), Stdio::piped()),
        "Update package download",
        false,
        1024,
    )
    .expect_err("404 must fail");
    assert!(err.starts_with("Update package download failed: "), "{err}");
    assert!(err.contains("404"), "{err}");
}

#[cfg(target_os = "windows")]
#[test]
fn bounded_output_requires_piped_stdout_and_stderr() {
    let err = collect_bounded_output(
        cmd_child("echo x", Stdio::null(), Stdio::piped()),
        "ctx",
        false,
        16,
    )
    .expect_err("missing stdout pipe");
    assert_eq!(err, "Could not capture stdout for ctx.");

    let err = collect_bounded_output(
        cmd_child("echo x", Stdio::piped(), Stdio::null()),
        "ctx",
        false,
        16,
    )
    .expect_err("missing stderr pipe");
    assert_eq!(err, "Could not capture stderr for ctx.");
}

// --- download.rs: file digests and the download flow through a fake transport ---

#[test]
fn verify_file_sha256_checks_input_size_and_digest() {
    let root = temp_test_dir("updater-file-sha");
    let file = root.join("pkg.bin");
    fs::write(&file, b"package bytes").unwrap();
    let digest = sha256_hex(b"package bytes");

    assert!(verify_file_sha256(&file, &format!("  {}  ", digest.to_ascii_uppercase())).is_ok());
    let err = verify_file_sha256(&file, "abc").expect_err("short digest");
    assert!(err.contains("64 hexadecimal"), "{err}");
    let err = verify_file_sha256(&file, &sha256_hex(b"other")).expect_err("mismatch");
    assert!(err.starts_with("SHA-256 mismatch"), "{err}");
    let err = verify_file_sha256(&root.join("missing.bin"), &digest).expect_err("missing");
    assert!(err.starts_with("Could not read file for SHA-256"), "{err}");

    // Over the 256 MiB installer cap: refused from metadata, before reading.
    let big = root.join("big.bin");
    fs::File::create(&big)
        .unwrap()
        .set_len(256 * 1024 * 1024 + 1)
        .unwrap();
    let err = verify_file_sha256(&big, &digest).expect_err("oversized");
    assert!(
        err.contains("exceeds maximum allowed installer size"),
        "{err}"
    );
    let _ = fs::remove_dir_all(&root);
}

const ASSET_BASE: &str = "https://github.com/YogeGod/dawsu-rs/releases/download/v1.4.0/";
const SETUP_NAME: &str = "dawsu-v1.4.0-windows-x64-setup.exe";
const PORTABLE_NAME: &str = "dawsu-v1.4.0-windows-x64-portable.zip";

fn test_release(installer: bool, portable: bool, sums: bool) -> super::ParsedRelease {
    let url = |name: &str| format!("{ASSET_BASE}{name}");
    super::ParsedRelease {
        tag_name: "v1.4.0".into(),
        version: "1.4.0".into(),
        release_url: "https://github.com/YogeGod/dawsu-rs/releases/tag/v1.4.0".into(),
        notes: String::new(),
        installer_url: installer.then(|| url(SETUP_NAME)),
        portable_url: portable.then(|| url(PORTABLE_NAME)),
        sha256sums_url: sums.then(|| url("SHA256SUMS.txt")),
        assets: Vec::new(),
    }
}

type FetchResult = Result<(DownloadedUpdate, VerifiedDownload), String>;

/// Runs the download flow with a fake transport serving `sums` and `package` from memory.
fn fake_download(
    data_root: &Path,
    release: &super::ParsedRelease,
    prefer_portable: bool,
    sums: Result<Vec<u8>, String>,
    package: Result<Vec<u8>, String>,
) -> FetchResult {
    crate::download::download_and_verify_release_with(
        data_root,
        release,
        prefer_portable,
        |url, context, is_release_check, timeout, max, accept| {
            assert_eq!(url, format!("{ASSET_BASE}SHA256SUMS.txt"));
            assert_eq!(context, "SHA256SUMS.txt download");
            assert!(!is_release_check);
            assert_eq!(
                (timeout, max, accept),
                (20, super::MAX_SHA256SUMS_BYTES, None)
            );
            sums
        },
        |url, dest, context, timeout, max| {
            assert!(url.starts_with(ASSET_BASE), "{url}");
            assert_eq!(context, "Update package download");
            assert_eq!((timeout, max), (180, 256 * 1024 * 1024));
            assert!(dest.to_string_lossy().ends_with(".part"), "{dest:?}");
            fs::write(dest, package?).unwrap();
            Ok(())
        },
    )
}

fn no_fetch(data_root: &Path, release: &super::ParsedRelease) -> String {
    crate::download::download_and_verify_release_with(
        data_root,
        release,
        false,
        |_, _, _, _, _, _| panic!("must fail before fetching SHA256SUMS.txt"),
        |_, _, _, _, _| panic!("must fail before downloading"),
    )
    .expect_err("release must be refused before any fetch")
}

fn version_dir_files(data_root: &Path) -> Vec<String> {
    match fs::read_dir(updates_dir(data_root).join("1.4.0")) {
        Ok(rd) => rd
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => Vec::new(),
    }
}

#[test]
fn download_refuses_incomplete_or_untrusted_releases_before_fetching() {
    let data_root = temp_test_dir("updater-dl-prefetch").join("appdata");

    // Public entry point: no package at all fails before any network access.
    let err = super::download_and_verify_release(&data_root, &test_release(false, false, true))
        .expect_err("no package");
    assert_eq!(
        err,
        "This release does not include an installer or portable ZIP."
    );

    let err = no_fetch(&data_root, &test_release(true, false, false));
    assert_eq!(err, "This release does not include SHA256SUMS.txt.");

    let mut outside = test_release(true, false, true);
    outside.installer_url = Some("https://evil.example/setup.exe".into());
    assert!(no_fetch(&data_root, &outside).starts_with("Refusing update package URL"));

    let mut plain_http = test_release(true, false, true);
    plain_http.sha256sums_url = Some(format!("http://github.com/{SETUP_NAME}"));
    assert_eq!(
        no_fetch(&data_root, &plain_http),
        "Refusing non-HTTPS URL for SHA256SUMS.txt."
    );

    let mut bad_version = test_release(true, false, true);
    bad_version.version = "latest".into();
    assert!(no_fetch(&data_root, &bad_version).starts_with("Invalid update version"));

    let mut no_name = test_release(true, false, true);
    no_name.installer_url = Some(ASSET_BASE.into());
    assert_eq!(
        no_fetch(&data_root, &no_name),
        "Update URL does not end with a valid filename."
    );
    assert!(!updates_dir(&data_root).exists());
    let _ = fs::remove_dir_all(data_root.parent().unwrap());
}

#[test]
fn download_reports_checksum_manifest_and_transport_errors() {
    let data_root = temp_test_dir("updater-dl-manifest").join("appdata");
    let release = test_release(true, false, true);
    let pkg = b"MZ-installer".to_vec();

    let err = fake_download(
        &data_root,
        &release,
        false,
        Err("offline".into()),
        Ok(pkg.clone()),
    )
    .expect_err("sums fetch failure");
    assert_eq!(err, "offline");

    let err = fake_download(
        &data_root,
        &release,
        false,
        Ok(vec![0xff, 0xfe]),
        Ok(pkg.clone()),
    )
    .expect_err("non-UTF-8 sums");
    assert!(
        err.starts_with("SHA256SUMS.txt is not valid UTF-8"),
        "{err}"
    );

    let other = format!("{}  other.exe\n", sha256_hex(&pkg));
    let err = fake_download(
        &data_root,
        &release,
        false,
        Ok(other.into_bytes()),
        Ok(pkg.clone()),
    )
    .expect_err("unlisted file");
    assert_eq!(
        err,
        format!("SHA256SUMS.txt does not list a checksum for {SETUP_NAME}. Refusing to install.")
    );

    let sums = format!("{}  {SETUP_NAME}\n", sha256_hex(&pkg));
    let err = fake_download(
        &data_root,
        &release,
        false,
        Ok(sums.into_bytes()),
        Err("Update package download failed: timeout".into()),
    )
    .expect_err("download failure");
    assert_eq!(err, "Update package download failed: timeout");
    assert!(
        !updates_dir(&data_root)
            .join("1.4.0")
            .join(SETUP_NAME)
            .exists()
    );
    let _ = fs::remove_dir_all(data_root.parent().unwrap());
}

#[test]
fn download_deletes_truncated_or_corrupt_packages() {
    let data_root = temp_test_dir("updater-dl-corrupt").join("appdata");
    let release = test_release(true, false, true);
    let pkg = b"MZ-full-installer-payload".to_vec();
    let sums = format!("{}  {SETUP_NAME}\n", sha256_hex(&pkg));
    let mut flipped = pkg.clone();
    flipped[3] ^= 0x20;

    for bad in [pkg[..pkg.len() / 2].to_vec(), Vec::new(), flipped] {
        let err = fake_download(
            &data_root,
            &release,
            false,
            Ok(sums.clone().into_bytes()),
            Ok(bad),
        )
        .expect_err("corrupt package must be refused");
        assert!(err.starts_with("SHA-256 mismatch"), "{err}");
        assert!(version_dir_files(&data_root).is_empty(), "leftover files");
    }
    let _ = fs::remove_dir_all(data_root.parent().unwrap());
}

#[test]
fn download_stages_verified_installer() {
    let data_root = temp_test_dir("updater-dl-installer").join("appdata");
    let pkg = b"MZ-verified-installer".to_vec();
    let digest = sha256_hex(&pkg);
    let sums = format!(
        "{}  {PORTABLE_NAME}\n{digest} *{SETUP_NAME}\n",
        sha256_hex(b"zip")
    );

    // A portable copy prefers the ZIP, but falls back to the installer when there is none.
    let (ui, verified) = fake_download(
        &data_root,
        &test_release(true, false, true),
        true,
        Ok(sums.into_bytes()),
        Ok(pkg.clone()),
    )
    .expect("valid installer");
    let dest = updates_dir(&data_root).join("1.4.0").join(SETUP_NAME);
    assert_eq!(ui.version, "1.4.0");
    assert_eq!(ui.sha256, digest);
    assert_eq!(ui.size_bytes, pkg.len() as u64);
    assert_eq!(Path::new(&ui.installer_path), dest);
    assert_eq!(verified.kind, UpdatePackageKind::Installer);
    assert_eq!(verified.path, dest);
    assert_eq!(verified.expected_sha256, digest);
    assert_eq!(fs::read(&dest).unwrap(), pkg);
    assert_eq!(version_dir_files(&data_root), vec![SETUP_NAME.to_string()]);
    let _ = fs::remove_dir_all(data_root.parent().unwrap());
}

#[test]
fn download_stages_portable_zip_only_when_flat() {
    let data_root = temp_test_dir("updater-dl-portable").join("appdata");
    let zip = build_minimal_zip(&["dawsu.exe", "README.txt"]);
    let sums = format!("{}  {PORTABLE_NAME}\n", sha256_hex(&zip));

    // Portable copy with both packages: takes the ZIP.
    let (ui, verified) = fake_download(
        &data_root,
        &test_release(true, true, true),
        true,
        Ok(sums.clone().into_bytes()),
        Ok(zip.clone()),
    )
    .expect("flat portable ZIP");
    assert_eq!(verified.kind, UpdatePackageKind::PortableZip);
    assert!(
        ui.installer_path.ends_with(PORTABLE_NAME),
        "{}",
        ui.installer_path
    );
    let _ = fs::remove_dir_all(&data_root);

    // Installed copy with only a ZIP published: still takes the ZIP.
    let (_, verified) = fake_download(
        &data_root,
        &test_release(false, true, true),
        false,
        Ok(sums.into_bytes()),
        Ok(zip),
    )
    .expect("portable-only release");
    assert_eq!(verified.kind, UpdatePackageKind::PortableZip);
    let _ = fs::remove_dir_all(&data_root);

    // Hash matches, but the ZIP escapes its folder: refused and deleted.
    let evil = build_minimal_zip(&["../evil.exe"]);
    let sums = format!("{}  {PORTABLE_NAME}\n", sha256_hex(&evil));
    let err = fake_download(
        &data_root,
        &test_release(false, true, true),
        true,
        Ok(sums.into_bytes()),
        Ok(evil),
    )
    .expect_err("traversal ZIP must be refused");
    assert!(!err.is_empty());
    assert!(version_dir_files(&data_root).is_empty(), "leftover files");
    let _ = fs::remove_dir_all(data_root.parent().unwrap());
}
