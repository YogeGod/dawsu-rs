use super::rules::{GuideObject, ObjectTimeIndex, apply_base_rules, capture_moments, extract_guide_objects};
use super::{BaseMoment, DEFAULT_LENIENCY_MS, DiffProjectionTab, SharedBaseLayer, SharedBaseStatus, clamp_leniency, diff_key, diff_label};
use crate::desktop_services::is_hs_version_name;
use crate::{Application, Document};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::SystemTime;

pub(crate) const MAX_SIBLING_OSU_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct SiblingCacheEntry {
    pub path: PathBuf,
    pub file_len: u64,
    pub modified: Option<SystemTime>,
    pub version: String,
    pub index: ObjectTimeIndex,
    pub guide_objects: Arc<[GuideObject]>,
    pub is_hs: bool,
    /// When the last object ends, for the upload limit. 0 without objects.
    pub last_object_ms: f64,
}

#[derive(Debug, Default)]
pub(crate) struct SiblingObjectCache {
    pub mapset_root: Option<PathBuf>,
    pub entries: BTreeMap<PathBuf, SiblingCacheEntry>,
    pub skipped_large_paths: BTreeSet<PathBuf>,
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    let da = dawsu_foundation::display_path(a);
    let db = dawsu_foundation::display_path(b);
    if cfg!(windows) { da.eq_ignore_ascii_case(&db) } else { da == db }
}

impl SiblingObjectCache {
    pub(crate) fn reset_for(&mut self, mapset_root: PathBuf) {
        if self.mapset_root.as_ref().is_none_or(|prev| !same_path(prev, &mapset_root)) {
            self.mapset_root = Some(mapset_root);
            self.entries.clear();
            self.skipped_large_paths.clear();
        }
    }

    pub(crate) fn clear(&mut self) {
        self.mapset_root = None;
        self.entries.clear();
        self.skipped_large_paths.clear();
    }

    pub(crate) fn get(&self, path: &Path) -> Option<&SiblingCacheEntry> {
        if let Some(entry) = self.entries.get(path) {
            return Some(entry);
        }
        self.entries.iter().find(|(k, _)| same_path(k, path)).map(|(_, v)| v)
    }

    pub(crate) fn is_skipped_large(&self, path: &Path) -> bool {
        self.skipped_large_paths.contains(path) || self.skipped_large_paths.iter().any(|k| same_path(k, path))
    }

    pub(crate) fn invalidate_paths(&mut self, paths: &[PathBuf]) {
        for path in paths {
            self.entries.remove(path);
            self.skipped_large_paths.remove(path);
            let matching: Vec<PathBuf> = self.entries.keys().filter(|k| same_path(k, path)).cloned().collect();
            for k in matching {
                self.entries.remove(&k);
            }
            let matching_large: Vec<PathBuf> = self.skipped_large_paths.iter().filter(|k| same_path(k, path)).cloned().collect();
            for k in matching_large {
                self.skipped_large_paths.remove(&k);
            }
        }
    }
}

pub(crate) struct SharedBaseScanOutcome {
    doc_generation: u64,
    mapset_root: PathBuf,
    discovered_difficulties: Vec<PathBuf>,
    discovered_hs_difficulties: Vec<PathBuf>,
    reused_paths: Vec<PathBuf>,
    updated_entries: Vec<SiblingCacheEntry>,
    skipped_large_paths: Vec<PathBuf>,
}

pub(crate) struct SharedBaseScanJobs {
    rx: Option<mpsc::Receiver<SharedBaseScanOutcome>>,
    pending_generation: u64,
    rerun_pending: bool,
    modal_open: bool,
    pub(super) desired_leniency_ms: f64,
    last_doc_gen: u64,
    last_siblings_revision: u64,
    last_layer_revision: u64,
    last_history_version: u64,
    last_leniency_bits: u64,
    pub(crate) sibling_cache: SiblingObjectCache,
    pub(super) cached_status: Option<SharedBaseStatus>,
}

