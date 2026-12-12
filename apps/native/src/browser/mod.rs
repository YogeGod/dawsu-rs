//! Cubase-style Media/Pool Search & Previewer hosted inside the Right Zone `Media` tab
//! (`w4-q1-media-search.png` Option A).
//!
//! Coordinates background NTFS-safe metadata indexing (`MediaPoolCache`), acoustic fingerprinting
//! (`SampleFingerprintCache`), wildcard/Cubase criteria filtering (`browser_filters`), virtualized
//! sortable results (`browser_table`), and docked waveform preview (`browser_preview`).

use crate::browser_preview::{PreviewAction, PreviewFooterState};
use crate::browser_table::{DragContext, TableEvent, TableState};
use dawsu_application::desktop_services::SampleFingerprintCache;
use dawsu_application::media_pool::{
    AudioCodec, AudioFileMetadata, MediaLocation, MediaPoolCache, MediaPoolIndex, MediaSampleEntry, resolve_importable_sample, resolve_location_root,
    resolve_media_path,
};
use dawsu_application::media_pool_query::{DateFilter, MediaQuery, MediaQueryResult, query_media_pool};
use dawsu_application::sample_fingerprint::SampleFingerprintIndex;
use dawsu_application::{Application, view::SceneSnapshot};
use eframe::egui::{self, RichText};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `BROWSER_TAGS`: the instrument tag chips.
pub const BROWSER_TAGS: [&str; 7] = ["Kick", "Snare", "Clap", "Hat", "Tom", "Cymbal", "Perc"];
const PREVIEW_CARD_RESERVE_H: f32 = 132.0;

/// A Browser sample being dragged (Tauri `sampleDragType`): its path in the location's folder, and
/// the folder root when it comes from Hitsound Library or a Custom Folder.
#[derive(Clone, Debug, PartialEq)]
pub struct SampleDrag {
    pub path: String,
    pub library: bool,
    pub root: Option<PathBuf>,
}

/// Multiple selected Browser samples dragged together onto the timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct SampleDragBatch {
    pub items: Vec<SampleDrag>,
}

/// Resolves a `SampleDrag` to a validated, importable canonical file path.
pub(crate) fn resolve_drag_path(app: &Application, drag: &SampleDrag) -> Result<PathBuf, String> {
    if drag.library {
        let root = drag.root.as_ref().ok_or("Missing sample folder root.")?;
        let loc = dawsu_application::media_pool::resolve_library_or_custom_location(app, root)?;
        resolve_importable_sample(app, &loc, &drag.path)
    } else {
        resolve_importable_sample(app, &MediaLocation::Mapset, &drag.path)
    }
}

/// What a drop sets: the lane (its source key) and the sample, from Mapset or Library/Custom.
#[derive(Debug, PartialEq)]
pub enum SampleDrop {
    Mapset { lane: String, path: String },
    Library { lane: String, root: PathBuf, path: String },
}

/// `sampleDropAction`: a sample dropped on a lane (its source key and whether its sample can be
/// replaced) becomes that lane's sample; none for a slider-body lane, no lane, or a Library sample
/// with no root folder.
pub fn drop_action(drag: &SampleDrag, lane: Option<(&str, bool)>) -> Option<SampleDrop> {
    let (key, can_replace) = lane?;
    if drag.path.is_empty() || !can_replace {
        return None;
    }
    let lane = key.to_string();
    if drag.library {
        return drag.root.clone().map(|root| SampleDrop::Library { lane, root, path: drag.path.clone() });
    }
    Some(SampleDrop::Mapset { lane, path: drag.path.clone() })
}

/// Applies a validated `SampleDrop` onto a target timeline lane, enforcing allowlisted roots,
/// canonical containment, and osu! format rules (WAV/OGG/MP3) with pending mapset fallback.
pub fn apply_drop(app: &mut Application, map: &Path, drop: SampleDrop) -> Result<(), String> {
    match drop {
        SampleDrop::Mapset { lane, path } => {
            let canonical = resolve_importable_sample(app, &MediaLocation::Mapset, &path)?;
            dawsu_application::presentation::assign_sample(app, map, &lane, canonical, false)
        }
        SampleDrop::Library { lane, root, path } => {
            let loc = dawsu_application::media_pool::resolve_library_or_custom_location(app, &root)?;
            let canonical = resolve_importable_sample(app, &loc, &path)?;
            dawsu_application::presentation::assign_sample(app, map, &lane, canonical, false)
        }
    }
}

