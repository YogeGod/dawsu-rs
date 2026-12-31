use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn make_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("dawsu-vst3-scan-{label}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn skips_nested_binaries_inside_vst3_bundles() {
    let root = make_temp_dir("nested");

    // Bundle with nested .vst3 binary inside Contents/x86_64-win/
    let bundle = root.join("Vital.vst3");
    let nested_dir = bundle.join("Contents").join("x86_64-win");
    fs::create_dir_all(&nested_dir).unwrap();
    fs::write(nested_dir.join("Vital.vst3"), b"binary").unwrap();

    // Vendor subfolder with an effect bundle and a flat .VST3 file
    let vendor_dir = root.join("FabFilter");
    let fx_bundle = vendor_dir.join("Pro-Q 3.vst3");
    fs::create_dir_all(fx_bundle.join("Contents").join("x86_64-win")).unwrap();
    fs::write(fx_bundle.join("Contents").join("x86_64-win").join("Pro-Q 3.vst3"), b"binary").unwrap();
    let flat_plugin = vendor_dir.join("LegacySynth.VST3");
    fs::write(&flat_plugin, b"flat-dll").unwrap();

    // Unrelated file
    fs::write(vendor_dir.join("readme.txt"), b"ignore").unwrap();

    let found = discover_vst3_paths_in(std::slice::from_ref(&root));
    let _ = fs::remove_dir_all(&root);

    assert_eq!(found.len(), 3, "expected 3 top-level plugins, got {found:?}");
    assert!(found.contains(&bundle));
    assert!(found.contains(&fx_bundle));
    assert!(found.contains(&flat_plugin));
    assert!(!found.iter().any(|p| p.to_string_lossy().contains("Contents")), "nested bundle binary should be skipped: {found:?}");
}

#[test]
fn parses_instrument_and_fx_scan_lines() {
    let path = Path::new("/plugins/Multi.vst3");
    let stdout = "\
CLASS\t0123456789ABCDEF0123456789ABCDEF\tVital\tVital Audio\tInstrument|Synth\r\n\
CLASS\tFEDCBA9876543210FEDCBA9876543210\tValhallaRoom\tValhalla DSP\tFx|Reverb\n\
CLASS\tAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA1\tHybridBox\tAcme\tInstrument|Fx|Sampler\n";

    let plugins = parse_scan_output(path, stdout).unwrap();
    assert_eq!(plugins.len(), 3);

    assert_eq!(plugins[0].name, "Vital");
    assert_eq!(plugins[0].vendor, "Vital Audio");
    assert!(plugins[0].is_instrument);
    assert!(!plugins[0].is_effect);

    assert_eq!(plugins[1].name, "ValhallaRoom");
    assert!(!plugins[1].is_instrument);
    assert!(plugins[1].is_effect);

    assert_eq!(plugins[2].name, "HybridBox");
    assert!(plugins[2].is_instrument);
    assert!(plugins[2].is_effect);

    // The scan cache keeps every field.
    let cached = serde_json::to_string(&plugins).unwrap();
    assert_eq!(serde_json::from_str::<Vec<Vst3PluginInfo>>(&cached).unwrap(), plugins);
}

#[test]
fn reports_error_and_malformed_scan_lines() {
    let path = Path::new("/plugins/Broken.vst3");
    let err = parse_scan_output(path, "ERROR\tFailed to load module\n").unwrap_err();
    assert_eq!(err, ScanError::HostReported("Failed to load module".to_string()));

    let err = parse_scan_line(path, "CLASS\tonly-two-fields").unwrap_err();
    assert!(matches!(err, ScanError::MalformedLine(_)));
}