impl Default for SharedBaseScanJobs {
    fn default() -> Self {
        Self {
            rx: None,
            pending_generation: 0,
            rerun_pending: false,
            modal_open: false,
            desired_leniency_ms: DEFAULT_LENIENCY_MS,
            last_doc_gen: 0,
            last_siblings_revision: 0,
            last_layer_revision: 0,
            last_history_version: 0,
            last_leniency_bits: DEFAULT_LENIENCY_MS.to_bits(),
            sibling_cache: SiblingObjectCache::default(),
            cached_status: None,
        }
    }
}

impl SharedBaseScanJobs {
    pub(crate) fn is_active(&self) -> bool {
        self.rx.is_some()
    }

    pub(crate) fn clear(&mut self) {
        self.rx = None;
        self.pending_generation = 0;
        self.rerun_pending = false;
        self.last_doc_gen = 0;
        self.last_siblings_revision = 0;
        self.last_layer_revision = 0;
        self.last_history_version = 0;
        self.sibling_cache.clear();
        self.cached_status = None;
    }
}

pub(super) fn project_counts_for_index(index: &ObjectTimeIndex, base_moments: &[BaseMoment], leniency_ms: f64) -> (usize, usize, usize) {
    let mut matched_objects: BTreeSet<usize> = BTreeSet::new();
    let mut orphaned = 0usize;
    for bm in base_moments {
        if let Some((mid, _)) = index.find_nearest(bm.time_ms, leniency_ms) {
            matched_objects.insert(mid.0);
        } else {
            orphaned += 1;
        }
    }
    let total_objects = index.len();
    let matched = matched_objects.len();
    let empty = total_objects.saturating_sub(matched);
    (matched, empty, orphaned)
}

pub(super) fn build_status(document: &Document, layer: Option<&SharedBaseLayer>) -> SharedBaseStatus {
    let Some(layer) = layer else {
        return SharedBaseStatus::default();
    };
    let key = diff_key(document);
    let overrides = layer.overrides_by_diff.get(&key);
    let current_diff_overrides = overrides.map_or(0, BTreeSet::len);
    let index = ObjectTimeIndex::from_hitsounds(document.composer.hitsounds());
    let mut current_diff_inherited = 0usize;
    for moment in &layer.moments {
        if let Some((_, matched_ms)) = index.find_nearest(moment.time_ms, DEFAULT_LENIENCY_MS) {
            let is_overridden = overrides.is_some_and(|set| set.contains(&matched_ms) || set.contains(&moment.time_ms));
            if !is_overridden {
                current_diff_inherited += 1;
            }
        }
    }
    SharedBaseStatus {
        enabled: layer.enabled,
        has_base: !layer.moments.is_empty(),
        source_difficulty: layer.source_difficulty.clone(),
        base_moment_count: layer.moments.len(),
        current_diff_overrides,
        current_diff_inherited,
    }
}

fn fallback_version_label(diff_path: &Path, file_name: &str) -> String {
    let stem = diff_path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if let (Some(a), Some(b)) = (stem.rfind('['), stem.rfind(']'))
        && b > a
    {
        return stem[a + 1..b].to_string();
    }
    file_name.to_string()
}

