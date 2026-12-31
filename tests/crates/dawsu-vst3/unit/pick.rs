use super::*;
use dawsu_audio_instruments::scanner::Vst3Blacklist;
use dawsu_test_support::{Scratch, moduleinfo_bundle};

#[test]
fn a_full_scan_keeps_picked_plugins_outside_the_search_folders() {
    let scratch = Scratch::new("vst3-pick-survives-scan");
    let picked = moduleinfo_bundle(&scratch.path("elsewhere"), "Outside");
    let library = scratch.path("library");
    moduleinfo_bundle(&library, "Inside");
    let mut manager = Vst3Manager::with_search_dirs(vec![library]).with_host_executable(scratch.path("missing-host.exe"));
    manager.scanned_plugins.push(Vst3PluginInfo {
        path: picked,
        uid: "X".into(),
        name: "Outside".into(),
        vendor: String::new(),
        is_instrument: true,
        is_effect: false,
    });
    manager.scan_plugins().unwrap();
    let mut names: Vec<&str> = manager.scanned_plugins().iter().map(|p| p.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Inside", "Outside"]);
}

#[test]
fn a_full_scan_that_blocks_a_picked_plugin_in_the_library_keeps_it_listed() {
    let scratch = Scratch::new("vst3-pick-blocked-in-library");
    let library = scratch.path("library");
    let slow = moduleinfo_bundle(&library, "Slow Sampler");
    let blacklist_file = scratch.path("data").join("vst3-blacklist.json");
    let mut blacklist = Vst3Blacklist::default();
    blacklist.record_failure(&slow, "Plugin scan timed out after 10 seconds.".into());
    blacklist.save(&blacklist_file).unwrap();
    let mut manager = Vst3Manager::with_search_dirs(vec![library]).with_host_executable(scratch.path("missing-host.exe")).with_blacklist_path(&blacklist_file);
    manager.scanned_plugins.push(Vst3PluginInfo {
        path: slow.clone(),
        uid: "X".into(),
        name: "Slow Sampler".into(),
        vendor: String::new(),
        is_instrument: true,
        is_effect: false,
    });
    let report = manager.scan_plugins().unwrap();
    assert_eq!(report.blocked.len(), 1);
    assert_eq!(manager.scanned_plugins().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Slow Sampler"]);
}

#[test]
fn an_uninstalled_plugin_stays_away_after_a_restart() {
    let scratch = Scratch::new("vst3-uninstalled");
    let library = scratch.path("library");
    let stays = moduleinfo_bundle(&library, "Stays");
    let gone = moduleinfo_bundle(&library, "Gone");
    let start = || {
        Vst3Manager::with_search_dirs(vec![library.clone()])
            .with_host_executable(scratch.path("missing-host.exe"))
            .with_blacklist_path(scratch.path("data").join("vst3-blacklist.json"))
    };
    // The scan writes its file on a thread, which holds the cache until it is done.
    let listed_after_restart = |manager: &Vst3Manager| {
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while Arc::strong_count(&manager.scan_cache.cache) > 1 {
            assert!(std::time::Instant::now() < deadline, "the scan never finished its file");
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut names: Vec<String> = start().scanned_plugins().iter().map(|p| p.name.clone()).collect();
        names.sort_unstable();
        names
    };
    let mut manager = start();
    manager.scan_plugins().unwrap();
    assert_eq!(listed_after_restart(&manager), ["Gone", "Stays"]);

    std::fs::remove_dir_all(&gone).unwrap();
    manager.scan_plugins().unwrap();
    assert_eq!(listed_after_restart(&manager), ["Stays"]);

    // A library on a drive that is not there loses nothing.
    let away = scratch.path("away");
    std::fs::rename(&library, &away).unwrap();
    manager.scan_plugins().unwrap();
    assert_eq!(manager.scanned_plugins().len(), 1);
    std::fs::rename(&away, &library).unwrap();
    assert_eq!(listed_after_restart(&manager), ["Stays"]);

    // Nor do folders that are there but cannot be listed, the library itself or one in it.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let vendor = library.join("Vendor");
        let deep = moduleinfo_bundle(&vendor, "Deep");
        manager.scan_plugins().unwrap();
        for folder in [&library, &vendor] {
            let held = std::fs::File::options().read(true).share_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(folder).unwrap();
            assert!(folder.is_dir() && std::fs::read_dir(folder).is_err());
            manager.scan_plugins().unwrap();
            assert_eq!(manager.scanned_plugins().len(), 2, "{folder:?}");
            assert_eq!(listed_after_restart(&manager), ["Deep", "Stays"], "{folder:?}");
            drop(held);
        }
        std::fs::remove_dir_all(&deep).unwrap();
        manager.scan_plugins().unwrap();
        assert_eq!(listed_after_restart(&manager), ["Stays"]);
    }

    // The last one goes too, although the scan finds nothing at all.
    std::fs::remove_dir_all(&stays).unwrap();
    manager.scan_plugins().unwrap();
    assert!(manager.scanned_plugins().is_empty());
    assert!(listed_after_restart(&manager).is_empty());
}
