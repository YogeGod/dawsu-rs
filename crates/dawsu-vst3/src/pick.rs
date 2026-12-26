//! Pick one VST3 by hand: only that plug-in is scanned (cache, `moduleinfo.json`, or the
//! sidecar), on a worker, never the whole library. Also the persistent per-plug-in scan cache
//! (`vst3-scan-cache.json` next to `vst3-blacklist.json`) that lists known plug-ins at start.

use crate::manager::Vst3Manager;
use crate::types::{Vst3Error, Vst3ScanReport};
use dawsu_audio_instruments::scanner::{
    ScanError, SingleScanSource, Vst3PluginInfo, Vst3ScanCache, normalize_picked_vst3, scan_one_cached, scan_plugin_with_timeout,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

/// The cache file, in the same folder as the blacklist.
pub const SCAN_CACHE_FILE: &str = "vst3-scan-cache.json";
/// A picked plug-in may load slowly the first time (large sample players): the folder scan's
/// 10 seconds would fail it.
const PICK_SCAN_TIMEOUT: Duration = Duration::from_secs(120);

/// Which picker asked; only that picker takes the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vst3PickFor {
    DrumKit,
    KeysoundTrack(u64),
}

/// A finished pick: the plug-in's classes, or why it could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vst3PickDone {
    pub path: PathBuf,
    pub for_: Vst3PickFor,
    pub result: Result<Vec<Vst3PluginInfo>, String>,
}

impl Vst3PickDone {
    /// The first instrument class of the picked plug-in (a bundle can hold several classes).
    pub fn first_instrument(&self) -> Result<&Vst3PluginInfo, String> {
        let plugins = self.result.as_ref().map_err(Clone::clone)?;
        plugins.iter().find(|p| p.is_instrument).ok_or_else(|| "This VST3 has no instrument in it.".to_string())
    }
}

type PickMsg = Result<Vec<Vst3PluginInfo>, String>;

#[derive(Default)]
pub(crate) struct PickJob {
    pub(crate) running: Option<(PathBuf, Vst3PickFor, mpsc::Receiver<PickMsg>)>,
    pub(crate) done: Option<Vst3PickDone>,
}

#[derive(Default)]
pub(crate) struct ScanCacheStore {
    pub(crate) cache: Arc<Mutex<Vst3ScanCache>>,
    pub(crate) path: Option<PathBuf>,
}

fn lock(cache: &Mutex<Vst3ScanCache>) -> MutexGuard<'_, Vst3ScanCache> {
    cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Adds `found` to `list`, replacing classes of the same plug-in file.
fn merge_plugins(list: &mut Vec<Vst3PluginInfo>, found: Vec<Vst3PluginInfo>) {
    let paths: Vec<PathBuf> = found.iter().map(|p| p.path.clone()).collect();
    list.retain(|p| !paths.contains(&p.path));
    list.extend(found);
}

/// The worker: scans only `path`, and stores a fresh answer in the shared cache and its file.
fn scan_picked(path: &Path, host: Result<PathBuf, Vst3Error>, cache: &Mutex<Vst3ScanCache>, cache_path: Option<&Path>) -> PickMsg {
    // A copy, so a slow sidecar scan never holds the shared cache.
    let mut local = lock(cache).clone();
    let (found, source) = scan_one_cached(path, &mut local, |p| {
        let host = host.map_err(|e| ScanError::HostReported(e.to_string()))?;
        scan_plugin_with_timeout(&host, p, PICK_SCAN_TIMEOUT)
    })
    .map_err(|e| e.to_string())?;
    if source != SingleScanSource::Cache {
        let mut shared = lock(cache);
        shared.insert(path, found.clone());
        if let Some(cache_path) = cache_path {
            let _ = shared.save(cache_path);
        }
    }
    Ok(found)
}

impl Vst3Manager {
    /// Reads the scan cache in `dir` and lists its plug-ins (no plug-in file is touched).
    pub(crate) fn load_scan_cache(&mut self, dir: Option<&Path>) {
        let Some(dir) = dir else { return };
        let path = dir.join(SCAN_CACHE_FILE);
        let cache = Vst3ScanCache::load(&path);
        merge_plugins(&mut self.scanned_plugins, cache.plugins());
        self.scan_cache = ScanCacheStore { cache: Arc::new(Mutex::new(cache)), path: Some(path) };
    }