pub(super) fn compute_diff_projections(
    document: &Document,
    layer: &SharedBaseLayer,
    sibling_cache: &SiblingObjectCache,
    leniency_ms: f64,
) -> Vec<DiffProjectionTab> {
    let leniency = clamp_leniency(leniency_ms);
    let active_moments: Vec<BaseMoment> = if !layer.moments.is_empty() { layer.moments.clone() } else { capture_moments(document.composer.hitsounds()) };
    let active_canon = document.path.canonicalize().unwrap_or_else(|_| document.path.clone());
    let active_index = ObjectTimeIndex::from_hitsounds(document.composer.hitsounds());

    let mut tabs = Vec::with_capacity(document.difficulties.len());
    for diff_path in &document.difficulties {
        let canon = diff_path.canonicalize().unwrap_or_else(|_| diff_path.clone());
        let is_active = if cfg!(windows) { canon.to_string_lossy().eq_ignore_ascii_case(&active_canon.to_string_lossy()) } else { canon == active_canon };
        let file_name = diff_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| diff_path.display().to_string());
        let lower_key = file_name.to_ascii_lowercase();
        let rules = layer.rules_by_diff.get(&lower_key).or_else(|| layer.rules_by_diff.get(&file_name)).map(Vec::as_slice).unwrap_or(&[]);
        let effective = apply_base_rules(&active_moments, rules);
        let has_volume_envelope =
            layer.volume_envelopes_by_diff.get(&lower_key).or_else(|| layer.volume_envelopes_by_diff.get(&file_name)).is_some_and(|e| !e.is_empty());

        let (version, matched, empty, orphaned, loading) = if is_active {
            let (m, e, o) = project_counts_for_index(&active_index, &effective, leniency);
            (diff_label(document), m, e, o, false)
        } else if let Some(entry) = sibling_cache.get(diff_path) {
            let (m, e, o) = project_counts_for_index(&entry.index, &effective, leniency);
            (entry.version.clone(), m, e, o, false)
        } else if sibling_cache.is_skipped_large(diff_path) {
            (fallback_version_label(diff_path, &file_name), 0, 0, 0, false)
        } else {
            (fallback_version_label(diff_path, &file_name), 0, 0, 0, true)
        };

        tabs.push(DiffProjectionTab {
            file: file_name,
            path: diff_path.to_string_lossy().into_owned(),
            version,
            matched,
            empty,
            orphaned,
            rule_count: rules.len(),
            is_active,
            has_volume_envelope,
            loading,
        });
    }
    tabs
}

#[allow(clippy::disallowed_methods)]
fn scan_siblings_worker(
    doc_generation: u64,
    mapset_root: PathBuf,
    active_path: PathBuf,
    existing_stamps: BTreeMap<PathBuf, (u64, Option<SystemTime>)>,
) -> SharedBaseScanOutcome {
    let mut discovered_difficulties = Vec::new();
    let Ok(entries) = fs::read_dir(&mapset_root) else {
        return SharedBaseScanOutcome {
            doc_generation,
            mapset_root,
            discovered_difficulties,
            discovered_hs_difficulties: Vec::new(),
            reused_paths: Vec::new(),
            updated_entries: Vec::new(),
            skipped_large_paths: Vec::new(),
        };
    };
    let folder_files = dawsu_osu_format::list_folder(&mapset_root).unwrap_or_default();
    let active_canon = active_path.canonicalize().unwrap_or_else(|_| active_path.clone());

    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")) {
            discovered_difficulties.push(path);
        }
    }
    discovered_difficulties.sort();

    let mut reused_paths = Vec::new();
    let mut updated_entries = Vec::new();
    let mut skipped_large_paths = Vec::new();

    for path in &discovered_difficulties {
        let canon = path.canonicalize().unwrap_or_else(|_| path.clone());
        let is_active = if cfg!(windows) { canon.to_string_lossy().eq_ignore_ascii_case(&active_canon.to_string_lossy()) } else { canon == active_canon };
        if is_active {
            continue;
        }
        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        let file_len = meta.len();
        let modified = meta.modified().ok();
        if file_len > MAX_SIBLING_OSU_BYTES {
            skipped_large_paths.push(path.clone());
            continue;
        }
        if existing_stamps.get(path).is_some_and(|&(len, prev_mod)| len == file_len && prev_mod == modified) {
            reused_paths.push(path.clone());
            continue;
        }
        let Ok(bytes) = fs::read(path) else {
            continue;
        };
        if bytes.len() as u64 > MAX_SIBLING_OSU_BYTES {
            skipped_large_paths.push(path.clone());
            continue;
        }
        let parsed = dawsu_osu_format::OsuFile::read(bytes).file;
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
        let version = parsed.value("Metadata", "Version").filter(|v| !v.trim().is_empty()).unwrap_or(file_name);
        let hit_count = parsed.hit_objects().len();
        let is_hs = is_hs_version_name(&version, hit_count > 0);
        let (index, guide_objects) = match dawsu_hitsounding::decompile(&parsed, &folder_files, &|| false, &mut |_, _| {}) {
            dawsu_hitsounding::Decompiled::Done(h) => (ObjectTimeIndex::from_hitsounds(&h), extract_guide_objects(&h)),
            _ => (ObjectTimeIndex::default(), Arc::from([])),
        };
        // Only osu!standard has an index. In the other modes a slider counts from its start.
        let last_object_ms =
            index.last_ms().unwrap_or_else(|| parsed.hit_objects().iter().map(|o| o.spinner_end().or(o.hold_end()).unwrap_or(o.time())).fold(0.0, f64::max));
        updated_entries.push(SiblingCacheEntry { path: path.clone(), file_len, modified, version, index, guide_objects, is_hs, last_object_ms });
    }

    let discovered_hs_difficulties = discovered_difficulties.iter().filter(|p| crate::desktop_services::is_osu_hs_diff(p)).cloned().collect();

    SharedBaseScanOutcome {
        doc_generation,
        mapset_root,
        discovered_difficulties,
        discovered_hs_difficulties,
        reused_paths,
        updated_entries,
        skipped_large_paths,
    }
}