/// `byFolderThenName` (ui/src/editor/helpers.js): folders first, then case-insensitive names with
/// lowercase first on a tie.
pub fn compare_entries((a, a_folder): (&str, bool), (b, b_folder): (&str, bool)) -> Ordering {
    let fold = |s: &str| -> Vec<char> { s.chars().flat_map(char::to_lowercase).collect() };
    b_folder
        .cmp(&a_folder)
        .then_with(|| fold(a).cmp(&fold(b)))
        .then_with(|| a.chars().zip(b.chars()).find(|(x, y)| x != y).map_or(a.len().cmp(&b.len()), |(x, y)| x.is_uppercase().cmp(&y.is_uppercase())))
}

/// The map folder's active lane samples: each lane's sample file once, with the first lane row.
pub fn mapset_samples(scene: &SceneSnapshot) -> Vec<(String, usize)> {
    let mut samples: Vec<(String, usize)> = Vec::new();
    for (row, lane) in scene.lanes.iter().enumerate() {
        if let Some(sample) = &lane.sample
            && !samples.iter().any(|(s, _)| s == sample)
        {
            samples.push((sample.clone(), row));
        }
    }
    samples.sort_by(|a, b| compare_entries((&a.0, false), (&b.0, false)));
    samples
}

/// `previewLength`: v3's `"0.21 s"`.
#[cfg(test)]
pub fn preview_length(ms: f64) -> String {
    format!("{} s", crate::colour::fixed(ms / 1000.0, 2))
}

/// `outlineBars`: one bar per peak in a box `peaks.len()` wide and 1 high, centred on the middle
/// line and never thinner than a hairline `(x, y, width, height)`.
pub fn outline_bars(peaks: &[f64]) -> Vec<(f64, f64, f64, f64)> {
    peaks
        .iter()
        .enumerate()
        .map(|(index, peak)| {
            let height = peak.clamp(0.04, 1.0);
            (index as f64 + 0.15, ((1.0 - height) / 2.0 * 1000.0 + 0.5).floor() / 1000.0, 0.7, height)
        })
        .collect()
}

#[derive(PartialEq)]
struct BrowserCacheKey {
    location: MediaLocation,
    active_root: Option<PathBuf>,
    index_ptr: usize,
    fp_ptr: usize,
    mapset_token: Option<dawsu_application::ViewStateToken>,
    query: MediaQuery,
    date_bucket: i64,
}

enum CachedEntries {
    Index(Arc<MediaPoolIndex>),
    Owned { entries: Vec<MediaSampleEntry>, by_path: HashMap<String, usize> },
}

impl CachedEntries {
    fn as_slice(&self) -> &[MediaSampleEntry] {
        match self {
            Self::Index(idx) => idx.entries(),
            Self::Owned { entries, .. } => entries.as_slice(),
        }
    }

    fn entry(&self, rel_path: &str) -> Option<&MediaSampleEntry> {
        match self {
            Self::Index(idx) => idx.entry(rel_path),
            Self::Owned { entries, by_path } => by_path.get(rel_path).and_then(|&i| entries.get(i)),
        }
    }
}

struct BrowserQueryCache {
    key: BrowserCacheKey,
    _index_hold: Option<Arc<MediaPoolIndex>>,
    _fp_hold: Option<Arc<SampleFingerprintIndex>>,
    entries: CachedEntries,
    lane_rows: HashMap<String, usize>,
    result: MediaQueryResult,
}

