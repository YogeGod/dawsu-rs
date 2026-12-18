//! Pick one VST3 by hand: only that plug-in is scanned (cache, `moduleinfo.json`, or the
//! sidecar), on a worker, never the whole library. Also the persistent per-plug-in scan cache
//! (`vst3-scan-cache.json` next to `vst3-blacklist.json`) that lists known plug-ins at start.

use super::{Vst3Error, Vst3Manager, Vst3PluginInfo, Vst3ScanReport};
use crate::Application;
use dawsu_audio_instruments::scanner::{ScanError, SingleScanSource, Vst3ScanCache, normalize_picked_vst3, scan_one_cached, scan_plugin_with_timeout};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

/// The cache file, in the same folder as the blacklist.
pub(crate) const SCAN_CACHE_FILE: &str = "vst3-scan-cache.json";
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
    running: Option<(PathBuf, Vst3PickFor, mpsc::Receiver<PickMsg>)>,
    done: Option<Vst3PickDone>,
}

#[derive(Default)]
pub(crate) struct ScanCacheStore {
    cache: Arc<Mutex<Vst3ScanCache>>,
    path: Option<PathBuf>,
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

impl Vst3Manager {
    /// Reads the scan cache in `dir` and lists its plug-ins (no plug-in file is touched).
    pub(super) fn load_scan_cache(&mut self, dir: Option<&Path>) {
        let Some(dir) = dir else { return };
        let path = dir.join(SCAN_CACHE_FILE);
        let cache = Vst3ScanCache::load(&path);
        merge_plugins(&mut self.scanned_plugins, cache.plugins());
        self.scan_cache = ScanCacheStore { cache: Arc::new(Mutex::new(cache)), path: Some(path) };
    }

    /// A full scan's list, plus picked plug-ins outside the search folders (the scan could not
    /// reach them). The cache learns the scan's answers on a worker (it reads file times).
    pub(super) fn merge_full_scan(&mut self, report: &Vst3ScanReport) {
        let dirs = &self.search_dirs;
        // A plug-in the scan skipped or blocked (a slow first scan past its 10 s, say) keeps
        // the classes a hand pick read for it.
        let not_read = |path: &PathBuf| report.skipped.iter().chain(&report.blocked).any(|s| &s.path == path);
        let unreached = |path: &PathBuf| !report.discovered_paths.contains(path) && !dirs.iter().any(|d| path.starts_with(d));
        let mut list: Vec<Vst3PluginInfo> = self.scanned_plugins.iter().filter(|p| unreached(&p.path) || not_read(&p.path)).cloned().collect();
        merge_plugins(&mut list, report.plugins.clone());
        self.scanned_plugins = list;

        let Some(path) = self.scan_cache.path.clone() else { return };
        let mut by_path: BTreeMap<PathBuf, Vec<Vst3PluginInfo>> = BTreeMap::new();
        for plugin in &report.plugins {
            by_path.entry(plugin.path.clone()).or_default().push(plugin.clone());
        }
        if by_path.is_empty() {
            return;
        }
        let cache = Arc::clone(&self.scan_cache.cache);
        std::thread::spawn(move || {
            let mut cache = lock(&cache);
            for (plugin_path, plugins) in by_path {
                cache.insert(&plugin_path, plugins);
            }
            let _ = cache.save(&path);
        });
    }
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

impl Application {
    /// Reads one picked VST3 (a `.vst3` file, or a file inside a `.vst3` bundle) on a worker:
    /// only that plug-in is scanned, and an unchanged one comes from the cache. The library
    /// scan is not needed. A plug-in the folder scan blocked is tried again, since the user chose it.
    pub fn spawn_vst3_pick(&mut self, picked: &Path, for_: Vst3PickFor) -> Result<(), String> {
        // A finished read whose picker is no longer drawn must not block this one.
        self.drain_vst3_pick();
        if self.plugins.vst3.pick.running.is_some() {
            return Err("Wait for the VST3 being read to finish.".into());
        }
        let path = normalize_picked_vst3(picked);
        let host = self.plugins.vst3.host_executable();
        let cache = Arc::clone(&self.plugins.vst3.scan_cache.cache);
        let cache_path = self.plugins.vst3.scan_cache.path.clone();
        let (send, recv) = mpsc::channel();
        let worker_path = path.clone();
        std::thread::spawn(move || {
            let _ = send.send(scan_picked(&worker_path, host, &cache, cache_path.as_deref()));
        });
        self.plugins.vst3.pick.running = Some((path, for_, recv));
        self.bump_view_revision();
        Ok(())
    }