impl Application {
    pub fn set_shared_base_modal_open(&mut self, open: bool) {
        if self.jobs.async_jobs.shared_base_scan.modal_open != open {
            self.jobs.async_jobs.shared_base_scan.modal_open = open;
            if open {
                let leniency = self.jobs.async_jobs.shared_base_scan.desired_leniency_ms;
                self.request_shared_base_scan(leniency);
            }
        }
    }

    pub fn is_shared_base_scanning(&self) -> bool {
        self.jobs.async_jobs.shared_base_scan.is_active()
    }

    pub fn request_shared_base_scan(&mut self, leniency_ms: f64) {
        let clamped = clamp_leniency(leniency_ms);
        self.jobs.async_jobs.shared_base_scan.desired_leniency_ms = clamped;
        self.recompute_scan_cache();
        if self.doc_session.document.is_none() {
            return;
        }
        if self.jobs.async_jobs.shared_base_scan.rx.is_some() {
            self.jobs.async_jobs.shared_base_scan.rerun_pending = true;
            return;
        }
        self.spawn_shared_base_scan_worker();
    }

    pub(super) fn recompute_scan_cache(&mut self) {
        let Some(document) = self.doc_session.document.as_ref() else {
            self.jobs.async_jobs.shared_base_scan.cached_status = None;
            return;
        };
        // Only the status is kept: the difficulty projections are computed where they are shown
        // (`shared_base_diff_projections`). Computing them here on every edit cost ~7 ms a time on
        // a 7,000-hit map and nothing read them (perf/hit-placement).
        let status = build_status(document, self.doc_session.base_layer.cache.cached_layer.as_ref());
        self.jobs.async_jobs.shared_base_scan.cached_status = Some(status);
    }

    fn spawn_shared_base_scan_worker(&mut self) {
        let Some(document) = self.doc_session.document.as_ref() else {
            return;
        };
        let Some(mapset_root) = document.path.parent().map(Path::to_path_buf) else {
            return;
        };
        let active_path = document.path.clone();
        let doc_gen = self.doc_session.document_generation;
        let siblings_rev = self.doc_session.osu_watch.siblings_revision();
        let layer_rev = self.doc_session.base_layer.cache.layer_revision;
        let history_ver = document.composer.history.version();
        let scan = &mut self.jobs.async_jobs.shared_base_scan;
        scan.last_doc_gen = doc_gen;
        scan.last_siblings_revision = siblings_rev;
        scan.last_layer_revision = layer_rev;
        scan.last_history_version = history_ver;
        scan.last_leniency_bits = scan.desired_leniency_ms.to_bits();
        scan.sibling_cache.reset_for(mapset_root.clone());
        let existing_stamps: BTreeMap<PathBuf, (u64, Option<SystemTime>)> =
            scan.sibling_cache.entries.iter().map(|(p, e)| (p.clone(), (e.file_len, e.modified))).collect();
        scan.pending_generation = doc_gen;
        scan.rerun_pending = false;
        let (send, recv) = mpsc::channel();
        scan.rx = Some(recv);
        std::thread::spawn(move || {
            let outcome = scan_siblings_worker(doc_gen, mapset_root, active_path, existing_stamps);
            let _ = send.send(outcome);
        });
    }

