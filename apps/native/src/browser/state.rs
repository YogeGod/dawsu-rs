//! The browser's shared data for both views (docked tab and pop-out window): the place's scan,
//! the entries with their facets and folder tree, the query result, favorites and tags. Each piece
//! is cached and rebuilt only when what it depends on changes. The facets, folder tree and query
//! are rebuilt on worker threads (review M4): the list keeps the last result until the new one is in.

use super::Browser;
use dawsu_application::browser_query::{BrowserFilters, BrowserResult, FileTags, query_browser};
use dawsu_application::desktop_services::SampleFingerprintCache;
use dawsu_application::desktop_services::attack::{AttackCache, AttackQuery, AttackReport, CancelAttack};
use dawsu_application::media_facets::{FacetIndex, build_facets};
use dawsu_application::media_pool::{AudioCodec, MediaLocation, MediaPoolCache, MediaPoolIndex, MediaSampleEntry, resolve_location_root};
use dawsu_application::media_pool_query::{DateFilter, MediaQuery, SortColumn, SortDirection};
use dawsu_application::media_pool_wave::{FolderNode, ThumbCache, folder_tree_with, normalize_root_key};
use dawsu_application::sample_fingerprint::SampleFingerprintIndex;
use dawsu_application::sample_tags::SampleTagStore;
use dawsu_application::{Application, view::SceneSnapshot};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::LaneSource;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub(crate) enum CachedEntries {
    Index(Arc<MediaPoolIndex>),
    Owned(Arc<Vec<MediaSampleEntry>>),
}

fn kit_order(result: &mut BrowserResult, query: &MediaQuery, kit_only: bool) {
    if kit_only && query.sort_column == SortColumn::Name && query.similar_to.is_none() {
        result.rows.sort_unstable_by_key(|row| row.entry_index);
        if query.sort_direction == SortDirection::Desc {
            result.rows.reverse();
        }
    }
}