    /// The plug-in being read for `for_`, while its scan runs.
    pub fn vst3_pick_running(&self, for_: Vst3PickFor) -> Option<&Path> {
        self.plugins.vst3.pick.running.as_ref().filter(|(_, f, _)| *f == for_).map(|(p, _, _)| p.as_path())
    }

    /// Takes `for_`'s finished pick. Whoever polls first adds the plug-in to the list.
    pub fn poll_vst3_pick(&mut self, for_: Vst3PickFor) -> Option<Vst3PickDone> {
        self.drain_vst3_pick();
        if self.plugins.vst3.pick.done.as_ref().is_some_and(|d| d.for_ == for_) { self.plugins.vst3.pick.done.take() } else { None }
    }

    /// Moves a finished read into the answer slot and adds its plug-ins to the list.
    fn drain_vst3_pick(&mut self) {
        let finished = match self.plugins.vst3.pick.running.as_ref() {
            Some((_, _, recv)) => match recv.try_recv() {
                Ok(msg) => Some(msg),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err("The VST3 reader stopped unexpectedly.".into())),
            },
            None => None,
        };
        if let Some(result) = finished
            && let Some((path, owner, _)) = self.plugins.vst3.pick.running.take()
        {
            if let Ok(found) = &result {
                merge_plugins(&mut self.plugins.vst3.scanned_plugins, found.clone());
            }
            self.plugins.vst3.pick.done = Some(Vst3PickDone { path, for_: owner, result });
            self.bump_view_revision();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use std::fs;

    /// A bundle whose `moduleinfo.json` names one instrument, so no sidecar is needed.
    pub(crate) fn moduleinfo_bundle(root: &Path, name: &str) -> PathBuf {
        let bundle = root.join(format!("{name}.vst3"));
        fs::create_dir_all(bundle.join("Contents").join("Resources")).unwrap();
        #[cfg(target_os = "windows")]
        let inner = bundle.join("Contents").join("x86_64-win").join(format!("{name}.vst3"));
        #[cfg(target_os = "macos")]
        let inner = bundle.join("Contents").join("MacOS").join(name);
        #[cfg(all(unix, not(target_os = "macos")))]
        let inner = bundle.join("Contents").join("x86_64-linux").join(format!("{name}.so"));
        fs::create_dir_all(inner.parent().unwrap()).unwrap();
        fs::write(&inner, b"bin").unwrap();
        let info = serde_json::json!({
            "Factory Info": { "Vendor": "Test Audio" },
            "Classes": [{ "CID": "0123456789ABCDEF0123456789ABCDEF", "Category": "Audio Module Class", "Name": name, "Sub Categories": ["Instrument"] }]
        });
        fs::write(bundle.join("Contents").join("Resources").join("moduleinfo.json"), info.to_string()).unwrap();
        bundle
    }

    fn wait_pick(app: &mut Application, for_: Vst3PickFor) -> Vst3PickDone {
        for _ in 0..500 {
            if let Some(done) = app.poll_vst3_pick(for_) {
                return done;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("pick did not finish");
    }

    #[test]
    fn picking_one_plugin_lists_it_without_a_library_scan_and_caches_it_for_next_start() {
        let scratch = Scratch::new("vst3-single-pick");
        let plugins_dir = scratch.path("elsewhere");
        let bundle = moduleinfo_bundle(&plugins_dir, "Pick Synth");
        let data = scratch.path("data");
        let mut app = Application::headless_with_projects(data.clone());
        app.plugins.vst3 = Vst3Manager::with_search_dirs(vec![scratch.path("empty-library")])
            .with_host_executable(scratch.path("missing-host.exe"))
            .with_blacklist_path(data.join("vst3-blacklist.json"));
        assert!(app.plugins.vst3.scanned_plugins().is_empty());

        app.spawn_vst3_pick(&bundle, Vst3PickFor::DrumKit).unwrap();
        assert!(app.vst3_pick_running(Vst3PickFor::DrumKit).is_some());
        assert!(app.poll_vst3_pick(Vst3PickFor::KeysoundTrack(1)).is_none(), "another picker never takes it");
        let done = wait_pick(&mut app, Vst3PickFor::DrumKit);
        assert_eq!(done.first_instrument().unwrap().name, "Pick Synth");
        assert!(!app.has_active_background_jobs(), "no library scan started");
        assert_eq!(app.plugins.vst3.scanned_plugins().len(), 1);

        // Next start: listed at once from the cache file.
        let next = Vst3Manager::with_search_dirs(Vec::new()).with_blacklist_path(data.join("vst3-blacklist.json"));
        assert_eq!(next.scanned_plugins().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Pick Synth"]);
    }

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
        let mut blacklist = super::super::Vst3Blacklist::default();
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
}