#[derive(Default)]
pub struct Browser {
    pub location: MediaLocation,
    pub query: MediaQuery,
    pub filters_open: bool,
    selected_key: Option<String>,
    selected_keys: Vec<String>,
    selection_anchor: Option<String>,
    pool_cache: Option<MediaPoolCache>,
    /// Watches the shown folder so new or removed samples show up (P2-04 S6).
    watch: dawsu_application::media_pool::FolderWatch,
    fingerprints: Option<SampleFingerprintCache>,
    last_mapset_stamp: Option<(PathBuf, u64)>,
    query_cache: Option<BrowserQueryCache>,
    #[cfg(test)]
    cache_rebuilds: u64,
    focus_next: Option<String>,
    scroll_to_row: Option<usize>,
    scroll_offset_y: f32,
    table_viewport_h: f32,
    pub row_focused: bool,
}

impl Browser {
    pub(crate) fn switch_location(&mut self, next: MediaLocation) {
        self.location = next;
        self.selected_key = None;
        self.selected_keys.clear();
        self.selection_anchor = None;
        self.query.similar_to = None;
        self.query_cache = None;
        self.scroll_offset_y = 0.0;
    }

    #[cfg(test)]
    pub fn selected_key(&self) -> Option<&str> {
        self.selected_key.as_deref()
    }

    #[cfg(test)]
    pub fn selected_keys(&self) -> &[String] {
        &self.selected_keys
    }

    #[cfg(test)]
    pub(crate) fn cache_rebuilds(&self) -> u64 {
        self.cache_rebuilds
    }

    #[cfg(test)]
    pub(crate) fn cached_row_count(&self) -> usize {
        self.query_cache.as_ref().map_or(0, |c| c.result.rows.len())
    }
}

pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser) {
    let p = crate::theme::palette();
    ui.spacing_mut().item_spacing = egui::vec2(4.0, 6.0);
    ui.add_space(6.0);

    // Ensure caches live under `app.data_root()` so headless tests stay isolated in scratch dirs.
    let data_root = app.data_root().to_path_buf();
    let pool_cache = state.pool_cache.get_or_insert_with(|| MediaPoolCache::new(data_root.join("media-pool"))).clone();
    let fingerprints = state.fingerprints.get_or_insert_with(|| SampleFingerprintCache::new(data_root.join("sample-fingerprints"))).clone();

    // Auto-invalidate mapset folder cache when difficulty opens, reloads, or saves.
    let current_map_stamp = app.document().map(|d| (d.path.clone(), app.document_generation()));
    if state.last_mapset_stamp != current_map_stamp {
        if let Some((old_path, _)) = &state.last_mapset_stamp
            && let Some(old_dir) = old_path.parent()
        {
            pool_cache.invalidate(old_dir);
        }
        if let Some((new_path, _)) = &current_map_stamp
            && let Some(new_dir) = new_path.parent()
        {
            pool_cache.invalidate(new_dir);
        }
        state.last_mapset_stamp = current_map_stamp;
    }

    // 1. Top bar: Location selector | Refresh | Filters toggle
    crate::browser_filters::show_top_bar(ui, app, state, &pool_cache, &fingerprints);

    // 2. Wildcard Name search input (`*snare*`)
    crate::browser_filters::show_search_bar(ui, &mut state.query.search);

    // 3. Collapsible Cubase filter drawer
    if state.filters_open {
        crate::browser_filters::show(ui, &mut state.query);
    }

    // 4. Resolve location entries (non-blocking background scan + memoized query/sort cache)
    let active_root = resolve_location_root(app, &state.location).ok();
    let (snap_index, scanning, scanned_count, scan_error) = match &active_root {
        Some(root) => {
            pool_cache.ensure_scan(root.clone());
            if state.watch.poll(root, std::time::Instant::now()) {
                pool_cache.refresh(root.clone());
            }
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            let snap = pool_cache.snapshot(root);
            if snap.scanning {
                ui.ctx().request_repaint_after(Duration::from_millis(150));
            }
            (snap.index, snap.scanning, snap.scanned_count, snap.error)
        }
        None => (None, false, 0, None),
    };

    let (fp_index, fp_scanning) = if let Some(root) = &active_root
        && (state.query.tag.is_some() || state.query.similar_to.is_some())
    {
        fingerprints.ensure_scan(root.clone());
        let (idx, fp_scanning) = fingerprints.snapshot(root);
        if fp_scanning {
            ui.ctx().request_repaint_after(Duration::from_millis(150));
        }
        (idx, fp_scanning)
    } else {
        (None, false)
    };

    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i128);
    let date_bucket = if state.query.date == DateFilter::Any { 0 } else { (now_ms / 60_000) as i64 };
    let mapset_token = matches!(state.location, MediaLocation::Mapset).then(|| app.view_state_token().without_transport());
    let cache_key = BrowserCacheKey {
        location: state.location.clone(),
        active_root: active_root.clone(),
        index_ptr: snap_index.as_ref().map_or(0, |arc| Arc::as_ptr(arc) as usize),
        fp_ptr: fp_index.as_ref().map_or(0, |arc| Arc::as_ptr(arc) as usize),
        mapset_token,
        query: state.query.clone(),
        date_bucket,
    };

    if state.query_cache.as_ref().is_none_or(|c| c.key != cache_key) {
        let index_hold = snap_index.clone();
        let (entries, lane_rows) = match (&state.location, snap_index) {
            (MediaLocation::Mapset, idx) => {
                let (merged, lane_map) = build_location_entries(app, scene, &state.location, idx.as_deref().map_or(&[], MediaPoolIndex::entries));
                let by_path = merged.iter().enumerate().map(|(i, e)| (e.rel_path.clone(), i)).collect();
                (CachedEntries::Owned { entries: merged, by_path }, lane_map)
            }
            (_, Some(idx)) => (CachedEntries::Index(idx), HashMap::new()),
            (_, None) => (CachedEntries::Owned { entries: Vec::new(), by_path: HashMap::new() }, HashMap::new()),
        };
        let result = query_media_pool(entries.as_slice(), &state.query, fp_index.as_deref(), now_ms);
        state.query_cache = Some(BrowserQueryCache { key: cache_key, _index_hold: index_hold, _fp_hold: fp_index, entries, lane_rows, result });
        #[cfg(test)]
        {
            state.cache_rebuilds = state.cache_rebuilds.saturating_add(1);
        }
    }

    let is_external = !matches!(state.location, MediaLocation::Mapset);
    let cache = state.query_cache.as_ref().expect("populated above");
    let entries_slice = cache.entries.as_slice();
    let result_rows = cache.result.rows.as_slice();

    // 5. Sortable virtualized result list (leaves space for docked bottom Previewer)
    let list_budget = (ui.available_height() - PREVIEW_CARD_RESERVE_H).max(92.0);
    let mut table_event = None;
    if active_root.is_none() {
        state.row_focused = false;
        crate::browser_filters::show_empty_location(ui, app, &state.location, list_budget);
    } else if let Some(err) = scan_error {
        state.row_focused = false;
        ui.allocate_ui(egui::vec2(ui.available_width(), list_budget), |ui| {
            ui.label(RichText::new(err).size(11.5).color(p.error));
        });
    } else if result_rows.is_empty() {
        state.row_focused = false;
        ui.allocate_ui(egui::vec2(ui.available_width(), list_budget), |ui| {
            let msg = if scanning {
                format!("Indexing samples… ({scanned_count})")
            } else if fp_scanning {
                "Analyzing audio similarity…".into()
            } else if entries_slice.is_empty() {
                "No audio samples in this folder.".into()
            } else {
                "No matching samples.".into()
            };
            ui.label(RichText::new(msg).size(11.5).color(p.muted));
            if !scanning
                && !fp_scanning
                && !entries_slice.is_empty()
                && (state.query.active_filter_count() > 0 || !state.query.search.trim().is_empty())
                && ui.button("Clear filters").clicked()
            {
                state.query.reset_filters();
                state.query.search.clear();
            }
        });
    } else {
        table_event = crate::browser_table::show(
            ui,
            entries_slice,
            result_rows,
            &mut state.query,
            list_budget,
            TableState {
                selected_key: state.selected_key.as_deref(),
                selected_keys: &state.selected_keys,
                drag_ctx: DragContext { is_external, root: active_root.as_deref() },
                focus_next: &mut state.focus_next,
                scroll_to_row: &mut state.scroll_to_row,
                scroll_offset_y: &mut state.scroll_offset_y,
                viewport_h: &mut state.table_viewport_h,
                row_focused: &mut state.row_focused,
            },
        );
        if scanning {
            ui.label(RichText::new(format!("Indexing… ({scanned_count})")).size(10.0).color(p.muted));
        }
    }

    // Handle table events (Pick, MoveFocus, TogglePlay, Assign)
    let auto_play = app.preferences().media_auto_play;
    if let Some(ev) = table_event {
        match ev {
            TableEvent::Pick { idx, ctrl, shift } => {
                if let Some(entry) = result_rows.get(idx).and_then(|r| entries_slice.get(r.entry_index)) {
                    let lane_row = cache.lane_rows.get(&entry.rel_path).copied();
                    let key = entry.rel_path.clone();
                    if shift {
                        let anchor_idx = state
                            .selection_anchor
                            .as_deref()
                            .or(state.selected_key.as_deref())
                            .and_then(|a| result_rows.iter().position(|r| entries_slice.get(r.entry_index).is_some_and(|e| e.rel_path == a)))
                            .unwrap_or(idx);
                        let (lo, hi) = if anchor_idx <= idx { (anchor_idx, idx) } else { (idx, anchor_idx) };
                        state.selected_keys =
                            result_rows[lo..=hi].iter().filter_map(|r| entries_slice.get(r.entry_index).map(|e| e.rel_path.clone())).collect();
                        state.selected_key = Some(key);
                        trigger_preview(app, &active_root, entry, lane_row, auto_play);
                    } else if ctrl {
                        if let Some(pos) = state.selected_keys.iter().position(|k| k == &key) {
                            state.selected_keys.remove(pos);
                            if state.selected_key.as_deref() == Some(key.as_str()) {
                                state.selected_key = state.selected_keys.last().cloned();
                            }
                        } else {
                            if state.selected_keys.is_empty()
                                && let Some(prev) = state.selected_key.clone()
                                && prev != key
                            {
                                state.selected_keys.push(prev);
                            }
                            state.selected_keys.push(key.clone());
                            state.selected_key = Some(key.clone());
                            state.selection_anchor = Some(key);
                            trigger_preview(app, &active_root, entry, lane_row, auto_play);
                        }
                    } else {
                        state.selected_keys = vec![key.clone()];
                        state.selection_anchor = Some(key.clone());
                        state.selected_key = Some(key);
                        trigger_preview(app, &active_root, entry, lane_row, auto_play);
                    }
                }
            }
            TableEvent::MoveFocus(idx) => {
                if let Some(entry) = result_rows.get(idx).and_then(|r| entries_slice.get(r.entry_index)) {
                    let lane_row = cache.lane_rows.get(&entry.rel_path).copied();
                    let key = entry.rel_path.clone();
                    state.selected_keys = vec![key.clone()];
                    state.selection_anchor = Some(key.clone());
                    state.selected_key = Some(key);
                    trigger_preview(app, &active_root, entry, lane_row, auto_play);
                }
            }
            TableEvent::TogglePlay => app.toggle_media_preview_playback(),
            TableEvent::Assign(idx) => {
                if let Some(entry) = result_rows.get(idx).and_then(|r| entries_slice.get(r.entry_index)) {
                    let key = entry.rel_path.clone();
                    state.selected_keys = vec![key.clone()];
                    state.selection_anchor = Some(key.clone());
                    state.selected_key = Some(key);
                    assign_selected_to_active_lane(app, scene, &state.location, &entry.rel_path);
                }
            }
        }
    }

    // 6. Docked bottom Previewer card
    let selected_entry = state.selected_key.as_deref().and_then(|k| cache.entries.entry(k));
    let selected_is_flac = selected_entry.is_some_and(|e| e.codec == AudioCodec::Flac);
    let busy = app.is_busy();
    let has_map = app.document().is_some();
    let active_lane = scene.and_then(|s| s.lanes.get(app.active_lane()));
    let target_title = active_lane.filter(|l| l.can_replace && !busy).map(|l| {
        let sound = crate::lanes::lane_sound(&l.name, l.group, l.index, l.family.as_deref());
        match l.group {
            Some(group) => format!("{}{} {}", group[..1].to_uppercase(), &group[1..], sound.name),
            None => sound.name,
        }
    });
    let select_tooltip = target_title.as_ref().map_or_else(|| "Select a replaceable lane first".to_string(), |t| format!("Assign to {t}"));
    let visible_selected_keys: Vec<String> = if !state.selected_keys.is_empty() {
        result_rows
            .iter()
            .filter_map(|r| entries_slice.get(r.entry_index).map(|e| e.rel_path.clone()))
            .filter(|k| state.selected_keys.iter().any(|sel| sel == k))
            .collect()
    } else if let Some(key) = state.selected_key.as_ref()
        && result_rows.iter().any(|r| entries_slice.get(r.entry_index).is_some_and(|e| &e.rel_path == key))
    {
        vec![key.clone()]
    } else {
        Vec::new()
    };
    let selected_count = visible_selected_keys.len();
    let can_select = has_map && target_title.is_some() && state.selected_key.is_some();
    let can_import = !busy && has_map && selected_count > 0;
    let preview_snap = state.selected_key.as_deref().and_then(|sel| app.media_preview_snapshot().filter(|s| s.key == sel));
    let import_tooltip = if selected_count > 1 {
        format!("Import {selected_count} selected samples as new timeline lanes")
    } else {
        "Import as a new timeline lane".to_string()
    };

    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        ui.add_space(6.0);
        if let Some(action) = crate::browser_preview::show(
            ui,
            preview_snap.as_ref(),
            PreviewFooterState {
                auto_play,
                similar_active: state.query.similar_to.is_some(),
                has_selection: state.selected_key.is_some(),
                selected_count,
                selected_is_flac: selected_count <= 1 && selected_is_flac,
                can_select,
                select_tooltip: &select_tooltip,
                can_import,
                import_tooltip: &import_tooltip,
            },
        ) {
            match action {
                PreviewAction::TogglePlay => app.toggle_media_preview_playback(),
                PreviewAction::PlayOrRestart => app.play_media_preview(),
                PreviewAction::ToggleAutoPlay => {
                    app.update_preferences(|pr| pr.media_auto_play = !pr.media_auto_play);
                    app.save_preferences();
                }
                PreviewAction::ToggleSimilar => {
                    if let Some(key) = state.selected_key.clone() {
                        state.query.similar_to = if state.query.similar_to.as_deref() == Some(&key) { None } else { Some(key) };
                    }
                }
                PreviewAction::EditSample => {
                    if let Some(key) = state.selected_key.clone() {
                        let res = if let Some(&lane_row) = cache.lane_rows.get(&key) {
                            app.open_sample_editor_for_lane(lane_row)
                        } else {
                            resolve_importable_sample(app, &state.location, &key).and_then(|path| app.open_sample_editor_for_file(&path))
                        };
                        if let Err(err) = res {
                            app.set_error(Some(err));
                        }
                    }
                }
                PreviewAction::Select => {
                    if let Some(key) = state.selected_key.clone() {
                        assign_selected_to_active_lane(app, scene, &state.location, &key);
                    }
                }
                PreviewAction::Import => {
                    if let Some(map) = app.document().map(|d| d.path.clone()) {
                        let keys = &visible_selected_keys;
                        if keys.len() == 1 {
                            if let Err(err) =
                                resolve_importable_sample(app, &state.location, &keys[0]).and_then(|path| app.add_lane_from_file(&map, &path).map(|_| ()))
                            {
                                app.set_error(Some(err));
                            }
                        } else if keys.len() > 1 {
                            let mut paths = Vec::new();
                            let mut errors = Vec::new();
                            for key in keys {
                                match resolve_importable_sample(app, &state.location, key) {
                                    Ok(path) => paths.push(path),
                                    Err(err) => errors.push(err),
                                }
                            }
                            if paths.is_empty() {
                                if let Some(err) = errors.into_iter().next() {
                                    app.set_error(Some(err));
                                }
                            } else if let Err(err) = app.drop_samples(&map, None, &paths) {
                                app.set_error(Some(err));
                            } else {
                                let failed_tail = app.status().split_once("Not added:").map(|(_, rest)| rest.to_string()).unwrap_or_default();
                                crate::timeline_dnd::warn_mp3_drops(app, &paths, &failed_tail);
                            }
                        }
                    }
                }
            }
        }
    });
}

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
        for (sample, row) in mapset_samples(scene) {
            lane_rows.insert(sample.clone(), row);
            if !entries.iter().any(|e| e.rel_path == sample) {
                // Merge unsaved `document.pending` samples staged in RAM before Save.
                let clip = app.document().and_then(|d| d.composer.lanes.get(row)).and_then(|id| app.lane_clip(id));
                let file_name = sample.rsplit('/').next().unwrap_or(&sample).to_string();
                let codec = AudioCodec::from_path(Path::new(&sample)).unwrap_or(AudioCodec::Wav);
                let (duration_ms, sample_rate, channels) =
                    clip.map_or((0.0, 0, 0), |c| (c.duration_ms(), c.sample_rate, u16::try_from(c.channels).unwrap_or(u16::MAX)));
                entries.push(MediaSampleEntry {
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

fn trigger_preview(app: &mut Application, active_root: &Option<PathBuf>, entry: &MediaSampleEntry, lane_row: Option<usize>, auto_play: bool) {
    let meta = Some(AudioFileMetadata {
        duration_ms: entry.duration_ms,
        sample_rate: entry.sample_rate,
        channels: entry.channels,
        bit_depth: entry.bit_depth,
        codec: entry.codec,
    });
    if let Some(lane_row) = lane_row {
        app.request_media_preview_lane(entry.rel_path.clone(), entry.file_name.clone(), lane_row, meta, auto_play);
        return;
    }
    if let Some(root) = active_root {
        match resolve_media_path(root, &entry.rel_path) {
            Ok(path) => app.request_media_preview_file(entry.rel_path.clone(), entry.file_name.clone(), path, meta, auto_play),
            Err(err) => app.set_error(Some(err)),
        }
    }
}

fn assign_selected_to_active_lane(app: &mut Application, scene: Option<&SceneSnapshot>, location: &MediaLocation, rel_key: &str) {
    let Some(map) = app.document().map(|d| d.path.clone()) else {
        return;
    };
    let Some(lane_key) = scene.and_then(|s| s.lanes.get(app.active_lane())).filter(|l| l.can_replace).map(|l| l.source_key.clone()) else {
        return;
    };
    let assigned = resolve_importable_sample(app, location, rel_key)
        .and_then(|canonical| dawsu_application::presentation::assign_sample(app, &map, &lane_key, canonical, false));
    if let Err(err) = assigned {
        app.set_error(Some(err));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_helpers_equal_the_recorded_js() {
        let c: serde_json::Value = serde_json::from_str(include_str!("cases/browser.json")).unwrap();
        for x in c["lengths"].as_array().unwrap() {
            assert_eq!(preview_length(x[0].as_f64().unwrap()), x[1].as_str().unwrap(), "{x}");
        }
        for x in c["bars"].as_array().unwrap() {
            let peaks: Vec<f64> = x[0].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            let want: Vec<(f64, f64, f64, f64)> = x[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| (b["x"].as_f64().unwrap(), b["y"].as_f64().unwrap(), b["width"].as_f64().unwrap(), b["height"].as_f64().unwrap()))
                .collect();
            assert_eq!(outline_bars(&peaks), want, "{x}");
        }
    }

    /// Tauri's browser test: a sample dropped on a lane row replaces that lane's sample.
    #[test]
    fn a_dropped_sample_replaces_the_lane_s_sample() {
        let lane = Some(("file:kick.wav", true));
        let mapset = SampleDrag { path: "drums/snare.wav".into(), library: false, root: None };
        assert_eq!(drop_action(&mapset, lane), Some(SampleDrop::Mapset { lane: "file:kick.wav".into(), path: "drums/snare.wav".into() }));
        let library = SampleDrag { path: "kits/clap.wav".into(), library: true, root: Some("E:/lib".into()) };
        assert_eq!(
            drop_action(&library, lane),
            Some(SampleDrop::Library { lane: "file:kick.wav".into(), root: "E:/lib".into(), path: "kits/clap.wav".into() })
        );
        let a = SampleDrag { path: "a.wav".into(), library: false, root: None };
        assert_eq!(drop_action(&a, Some(("file:kick.wav", false))), None, "a slider-body lane keeps its sample");
        assert_eq!(drop_action(&a, None), None, "no lane under the drop");
        assert_eq!(drop_action(&SampleDrag { library: true, ..a }, lane), None);
    }

    /// Recorded from the original: `byFolderThenName` in ui/src/editor/helpers.js sorting these
    /// entries with Node (2026-11-30). Folders are the names without an extension here.
    #[test]
    fn entries_sort_as_the_js_does() {
        let want = [
            "Drums",
            "hats",
            "sfx",
            "(old) clap.wav",
            "808 kick.wav",
            "a.wav",
            "B.wav",
            "drum-hitnormal10.wav",
            "drum-hitnormal2.wav",
            "kick 2.wav",
            "kick.wav",
            "Kick.wav",
            "normal-hitwhistle.wav",
            "Normal-hitwhistle.wav",
            "sfx/boom.wav",
            "Snare.ogg",
            "snare.wav",
            "soft-hitclap.wav",
            "soft-hitclap2.wav",
            "zz.mp3",
        ];
        let folder = |n: &str| ["Drums", "hats", "sfx"].contains(&n);
        let mut got: Vec<&str> = want.to_vec();
        got.reverse();
        got.sort_by(|a, b| compare_entries((a, folder(a)), (b, folder(b))));
        assert_eq!(got, want);
    }

    #[test]
    fn query_cache_reuses_sorted_rows_across_repeated_frames_and_invalidates_on_change() {
        let scratch = dawsu_test_support::Scratch::new("browser-query-cache");
        let lib = scratch.path("library");
        std::fs::create_dir_all(&lib).unwrap();
        let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";
        for name in ["kick.wav", "snare_tight.wav", "clap.wav"] {
            std::fs::write(lib.join(name), wav).unwrap();
        }

        let mut app = Application::with_data_root(scratch.path("data"));
        app.update_preferences(|p| p.hitsound_library = Some(lib.clone()));
        let mut browser = Browser { location: MediaLocation::HitsoundLibrary, ..Default::default() };
        let ctx = egui::Context::default();
        let input = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 500.0))), ..Default::default() };

        // Wait for initial background scan to land.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            ctx.run_ui(input(), |ui| {
                show(ui, &mut app, None, &mut browser);
            })
            .textures_delta
            .clear();
            if browser.cached_row_count() == 3 {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "media scan did not populate 3 rows");
            std::thread::sleep(Duration::from_millis(10));
        }

        let rebuilds_after_scan = browser.cache_rebuilds();
        for _ in 0..5 {
            ctx.run_ui(input(), |ui| {
                show(ui, &mut app, None, &mut browser);
            })
            .textures_delta
            .clear();
        }
        assert_eq!(browser.cache_rebuilds(), rebuilds_after_scan, "repeated unchanged frames must reuse memoized MediaQueryResult without re-sorting");

        browser.query.search = "*snare*".into();
        ctx.run_ui(input(), |ui| {
            show(ui, &mut app, None, &mut browser);
        })
        .textures_delta
        .clear();
        assert_eq!(browser.cache_rebuilds(), rebuilds_after_scan + 1);
        assert_eq!(browser.cached_row_count(), 1);
    }
}