    /// A full scan's list, plus the plug-ins it could not reach: outside the search folders, in one
    /// that is not there (an unplugged drive), or in a folder that cannot be listed. The cache learns
    /// the scan's answers on a worker (it reads file times) and forgets the plug-ins that are gone.
    pub(crate) fn merge_full_scan(&mut self, report: &Vst3ScanReport) {
        let there: Vec<PathBuf> = self.search_dirs.iter().filter(|dir| dir.is_dir()).cloned().collect();
        let gone = move |path: &Path| there.iter().any(|dir| path.starts_with(dir)) && matches!(path.try_exists(), Ok(false));
        // A plug-in the scan skipped or blocked (a slow first scan past its 10 s, say) keeps
        // the classes a hand pick read for it.
        let not_read = |path: &PathBuf| report.skipped.iter().chain(&report.blocked).any(|s| &s.path == path);
        let unreached = |path: &PathBuf| !report.discovered_paths.contains(path) && !gone(path);
        let mut list: Vec<Vst3PluginInfo> = self.scanned_plugins.iter().filter(|p| unreached(&p.path) || not_read(&p.path)).cloned().collect();
        merge_plugins(&mut list, report.plugins.clone());
        self.scanned_plugins = list;

        let Some(path) = self.scan_cache.path.clone() else { return };
        let mut by_path: BTreeMap<PathBuf, Vec<Vst3PluginInfo>> = BTreeMap::new();
        for plugin in &report.plugins {
            by_path.entry(plugin.path.clone()).or_default().push(plugin.clone());
        }
        // Skipped and blocked plug-ins were found too, so they stay.
        let found = report.discovered_paths.clone();
        let cache = Arc::clone(&self.scan_cache.cache);
        std::thread::spawn(move || {
            let mut cache = lock(&cache);
            let removed = cache.retain(|path| found.iter().any(|f| f == path) || !gone(path));
            if !removed && by_path.is_empty() {
                return;
            }
            for (plugin_path, plugins) in by_path {
                cache.insert(&plugin_path, plugins);
            }
            let _ = cache.save(&path);
        });
    }

    /// Moves a finished read into the answer slot and adds its plug-ins to the list.
    /// Returns `true` if a running pick transitioned to done.
    pub fn drain_pick(&mut self) -> bool {
        let finished = match self.pick.running.as_ref() {
            Some((_, _, recv)) => match recv.try_recv() {
                Ok(msg) => Some(msg),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err("The VST3 reader stopped unexpectedly.".into())),
            },
            None => None,
        };
        if let Some(result) = finished
            && let Some((path, owner, _)) = self.pick.running.take()
        {
            if let Ok(found) = &result {
                merge_plugins(&mut self.scanned_plugins, found.clone());
            }
            self.pick.done = Some(Vst3PickDone { path, for_: owner, result });
            return true;
        }
        false
    }

    /// Reads one picked VST3 (a `.vst3` file, or a file inside a `.vst3` bundle) on a worker:
    /// only that plug-in is scanned, and an unchanged one comes from the cache.
    pub fn spawn_pick(&mut self, picked: &Path, for_: Vst3PickFor) -> Result<(), String> {
        // A finished read whose picker is no longer drawn must not block this one.
        self.drain_pick();
        if self.pick.running.is_some() {
            return Err("Wait for the VST3 being read to finish.".into());
        }
        // This picker asks for another one now.
        self.pick.done.take_if(|done| done.for_ == for_);
        let path = normalize_picked_vst3(picked);
        let host = self.host_executable();
        let cache = Arc::clone(&self.scan_cache.cache);
        let cache_path = self.scan_cache.path.clone();
        let (send, recv) = mpsc::channel();
        let worker_path = path.clone();
        std::thread::spawn(move || {
            let _ = send.send(scan_picked(&worker_path, host, &cache, cache_path.as_deref()));
        });
        self.pick.running = Some((path, for_, recv));
        Ok(())
    }

    /// The plug-in being read for `for_`, while its scan runs.
    pub fn pick_running(&self, for_: Vst3PickFor) -> Option<&Path> {
        self.pick.running.as_ref().filter(|(_, f, _)| *f == for_).map(|(p, _, _)| p.as_path())
    }

    /// Takes `for_`'s finished pick. Whoever polls first adds the plug-in to the list.
    pub fn poll_pick(&mut self, for_: Vst3PickFor) -> Option<Vst3PickDone> {
        self.drain_pick();
        if self.pick.done.as_ref().is_some_and(|d| d.for_ == for_) { self.pick.done.take() } else { None }
    }
}

#[cfg(test)]
mod tests {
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
        let mut manager =
            Vst3Manager::with_search_dirs(vec![library]).with_host_executable(scratch.path("missing-host.exe")).with_blacklist_path(&blacklist_file);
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
}