#[test]
fn lists_installed_vst3s_sorted_and_disambiguates_duplicates() {
    let root = std::env::temp_dir().join(format!("dawsu-vst3-installed-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("GGD Matt Garstka.vst3/Contents/x86_64-win")).unwrap();
    fs::write(root.join("GGD Matt Garstka.vst3/Contents/x86_64-win/GGD Matt Garstka.vst3"), b"bin").unwrap();
    fs::create_dir_all(root.join("VendorA")).unwrap();
    fs::create_dir_all(root.join("VendorB")).unwrap();
    fs::write(root.join("VendorA/Drums.vst3"), b"a").unwrap();
    fs::write(root.join("VendorB/Drums.vst3"), b"b").unwrap();

    let items = list_installed_vst3_in(std::slice::from_ref(&root));
    let _ = fs::remove_dir_all(&root);

    assert_eq!(items.len(), 3);
    assert!(items[0].label.starts_with("Drums — VendorA"));
    assert!(items[1].label.starts_with("Drums — VendorB"));
    assert_eq!(items[2].label, "GGD Matt Garstka");
}

#[test]
fn moduleinfo_fast_scan_inherits_vendor_and_requires_inner_binary() {
    let root = make_temp_dir("moduleinfo");
    let bundle = root.join("Vital.vst3");
    let resources = bundle.join("Contents").join("Resources");
    fs::create_dir_all(&resources).unwrap();
    let moduleinfo = serde_json::json!({
        "Name": "Vital",
        "Version": "1.5.5",
        "Factory Info": {
            "Vendor": "Vital Audio",
            "URL": "https://vital.audio",
            "E-Mail": "support@vital.audio",
            "Flags": { "Unicode": true, "Classes Discardable": false, "Component Non Discardable": false }
        },
        "Classes": [
            {
                "CID": "0123456789abcdef0123456789abcdef",
                "Category": "Audio Module Class",
                "Name": "Vital",
                "Sub Categories": ["Instrument", "Synth"]
            },
            {
                "CID": "FEDCBA9876543210FEDCBA9876543210",
                "Category": "Component Controller Class",
                "Name": "Vital Controller"
            },
            {
                "CID": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA1",
                "Category": "Audio Module Class",
                "Name": "VitalFX",
                "Vendor": "OverrideVendor",
                "Sub Categories": "Fx|Filter"
            }
        ]
    });
    fs::write(resources.join("moduleinfo.json"), serde_json::to_vec_pretty(&moduleinfo).unwrap()).unwrap();

    // Missing inner platform binary: must NEVER register from moduleinfo.json alone.
    assert!(try_scan_moduleinfo(&bundle).is_none());

    // Create matching inner binary for the active OS/architecture.
    bare_bundle(&root, "Vital", b"pe-binary");

    let parsed = try_scan_moduleinfo(&bundle).unwrap();
    let _ = fs::remove_dir_all(&root);

    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].name, "Vital");
    assert_eq!(parsed[0].vendor, "Vital Audio");
    assert_eq!(parsed[0].uid, "0123456789ABCDEF0123456789ABCDEF");
    assert!(parsed[0].is_instrument && !parsed[0].is_effect);
    assert_eq!(parsed[1].name, "VitalFX");
    assert_eq!(parsed[1].vendor, "OverrideVendor");
    assert!(parsed[1].is_effect && !parsed[1].is_instrument);
}

#[test]
fn blacklist_keys_on_inner_binary_and_invalidates_on_update() {
    let root = make_temp_dir("blacklist");
    let (bundle, inner) = bare_bundle(&root, "CrashingSynth", b"v1-binary");

    let blacklist_path = root.join("state").join("vst3-blacklist.json");
    let mut bl = Vst3Blacklist::default();
    bl.record_failure(&bundle, "Scan timed out".to_string());
    bl.save(&blacklist_path).unwrap();

    let loaded = Vst3Blacklist::load(&blacklist_path);
    assert_eq!(loaded.entries.len(), 1);
    assert!(loaded.is_blocked(&bundle).is_some());

    // Sleep past Windows NTFS 15.6 ms mtime resolution and update inner binary.
    std::thread::sleep(std::time::Duration::from_millis(40));
    fs::write(&inner, b"v2-fixed-binary-larger").unwrap();

    assert!(loaded.is_blocked(&bundle).is_none(), "updating inner binary must invalidate stale blacklist entry");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn tuid_com_and_canonical_round_trip_and_equivalence() {
    let raw = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF, 0x00];
    let canonical = tuid_bytes_to_canonical_hex(&raw);
    assert_eq!(canonical, "112233445566778899AABBCCDDEEFF00");
    let com_hex = swap_guid_byte_order(&canonical).unwrap();
    assert_eq!(com_hex, "443322116655887799AABBCCDDEEFF00");
    assert_eq!(swap_guid_byte_order(&com_hex).unwrap(), canonical);
    assert!(uids_equivalent(&canonical, &com_hex));
    assert!(uids_equivalent("{44332211-6655-8877-99AA-BBCCDDEEFF00}", &canonical));
}