impl CachedEntries {
    pub(crate) fn as_slice(&self) -> &[MediaSampleEntry] {
        match self {
            Self::Index(idx) => idx.entries(),
            Self::Owned(entries) => entries.as_slice(),
        }
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct SourceKey {
    kit_only: bool,
    unused_only: bool,
    drums: bool,
    location: MediaLocation,
    active_root: Option<PathBuf>,
    index_ptr: usize,
    mapset_token: Option<dawsu_application::ViewStateToken>,
    /// Mapset location: the open difficulty (path and generation).
    document: Option<(PathBuf, u64)>,
}

impl SourceKey {
    fn lists_folders(&self) -> bool {
        !self.kit_only && !self.unused_only
    }

    /// Whether both list the same place the same way. A rescan or an edit of the map is no other
    /// place: its rows stay usable while the new ones are built.
    fn same_place(&self, other: &Self) -> bool {
        let place = |k: &Self| (k.kit_only, k.unused_only, k.drums);
        place(self) == place(other) && self.location == other.location && self.active_root == other.active_root && self.document == other.document
    }
}

/// The folders the scan found, when the tree shows the place's real folders.
fn listed(disk: Option<&Arc<MediaPoolIndex>>) -> &[String] {
    disk.map_or(&[], |index| index.folders())
}

/// The place's entries with their facets and folder tree.
pub(crate) struct SourceCache {
    /// Keeps the scan alive: `SourceKey` tells two scans apart by their address.
    _disk: Option<Arc<MediaPoolIndex>>,
    pub(crate) kit_only: bool,
    pub(crate) names: HashMap<String, String>,
    searchable: CachedEntries,
    key: SourceKey,
    pub(crate) entries: CachedEntries,
    pub(crate) lane_rows: HashMap<String, usize>,
    /// The lane behind each of `lane_rows`: its row can change before the next rebuild.
    lane_ids: HashMap<String, SampleIdentity>,
    /// The lane each file is on, as the list shows it.
    pub(crate) lane_names: HashMap<String, String>,
    pub(crate) facets: Arc<FacetIndex>,
    pub(crate) tree: Arc<FolderNode>,
    pub(crate) truncated: bool,
}

#[derive(Clone, PartialEq)]
struct QueryKey {
    attack: Option<AttackQuery>,
    source_gen: u64,
    fp_ptr: usize,
    query: MediaQuery,
    name_order: bool,
    filters: BrowserFilters,
    tags_rev: u64,
    date_bucket: i64,
}

impl QueryKey {
    /// A deliberate click back to ascending Name overrides relevance, including on a rescan.
    /// Keep the ordering work on the same worker as the search.
    fn search(
        &self,
        entries: &[MediaSampleEntry],
        facets: &FacetIndex,
        tags: &HashMap<String, FileTags>,
        fp: Option<&SampleFingerprintIndex>,
        now_ms: i128,
    ) -> BrowserResult {
        let mut result = query_browser(entries, facets, &self.query, &self.filters, tags, fp, now_ms);
        if self.name_order && self.query.similar_to.is_none() && !self.query.search.trim().is_empty() {
            result
                .rows
                .sort_by(|a, b| dawsu_application::media_pool_query::compare_media_entries(&self.query, &entries[a.entry_index], &entries[b.entry_index]));
        }
        result
    }
}

pub(crate) struct QueryCache {
    pub(crate) attack: Option<AttackReport>,
    key: QueryKey,
    _fp_hold: Option<Arc<SampleFingerprintIndex>>,
    pub(crate) result: BrowserResult,
    pub(crate) tags: Arc<HashMap<String, FileTags>>,
}

/// A rescan's facets and folder tree, being built on a worker.
/// The same worker also runs the query over the new entries, so the new source and its rows land
/// together: shown rows always index the shown entries.
pub(crate) struct SourceJob {
    disk: Option<Arc<MediaPoolIndex>>,
    names: HashMap<String, String>,
    searchable: CachedEntries,
    key: SourceKey,
    entries: CachedEntries,
    lane_rows: HashMap<String, usize>,
    lane_ids: HashMap<String, SampleIdentity>,
    lane_names: HashMap<String, String>,
    truncated: bool,
    /// The query the worker ran, as a key without its source generation (set when it lands).
    query_key: QueryKey,
    fp: Option<Arc<SampleFingerprintIndex>>,
    tags: Arc<HashMap<String, FileTags>>,
    rx: mpsc::Receiver<(FacetIndex, FolderNode, BrowserResult)>,
}

/// A query being run on a worker.
pub(crate) struct QueryJob {
    key: QueryKey,
    fp: Option<Arc<SampleFingerprintIndex>>,
    tags: Arc<HashMap<String, FileTags>>,
    cancel: Option<CancelAttack>,
    rx: mpsc::Receiver<(BrowserResult, Option<AttackReport>)>,
}

/// The browser's worker jobs: at most one of each; a newer request replaces an older one.
#[derive(Default)]
pub(crate) struct Jobs {
    source: Option<SourceJob>,
    query: Option<QueryJob>,
    /// Headless tests wait for each job so their frames stay step-for-step; this one lets a test
    /// see the real, non-blocking behaviour.
    #[cfg(test)]
    pub(crate) no_wait: bool,
}

impl Jobs {
    /// Forgets the running jobs (another place): their answers are never used.
    pub(crate) fn drop_all(&mut self) {
        self.source = None;
        self.query = None;
    }

    pub(crate) fn busy(&self) -> bool {
        self.source.is_some() || self.query.is_some()
    }

    fn wait(&self) -> bool {
        #[cfg(test)]
        return !self.no_wait;
        #[cfg(not(test))]
        false
    }
}

fn spawn_job<T: Send + 'static>(name: &str, work: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
    let (tx, rx) = mpsc::channel();
    // A thread that cannot start drops `tx`; `answer` then reports it and the caller works inline.
    let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
        let _ = tx.send(work());
    });
    rx
}

/// A job's answer: `None` while it runs, `Some(None)` when the worker stopped without one.
fn answer<T>(rx: &mpsc::Receiver<T>, wait: bool) -> Option<Option<T>> {
    let got = if wait { rx.recv().map_err(|_| mpsc::TryRecvError::Disconnected) } else { rx.try_recv() };
    match got {
        Ok(v) => Some(Some(v)),
        Err(mpsc::TryRecvError::Empty) => None,
        Err(mpsc::TryRecvError::Disconnected) => Some(None),
    }
}