    pub(crate) fn poll_shared_base_scan(&mut self) {
        let Some(rx) = self.jobs.async_jobs.shared_base_scan.rx.as_ref() else {
            self.maybe_trigger_shared_base_scan();
            return;
        };
        match rx.try_recv() {
            Ok(outcome) => {
                self.jobs.async_jobs.shared_base_scan.rx = None;
                let current_root = self.doc_session.document.as_ref().and_then(|d| d.path.parent().map(Path::to_path_buf));
                if outcome.doc_generation == self.doc_session.document_generation && current_root.as_ref() == Some(&outcome.mapset_root) {
                    let scan = &mut self.jobs.async_jobs.shared_base_scan;
                    let keep_set: BTreeSet<PathBuf> = outcome.reused_paths.into_iter().collect();
                    scan.sibling_cache.entries.retain(|path, _| keep_set.contains(path));
                    for entry in outcome.updated_entries {
                        scan.sibling_cache.entries.insert(entry.path.clone(), entry);
                    }
                    scan.sibling_cache.skipped_large_paths = outcome.skipped_large_paths.into_iter().collect();
                    if let Some(doc) = self.doc_session.document.as_mut()
                        && !outcome.discovered_difficulties.is_empty()
                        && (doc.difficulties != outcome.discovered_difficulties || doc.hs_difficulties != outcome.discovered_hs_difficulties)
                    {
                        doc.set_difficulties(outcome.discovered_difficulties, outcome.discovered_hs_difficulties);
                    }
                    self.recompute_scan_cache();
                    self.bump_view_revision();
                }
                if self.jobs.async_jobs.shared_base_scan.rerun_pending && self.doc_session.document.is_some() {
                    self.spawn_shared_base_scan_worker();
                } else {
                    self.maybe_trigger_shared_base_scan();
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.jobs.async_jobs.shared_base_scan.rx = None;
                self.jobs.async_jobs.shared_base_scan.rerun_pending = false;
                self.bump_view_revision();
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn maybe_trigger_shared_base_scan(&mut self) {
        let Some(document) = self.doc_session.document.as_ref() else {
            if self.jobs.async_jobs.shared_base_scan.cached_status.is_some()
                || !self.jobs.async_jobs.shared_base_scan.sibling_cache.entries.is_empty()
                || !self.jobs.async_jobs.shared_base_scan.sibling_cache.skipped_large_paths.is_empty()
            {
                self.jobs.async_jobs.shared_base_scan.clear();
            }
            return;
        };
        let doc_gen = self.doc_session.document_generation;
        let siblings_rev = self.doc_session.osu_watch.siblings_revision();
        let layer_rev = self.doc_session.base_layer.cache.layer_revision;
        let history_ver = document.composer.history.version();
        let leniency_bits = self.jobs.async_jobs.shared_base_scan.desired_leniency_ms.to_bits();
        let scan = &self.jobs.async_jobs.shared_base_scan;
        let folder_changed = doc_gen != scan.last_doc_gen || siblings_rev != scan.last_siblings_revision;
        let view_changed =
            folder_changed || layer_rev != scan.last_layer_revision || history_ver != scan.last_history_version || leniency_bits != scan.last_leniency_bits;

        if !view_changed {
            return;
        }
        let scan = &mut self.jobs.async_jobs.shared_base_scan;
        scan.last_doc_gen = doc_gen;
        scan.last_siblings_revision = siblings_rev;
        scan.last_layer_revision = layer_rev;
        scan.last_history_version = history_ver;
        scan.last_leniency_bits = leniency_bits;
        self.recompute_scan_cache();

        if folder_changed {
            self.spawn_shared_base_scan_worker();
        }
    }
}