#[test]
fn scan_plugin_drains_large_noisy_pipes_without_deadlock() {
    // Generate > 128 KiB across stdout + stderr (larger than OS 4-64 KiB pipe buffers)
    // plus one valid CLASS line on stdout.
    #[cfg(windows)]
    {
        let root = make_temp_dir("pipe-drain");
        let script = root.join("noisy_scan.cmd");
        // Plain cmd: starting PowerShell alone can take longer than the scan's 10 seconds on a busy computer.
        let body = format!(
            "@echo off\r\nfor /L %%i in (1,1,400) do (\r\necho {}\r\necho {} 1>&2\r\n)\r\n\
                 echo CLASS\t0123456789ABCDEF0123456789ABCDEF\tNoisySynth\tAcme\tInstrument^|Synth\r\n",
            "NOISE ".repeat(40),
            "ERR ".repeat(40)
        );
        fs::write(&script, body).unwrap();
        let plugins = scan_plugin(&script, Path::new("Noisy.vst3")).unwrap();
        let _ = fs::remove_dir_all(&root);
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].name, "NoisySynth");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let root = make_temp_dir("pipe-drain");
        let script = root.join("noisy_scan.sh");
        let body = "#!/bin/sh\n\
                i=0; while [ $i -lt 2000 ]; do echo 'NOISE_LINE_0123456789ABCDEF0123456789ABCDEF'; echo 'ERR_LINE_0123456789ABCDEF' >&2; i=$((i+1)); done\n\
                printf 'CLASS\\t0123456789ABCDEF0123456789ABCDEF\\tNoisySynth\\tAcme\\tInstrument|Synth\\n'\n";
        fs::write(&script, body).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let plugins = scan_plugin(&script, Path::new("Noisy.vst3")).unwrap();
        let _ = fs::remove_dir_all(&root);
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].name, "NoisySynth");
    }
}

/// A `.vst3` bundle with only the binary of this system. It writes no `moduleinfo.json`, without which only the
/// sidecar can name its classes.
fn bare_bundle(root: &Path, name: &str, bytes: &[u8]) -> (PathBuf, PathBuf) {
    let bundle = root.join(format!("{name}.vst3"));
    #[cfg(target_os = "windows")]
    let inner = bundle.join("Contents").join("x86_64-win").join(format!("{name}.vst3"));
    #[cfg(target_os = "macos")]
    let inner = bundle.join("Contents").join("MacOS").join(name);
    #[cfg(all(unix, not(target_os = "macos")))]
    let inner = bundle.join("Contents").join("x86_64-linux").join(format!("{name}.so"));
    fs::create_dir_all(inner.parent().unwrap()).unwrap();
    fs::write(&inner, bytes).unwrap();
    (bundle, inner)
}

fn info(path: &Path, name: &str) -> Vst3PluginInfo {
    Vst3PluginInfo {
        path: path.to_path_buf(),
        uid: "0123456789ABCDEF0123456789ABCDEF".into(),
        name: name.into(),
        vendor: "V".into(),
        is_instrument: true,
        is_effect: false,
    }
}