/// The services the browser keeps (created on first use under the app's data folder, so headless
/// tests stay in their scratch folders).
#[derive(Default)]
pub(crate) struct Services {
    attack: AttackCache,
    pub(crate) pool: Option<MediaPoolCache>,
    pub(crate) fingerprints: Option<SampleFingerprintCache>,
    pub(crate) thumbs: Option<ThumbCache>,
    pub(crate) tags: Option<SampleTagStore>,
    root_key: Option<(PathBuf, String)>,
}

/// What a frame needs to know about the place.
#[derive(Default)]
pub(crate) struct Place {
    pub(crate) root: Option<PathBuf>,
    pub(crate) root_key: String,
    pub(crate) scanning: bool,
    pub(crate) scanned_count: usize,
    pub(crate) error: Option<String>,
    pub(crate) fp_scanning: bool,
}

impl Services {
    pub(crate) fn pool(&mut self, data_root: &Path) -> MediaPoolCache {
        self.pool.get_or_insert_with(|| MediaPoolCache::new(data_root.join("media-pool"))).clone()
    }

    pub(crate) fn fingerprints(&mut self, data_root: &Path) -> SampleFingerprintCache {
        self.fingerprints.get_or_insert_with(|| SampleFingerprintCache::new(data_root.join("sample-fingerprints"))).clone()
    }

    pub(crate) fn thumbs(&mut self, data_root: &Path) -> ThumbCache {
        self.thumbs.get_or_insert_with(|| ThumbCache::new(data_root.join("media-pool"))).clone()
    }

    pub(crate) fn tags(&mut self, data_root: &Path) -> SampleTagStore {
        let store = self.tags.get_or_insert_with(|| SampleTagStore::new(data_root)).clone();
        store.ensure_loaded();
        store
    }

    fn root_key(&mut self, root: &Path) -> String {
        if let Some((path, key)) = &self.root_key
            && path == root
        {
            return key.clone();
        }
        let key = normalize_root_key(root);
        self.root_key = Some((root.to_path_buf(), key.clone()));
        key
    }
}

/// Whether the rows on show answer the current search, filters and place. Until they do, no click,
/// key or button may act on them: a worker is still building the rows the mapper asked for.
pub(crate) fn rows_current(app: &Application, state: &Browser) -> bool {
    let (Some(source), Some(cache), Some(wanted)) = (&state.source, &state.query_cache, &state.wanted) else { return false };
    cache.key.source_gen == state.source_gen
        && cache.key.query == state.query
        && cache.key.attack == state.attack
        && (state.attack.is_none() || (source.key == *wanted && state.jobs.query.is_none()))
        && cache.key.name_order == state.name_order
        && cache.key.filters == state.filters
        && source.key.same_place(wanted)
        && source.key.location == state.location
        && source.key.active_root == resolve_location_root(app, &state.location).ok()
}

/// Whether the place is shown as the folder it is, not as a list of the kit's or unused files.
pub(crate) fn shows_folders(state: &Browser) -> bool {
    state.wanted.as_ref().is_some_and(|key| key.active_root.is_some() && key.lists_folders())
}

/// Whether the tree on show comes from the place's latest scan.
pub(crate) fn source_current(state: &Browser) -> bool {
    state.source.as_ref().zip(state.wanted.as_ref()).is_some_and(|(source, wanted)| source.key == *wanted)
}

/// The lane row that plays `file` now.
pub(crate) fn lane_row(app: &Application, state: &Browser, file: &str) -> Option<usize> {
    let id = state.source.as_ref()?.lane_ids.get(file)?;
    let composer = &app.document()?.composer;
    let plays = &composer.hitsounds().lane(id)?.source;
    matches!(plays, LaneSource::File(sample) if sample == file).then(|| composer.lanes.iter().position(|lane| lane == id))?
}