#[test]
fn single_scan_asks_the_sidecar_for_exactly_the_picked_path() {
    let root = make_temp_dir("single-pick");
    let (picked, _) = bare_bundle(&root, "Picked", b"bin-a");
    let (_other, _) = bare_bundle(&root, "Other", b"bin-b");
    let mut cache = Vst3ScanCache::default();
    let mut asked = Vec::new();
    let (found, source) = scan_one_cached(&picked, &mut cache, |p| {
        asked.push(p.to_path_buf());
        Ok(vec![info(p, "Picked")])
    })
    .unwrap();
    assert_eq!(asked, vec![picked.clone()], "only the picked plug-in is scanned");
    assert_eq!(source, SingleScanSource::Sidecar);
    assert_eq!(found[0].name, "Picked");
    assert_eq!(cache.entries.len(), 1);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cache_hit_skips_the_scan_and_a_changed_binary_rescans_only_that_entry() {
    let root = make_temp_dir("scan-cache");
    let (a, a_inner) = bare_bundle(&root, "Alpha", b"alpha-1");
    let (b, _) = bare_bundle(&root, "Beta", b"beta-1");
    let cache_file = root.join("state").join("vst3-scan-cache.json");
    let mut cache = Vst3ScanCache::default();
    for (p, n) in [(&a, "Alpha"), (&b, "Beta")] {
        scan_one_cached(p, &mut cache, |p| Ok(vec![info(p, n)])).unwrap();
    }
    cache.save(&cache_file).unwrap();

    // Next start: listed from the file without touching any plug-in.
    let mut reloaded = Vst3ScanCache::load(&cache_file);
    let mut names: Vec<String> = reloaded.plugins().into_iter().map(|p| p.name).collect();
    names.sort();
    assert_eq!(names, ["Alpha", "Beta"]);

    // Unchanged binary: the sidecar is never called.
    let (found, source) = scan_one_cached(&a, &mut reloaded, |_| panic!("unchanged plug-in must not be rescanned")).unwrap();
    assert_eq!((found[0].name.as_str(), source), ("Alpha", SingleScanSource::Cache));

    // Alpha's binary changes (NTFS mtime: wait past its resolution); Beta stays cached.
    std::thread::sleep(std::time::Duration::from_millis(40));
    fs::write(&a_inner, b"alpha-2-updated").unwrap();
    let mut rescans = Vec::new();
    let (found, source) = scan_one_cached(&a, &mut reloaded, |p| {
        rescans.push(p.to_path_buf());
        Ok(vec![info(p, "Alpha 2")])
    })
    .unwrap();
    assert_eq!((found[0].name.as_str(), source), ("Alpha 2", SingleScanSource::Sidecar));
    assert_eq!(rescans, vec![a.clone()]);
    let (_, source) = scan_one_cached(&b, &mut reloaded, |_| panic!("Beta did not change")).unwrap();
    assert_eq!(source, SingleScanSource::Cache);
    assert_eq!(reloaded.entries.len(), 2, "the changed entry is replaced, not duplicated");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn picked_inner_binary_maps_to_its_bundle_and_shares_the_cache_entry() {
    let root = make_temp_dir("pick-inner");
    let (bundle, inner) = bare_bundle(&root, "Kontakt Test", b"big-sampler");
    assert_eq!(normalize_picked_vst3(&inner), bundle);
    assert_eq!(normalize_picked_vst3(&bundle), bundle);
    let single_file = root.join("Single.vst3");
    fs::write(&single_file, b"single").unwrap();
    assert_eq!(normalize_picked_vst3(&single_file), single_file);

    let mut cache = Vst3ScanCache::default();
    scan_one_cached(&bundle, &mut cache, |p| Ok(vec![info(p, "Kontakt Test")])).unwrap();
    // The same binary reached through the inner file is a cache hit, not a second entry.
    let (_, source) = scan_one_cached(&inner, &mut cache, |_| panic!("same binary")).unwrap();
    assert_eq!(source, SingleScanSource::Cache);
    assert_eq!(cache.entries.len(), 1);
    let _ = fs::remove_dir_all(&root);
}

/// The helper writes nothing, but it has the output of the scanner open for five seconds.
#[cfg(windows)]
#[test]
fn a_helper_that_outlives_the_scanner_does_not_hold_up_the_scan() {
    use std::time::{Duration, Instant};
    let scratch = dawsu_test_support::Scratch::new("scan-helper");
    let scan = |name: &str, then: &str, limit: Duration| {
        let script = scratch.path(name);
        fs::write(&script, format!("@echo off\r\nstart \"\" /b cmd /c \"ping -n 6 127.0.0.1 >nul\"\r\n{then}\r\n")).unwrap();
        let start = Instant::now();
        (scan_plugin_with_timeout(&script, Path::new("Synth.vst3"), limit), start.elapsed())
    };
    let (hung, hung_for) = scan("hangs.cmd", "ping -n 6 127.0.0.1 >nul", Duration::from_secs(1));
    let class = "echo CLASS\t0123456789ABCDEF0123456789ABCDEF\tSynth\tAcme\tInstrument^|Synth";
    let (done, done_for) = scan("ends.cmd", class, Duration::from_secs(10));

    assert!(matches!(&hung, Err(ScanError::HostReported(why)) if why.contains("timed out")), "{hung:?}");
    let names: Vec<String> = done.unwrap().into_iter().map(|plugin| plugin.name).collect();
    assert_eq!(names, ["Synth"]);
    // The helper lives for five seconds, so the bound leaves room for a busy computer.
    let bound = Duration::from_millis(3500);
    assert!(hung_for < bound && done_for < bound, "the scan that hangs took {hung_for:?}, the one that ends {done_for:?}");
}