/// Scans the place, rebuilds what changed and returns the frame's view of the place. Never blocks:
/// scans, analysis, thumbnails and the tags file all run on background threads.
pub(crate) fn refresh(ctx: &eframe::egui::Context, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser) -> Place {
    super::note_new_query(app, state);
    let data_root = app.data_root().to_path_buf();
    let pool = state.services.pool(&data_root);
    let fingerprints = state.services.fingerprints(&data_root);
    let tags = state.services.tags(&data_root);

    // A difficulty that opens, reloads or saves rescans its mapset folder.
    let current_map_stamp = app.document().map(|d| (d.path.clone(), app.document_generation()));
    if state.last_mapset_stamp != current_map_stamp {
        for (path, _) in state.last_mapset_stamp.iter().chain(current_map_stamp.iter()) {
            if let Some(dir) = path.parent() {
                pool.invalidate(dir);
            }
        }
        state.last_mapset_stamp = current_map_stamp;
    }

    let mut place = Place { root: resolve_location_root(app, &state.location).ok(), ..Place::default() };
    let snap_index = match &place.root {
        Some(root) => {
            pool.ensure_scan(root.clone());
            if state.watch.poll(root, std::time::Instant::now()) {
                pool.refresh(root.clone());
                fingerprints.refresh(root);
            }
            ctx.request_repaint_after(Duration::from_secs(1));
            let snap = pool.snapshot(root);
            if snap.scanning {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
            place.root_key = state.services.root_key(root);
            (place.scanning, place.scanned_count, place.error) = (snap.scanning, snap.scanned_count, snap.error);
            snap.index
        }
        None => None,
    };

    let wants_analysis = !state.filters.roles.is_empty() || state.query.tag.is_some() || state.query.similar_to.is_some();
    let fp_index = if let Some(root) = &place.root
        && wants_analysis
    {
        fingerprints.ensure_scan(root.clone());
        let (idx, scanning) = fingerprints.snapshot(root);
        place.fp_scanning = scanning;
        if scanning {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        idx
    } else {
        None
    };

    let drums = matches!(state.location, MediaLocation::Mapset) && state.editor_mode.is_drums() && scene.is_some_and(|s| s.drum_rows.is_some());
    let source_key = SourceKey {
        drums,
        kit_only: drums && !state.all_mapset_files,
        unused_only: matches!(state.location, MediaLocation::Mapset) && state.unused_only,
        location: state.location.clone(),
        active_root: place.root.clone(),
        index_ptr: snap_index.as_ref().map_or(0, |arc| Arc::as_ptr(arc) as usize),
        mapset_token: matches!(state.location, MediaLocation::Mapset).then(|| app.view_state_token().without_transport()),
        document: state.last_mapset_stamp.clone().filter(|_| matches!(state.location, MediaLocation::Mapset)),
    };
    state.wanted = Some(source_key.clone());
    let wait = state.jobs.wait();
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i128);
    // Source construction only builds the filtered base rows. Analysis follows on the query worker.
    let query_key = QueryKey {
        attack: None,
        source_gen: state.source_gen,
        fp_ptr: fp_index.as_ref().map_or(0, |arc| Arc::as_ptr(arc) as usize),
        query: state.query.clone(),
        name_order: state.name_order,
        filters: state.filters.clone(),
        tags_rev: tags.revision(),
        date_bucket: if state.query.date == DateFilter::Any { 0 } else { (now_ms / 60_000) as i64 },
    };

    let root_changed = state.source.as_ref().is_some_and(|c| c.key.location != source_key.location || c.key.active_root != source_key.active_root);
    if root_changed {
        state.attack = None;
        if state.selected_key.take().is_some() {
            app.cancel_media_preview();
        }
        state.selected_keys.clear();
        state.primary_index = None;
        state.selection_anchor = None;
        state.missing_pick = false;
        state.visible_picks = 0;
        state.docked.scroll_to_top();
        state.wide.scroll_to_top();
    }
    let source_wanted = state.source.as_ref().is_none_or(|c| c.key != source_key);
    if source_wanted && state.jobs.source.as_ref().is_none_or(|j| j.key != source_key) {
        let truncated = snap_index.as_ref().is_some_and(|i| i.truncated());
        let disk = snap_index.clone();
        let (mut entries, mut lane_rows) = match (&state.location, snap_index) {
            (MediaLocation::Mapset, idx) => {
                let (merged, lanes) = build_location_entries(app, scene, &state.location, idx.as_deref().map_or(&[], MediaPoolIndex::entries));
                (CachedEntries::Owned(Arc::new(merged)), lanes)
            }
            (_, Some(idx)) => {
                if let Some(root) = &place.root {
                    state.services.thumbs(&data_root).retain_only(root, idx.entries());
                }
                (CachedEntries::Index(idx), HashMap::new())
            }
            (_, None) => (CachedEntries::Owned(Arc::default()), HashMap::new()),
        };
        let mut names = super::drum_display_names(scene, state, &lane_rows);
        // Pack files: the instrument they were made from, also for search and sort.
        if !matches!(state.location, MediaLocation::Mapset) {
            names.extend(entries.as_slice().iter().filter_map(|e| Some((e.rel_path.clone(), e.title.clone()?))));
        }
        let titled = !matches!(state.location, MediaLocation::Mapset) && !names.is_empty();
        let played = if matches!(state.location, MediaLocation::Mapset) { app.played_files() } else { Default::default() };
        let is_played = |file: &str| played.contains(&file.to_ascii_lowercase());
        if source_key.unused_only
            && let CachedEntries::Owned(files) = &mut entries
        {
            Arc::make_mut(files).retain(|entry| !is_played(&entry.rel_path));
        }
        let lane_use = |(file, &row): (&String, &usize)| {
            let name = super::lane_label(scene?, row, drums)?;
            let line = if is_played(file) { format!("Lane: {name}") } else { format!("Unused here · {name}") };
            // A loose file's empty lane is only the file again.
            (is_played(file) || name != *file).then(|| (file.clone(), line))
        };
        let mut lane_names: HashMap<_, _> = lane_rows.iter().filter_map(lane_use).collect();
        // A blank hitnormal or a mix that Save made.
        if !played.is_empty() {
            for entry in entries.as_slice().iter().filter(|entry| is_played(&entry.rel_path)) {
                lane_names.entry(entry.rel_path.clone()).or_insert_with(|| "No lane · osu! plays it".into());
            }
        }
        let searchable = if titled {
            let mut search = entries.as_slice().to_vec();
            for entry in &mut search {
                if let Some(name) = names.get(&entry.rel_path) {
                    entry.file_name = format!("{name} - {}", entry.file_name);
                }
            }
            CachedEntries::Owned(Arc::new(search))
        } else if source_key.kit_only {
            if let CachedEntries::Owned(files) = &mut entries {
                let order: HashMap<_, _> =
                    scene.into_iter().flat_map(|s| s.drum_rows.iter().flatten()).filter_map(|row| Some((row.row?, row.drum_row_index?))).collect();
                let files = Arc::make_mut(files);
                files.retain(|entry| names.contains_key(&entry.rel_path));
                files.sort_by_key(|entry| order.get(&lane_rows[&entry.rel_path]).copied().unwrap_or(usize::MAX));
            }
            lane_rows.retain(|file, _| names.contains_key(file));
            let mut search = entries.as_slice().to_vec();
            for entry in &mut search {
                entry.file_name = format!("{} · {}", names[&entry.rel_path], entry.file_name);
            }
            CachedEntries::Owned(Arc::new(search))
        } else {
            entries.clone()
        };
        let lane_id = |(file, &row): (&String, &usize)| Some((file.clone(), app.document()?.composer.lanes.get(row)?.clone()));
        let lane_ids = lane_rows.iter().filter_map(lane_id).collect();
        let root_name = place.root.as_deref().and_then(Path::file_name).and_then(|n| n.to_str()).unwrap_or("").to_string();
        let tag_map = Arc::new(tags.files_for_root(&place.root_key));
        let (work, job_tags, fp, mut key) = (entries.clone(), tag_map.clone(), fp_index.clone(), query_key.clone());
        let search = searchable.clone();
        let (scan, with_folders) = (disk.clone(), source_key.lists_folders());
        let rx = spawn_job("dawsu-browser-facets", move || {
            let (facets, tree) = (build_facets(work.as_slice(), &root_name), folder_tree_with(work.as_slice(), listed(scan.as_ref().filter(|_| with_folders))));
            // A folder that is gone after a rescan sends the view back to the place's root. Before
            // the first scan is in, nothing is known to be gone.
            if scan.is_some() && key.query.folder.as_deref().is_some_and(|f| tree.find(f).is_none()) {
                key.query.folder = None;
            }
            let result = key.search(search.as_slice(), &facets, &job_tags, fp.as_deref(), now_ms);
            (facets, tree, result)
        });
        let job = SourceJob {
            disk,
            names,
            searchable,
            key: source_key,
            entries,
            lane_rows,
            lane_ids,
            lane_names,
            truncated,
            query_key: query_key.clone(),
            fp: fp_index.clone(),
            tags: tag_map,
            rx,
        };
        state.jobs.source = Some(job);
    }
    if let Some(job) = &state.jobs.source
        && let Some(built) = answer(&job.rx, wait)
    {
        let job = state.jobs.source.take().expect("checked above");
        let (facets, tree, mut result) = built.unwrap_or_else(|| {
            let root_name = place.root.as_deref().and_then(Path::file_name).and_then(|n| n.to_str()).unwrap_or("");
            let folders = listed(job.disk.as_ref().filter(|_| job.key.lists_folders()));
            let (facets, tree) = (build_facets(job.entries.as_slice(), root_name), folder_tree_with(job.entries.as_slice(), folders));
            let result = job.query_key.search(job.searchable.as_slice(), &facets, &job.tags, job.fp.as_deref(), now_ms);
            (facets, tree, result)
        });
        if job.disk.is_some()
            && let Some(folder) = state.query.folder.as_deref()
            && tree.find(folder).is_none()
        {
            state.query.folder = None;
        }
        let (facets, tree) = (Arc::new(facets), Arc::new(tree));
        kit_order(&mut result, &job.query_key.query, job.key.kit_only);
        state.source = Some(SourceCache {
            _disk: job.disk,
            kit_only: job.key.kit_only,
            names: job.names,
            searchable: job.searchable,
            key: job.key,
            entries: job.entries,
            lane_rows: job.lane_rows,
            lane_ids: job.lane_ids,
            lane_names: job.lane_names,
            facets,
            tree,
            truncated: job.truncated,
        });
        state.source_gen = state.source_gen.wrapping_add(1);
        // The rows for the new entries land with them; a query still running on the old ones is dropped.
        state.query_cache =
            Some(QueryCache { attack: None, key: QueryKey { source_gen: state.source_gen, ..job.query_key }, _fp_hold: job.fp, result, tags: job.tags });
        state.jobs.query = None;
        // Rows of an older search never pick or preview anything; the new ones follow.
        if rows_current(app, state) {
            super::actions::sync_primary(app, state, place.root.as_deref(), false);
        }
        #[cfg(test)]
        {
            state.cache_rebuilds = state.cache_rebuilds.saturating_add(1);
        }
    }

    let query_key = QueryKey { attack: state.attack.clone(), source_gen: state.source_gen, query: state.query.clone(), ..query_key };
    // A drag may change settings every frame. Cancel immediately but let the old worker
    // finish before dispatching the latest attack, so threads cannot pile up behind I/O.
    let ready = source_current(state);
    if let Some(job) = &mut state.jobs.query
        && job.key.attack.is_some()
        && (job.key != query_key || !ready)
    {
        job.cancel = None;
    }
    if let Some(source) = state.source.as_ref()
        && (query_key.attack.is_none() || (ready && !state.jobs.query.as_ref().is_some_and(|j| j.key.attack.is_some())))
        && state.query_cache.as_ref().is_none_or(|c| c.key != query_key)
        && state.jobs.query.as_ref().is_none_or(|j| j.key != query_key)
    {
        let tag_map = Arc::new(tags.files_for_root(&place.root_key));
        let (entries, facets, key, job_tags, fp) = (source.searchable.clone(), source.facets.clone(), query_key.clone(), tag_map.clone(), fp_index.clone());
        let (cancel, work) = key
            .attack
            .clone()
            .map(|request| {
                let lanes = source.lane_ids.iter().filter_map(|(name, id)| Some((name.clone(), app.lane_clip(id)?))).collect();
                state.services.attack.prepare(request, key.source_gen, lanes)
            })
            .unzip();
        let rx = spawn_job("dawsu-browser-query", move || {
            let mut result = key.search(entries.as_slice(), &facets, &job_tags, fp.as_deref(), now_ms);
            let report = work.map(|work| work.rank(entries.as_slice(), &mut result.rows));
            (result, report)
        });
        state.jobs.query = Some(QueryJob { key: query_key.clone(), fp: fp_index, tags: tag_map, rx, cancel });
    }
    if let Some(job) = &state.jobs.query
        && let Some(result) = answer(&job.rx, wait)
    {
        let job = state.jobs.query.take().expect("checked above");
        // Only an answer for the shown entries and the current query counts.
        if job.key == query_key && (job.key.attack.is_none() || job.cancel.is_some()) {
            let (mut result, attack) = result.unwrap_or_else(|| {
                if job.key.attack.is_some() {
                    return (BrowserResult::default(), None);
                }
                let source = state.source.as_ref().expect("a query job needs a source");
                (job.key.search(source.searchable.as_slice(), &source.facets, &job.tags, job.fp.as_deref(), now_ms), None)
            });
            if job.key.attack.is_none() {
                kit_order(&mut result, &job.key.query, state.source.as_ref().is_some_and(|s| s.kit_only));
            }
            state.query_cache = Some(QueryCache { attack, key: job.key, _fp_hold: job.fp, result, tags: job.tags });
            super::actions::sync_primary(app, state, place.root.as_deref(), false);
            #[cfg(test)]
            {
                state.cache_rebuilds = state.cache_rebuilds.saturating_add(1);
            }
        }
    }
    if state.jobs.busy() || (state.attack.is_some() && state.query_cache.as_ref().is_none_or(|c| c.key != query_key)) {
        ctx.request_repaint_after(Duration::from_millis(4));
    }
    place
}

/// The Mapset place's entries: the folder's audio files (less the song) and the lanes' samples,
/// unsaved ones included, with the first lane row of each.
fn build_location_entries(
    app: &Application,
    scene: Option<&SceneSnapshot>,
    location: &MediaLocation,
    disk_entries: &[MediaSampleEntry],
) -> (Vec<MediaSampleEntry>, HashMap<String, usize>) {
    let mut lane_rows = HashMap::new();
    if !matches!(location, MediaLocation::Mapset) {
        return (disk_entries.to_vec(), lane_rows);
    }
    let song_audio = app.document().and_then(|d| d.file.general("AudioFilename")).map(|s| s.replace('\\', "/"));
    let mut entries: Vec<MediaSampleEntry> =
        disk_entries.iter().filter(|e| !song_audio.as_deref().is_some_and(|song| e.rel_path.eq_ignore_ascii_case(song))).cloned().collect();
    if let Some(scene) = scene {
        for (sample, row) in super::mapset_samples(scene) {
            lane_rows.insert(sample.clone(), row);
            if !entries.iter().any(|e| e.rel_path == sample) {
                // Merge unsaved `document.pending` samples staged in RAM before Save, never
                // resurrecting files already deleted from disk and removed from loaded samples.
                let Some(clip) = app.document().and_then(|d| d.composer.lanes.get(row)).and_then(|id| app.lane_clip(id)) else {
                    continue;
                };
                let file_name = sample.rsplit('/').next().unwrap_or(&sample).to_string();
                let codec = AudioCodec::from_path(Path::new(&sample)).unwrap_or(AudioCodec::Wav);
                let (duration_ms, sample_rate, channels) = (clip.duration_ms(), clip.sample_rate, u16::try_from(clip.channels).unwrap_or(u16::MAX));
                entries.push(MediaSampleEntry {
                    title: None,
                    rel_path: sample,
                    file_name,
                    size_bytes: 0,
                    mtime_ms: 0,
                    duration_ms,
                    sample_rate,
                    bit_depth: None,
                    channels,
                    codec,
                });
            }
        }
    }
    (entries, lane_rows)
}

#[cfg(test)]
#[test]
#[ignore = "private drum kit fixture on a disposable copy"]
fn garstka_browser_rows_match_their_actual_samples() {
    use crate::smoke_tests::{build_harness, open_copied_map, palette_lock, settle_jobs};
    use dawsu_foundation::digest::sha256_hex;
    let _guard = palette_lock();
    let seed = PathBuf::from(std::env::var_os("DAWSU_KIT_SEED").unwrap());
    let scratch = dawsu_test_support::Scratch::new("garstka-browser");
    let folder = scratch.path("map");
    std::fs::create_dir_all(&folder).unwrap();
    let mut map = None;
    for entry in std::fs::read_dir(seed.join("map")).unwrap() {
        let entry = entry.unwrap();
        let dst = folder.join(entry.file_name());
        std::fs::copy(entry.path(), &dst).unwrap();
        if dst.to_string_lossy().ends_with("[HS - Matt Garstka].osu") {
            map = Some(dst.canonicalize().unwrap());
        }
    }
    let map = map.unwrap();
    let key = sha256_hex(dawsu_foundation::display_path(&map).to_lowercase().as_bytes());
    let projects = scratch.path("data/projects");
    std::fs::create_dir_all(&projects).unwrap();
    std::fs::copy(seed.join("project.json"), projects.join(format!("{key}.json"))).unwrap();
    std::fs::copy(folder.join("drum-hitnormal2.wav"), folder.join("drum-hitnormal36.wav")).unwrap();
    let mut h = build_harness(&scratch);
    h.state_mut().app.update_preferences(|p| {
        p.show_browser = true;
        p.right_zone_tab = "media".into();
        p.sample_browser_hint_seen = true;
    });
    open_copied_map(&mut h, map);
    settle_jobs(&mut h, "kit");
    let n = h.state_mut();
    let scene = n.scene.as_ref().unwrap();
    assert!(scene.drum_rows.is_some());
    let ctx = eframe::egui::Context::default();
    assert!(n.inspector.mode.is_drums(), "the saved drum project must open in Drums mode");
    let mut browser = std::mem::take(&mut n.browser);
    assert!(browser.editor_mode.is_drums(), "Media must inherit the active drum view");
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        let place = refresh(&ctx, &mut n.app, Some(scene), &mut browser);
        if !place.scanning {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    let keys = super::actions::visible_keys(&browser);
    assert_eq!(keys.len(), 28, "{keys:?}");
    let lanes = &browser.source.as_ref().unwrap().lane_rows;
    let names = super::drum_display_names(Some(scene), &browser, lanes);
    let mut audio = std::collections::BTreeSet::new();
    for line in std::fs::read_to_string(seed.join("kit.csv")).unwrap().lines().skip(1) {
        let cols = line.split(',').collect::<Vec<_>>();
        let name = cols[2];
        assert!(keys.iter().any(|k| k == name));
        assert_eq!(names[name], cols[0]);
        let wave = std::fs::read(folder.join(name)).unwrap();
        assert_eq!(sha256_hex(&wave), cols[3]);
        let row = scene.drum_rows.as_ref().unwrap().iter().find(|r| r.row == Some(lanes[name])).unwrap();
        assert_eq!(row.midi_note, Some(cols[1].parse().unwrap()));
        let id = &n.app.document().unwrap().composer.lanes[lanes[name]];
        let clip = n.app.lane_clip(id).unwrap();
        assert_eq!(clip.samples.len() * 2, wave.len() - 44);
        assert!(
            wave[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .zip(clip.samples.iter())
                .all(|(pair, sample)| { (i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768. - sample).abs() < 0.00004 }),
            "{name} must audition the named WAV"
        );
        let pcm: Vec<_> = clip.samples.iter().flat_map(|x| x.to_le_bytes()).collect();
        assert!(clip.samples.iter().any(|s| s.abs() > 0.001) && audio.insert(sha256_hex(&pcm)), "{name}");
    }
    browser.query.search = "Ride Bow".into();
    refresh(&ctx, &mut n.app, Some(scene), &mut browser);
    let list = std::fs::read_to_string(seed.join("kit.csv")).unwrap();
    let expected: Vec<_> = list.lines().skip(1).map(|row| row.split(',').nth(2).unwrap()).collect();
    let ride = list.lines().find(|line| line.starts_with("Ride Bow,")).unwrap().split(',').nth(2).unwrap();
    assert_eq!(super::actions::visible_keys(&browser), [ride]);
    assert_eq!(keys, expected, "kit list must follow the drum map");
    browser.query.search.clear();
    browser.all_mapset_files = true;
    refresh(&ctx, &mut n.app, Some(scene), &mut browser);
    assert!(super::actions::visible_keys(&browser).iter().any(|k| k == "drum-hitnormal36.wav"));
}
