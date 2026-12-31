//! The sample browser: the side panel's Media tab, and the same browser in its own OS window
//! (`window.rs`) for a second screen. One state serves both views: place, folder, search,
//! filters, sort, selection and preview. The docked tab is the condensed view.
//!
//! Background NTFS-safe metadata indexing (`MediaPoolCache`), waveform thumbnails (`ThumbCache`),
//! pack/role/slot facets with pack credits (`media_facets`), favorites and tags (`sample_tags`),
//! a virtualized sortable list (`browser_table`) and the preview card (`browser_preview`).

pub(crate) mod actions;
pub(crate) mod attack;
pub(crate) mod entry_ui;
pub(crate) mod facets_ui;
pub(crate) mod folders;
pub(crate) mod imports;
pub(crate) mod state;
pub(crate) mod tree_ui;
pub(crate) mod wave_paint;
pub(crate) mod window;

use crate::browser_preview::PreviewFooterState;
use crate::browser_table::{DragContext, RowData, TableEvent, TableState};
use dawsu_application::browser_query::BrowserFilters;
use dawsu_application::media_facets::{Role, RoleSource};
use dawsu_application::media_pool::{AudioCodec, MediaLocation};
use dawsu_application::media_pool_query::{MediaQuery, SortColumn, SortDirection};
use dawsu_application::media_pool_wave::MAX_MEDIA_POOL_FILES;
use dawsu_application::sample_tags::TagsState;
use dawsu_application::sample_trim::ImportSource;
use dawsu_application::{Application, view::SceneSnapshot};
use eframe::egui::{self, RichText};
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn edit_block(app: &Application) -> Option<&'static str> {
    if app.document().is_none() {
        Some("Open a difficulty first.")
    } else if app.is_busy() {
        Some("Wait for the task to finish.")
    } else if app.is_stroke_open() {
        Some("Finish the current edit.")
    } else {
        None
    }
}

/// Why no sample can go to a hitsound lane now: [`edit_block`], or Keysounds hides the lanes.
fn lane_block(app: &Application, state: &Browser) -> Option<&'static str> {
    edit_block(app).or_else(|| state.editor_mode.is_keysounds().then_some(KEYSOUNDS_BLOCK))
}

/// Said wherever Keysounds keeps a sample from going to a lane you cannot see.
pub(crate) const KEYSOUNDS_BLOCK: &str = "Switch to Hitsounds or Drums to assign.";
/// Deleting a file takes its lane and hits along, which Keysounds hides and cannot undo.
pub(crate) const KEYSOUNDS_NO_DELETE: &str = "Switch to Hitsounds or Drums to delete samples.";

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

/// Resolves a `SampleDrag` to the file to import: checked against its place, and marked to be cut
/// to its attack when "Start at hit" is on (Library and Custom samples only). Cheap: no decode.
pub(crate) fn drag_source(app: &Application, drag: &SampleDrag) -> Result<ImportSource, String> {
    if drag.library {
        let root = drag.root.as_ref().ok_or("Missing sample folder root.")?;
        let loc = dawsu_application::media_pool::resolve_library_or_custom_location(app, root)?;
        actions::import_source(app, &loc, &drag.path)
    } else {
        actions::import_source(app, &MediaLocation::Mapset, &drag.path)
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
/// canonical containment, and osu! format rules (WAV/OGG/MP3) with pending mapset fallback. A
/// Library sample is cut to its attack when "Start at hit" is on; that cut runs on a worker and the
/// lane changes when it is done ([`imports::poll`]).
pub fn apply_drop(app: &mut Application, browser: &mut Browser, map: &Path, drop: SampleDrop) -> Result<(), String> {
    match drop {
        SampleDrop::Mapset { lane, path } => {
            let source = actions::import_source(app, &MediaLocation::Mapset, &path)?;
            dawsu_application::presentation::assign_sample(app, map, &lane, source.path, false)
        }
        SampleDrop::Library { lane, root, path } => {
            let loc = dawsu_application::media_pool::resolve_library_or_custom_location(app, &root)?;
            let source = actions::import_source(app, &loc, &path)?;
            imports::queue(app, browser, map.to_path_buf(), vec![source], imports::ImportThen::Assign { lane });
            Ok(())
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

/// The name chip that follows the pointer while samples are dragged.
pub(crate) fn paint_drag_chip(ctx: &egui::Context, id: egui::Id, pos: egui::Pos2, label: String) {
    let p = crate::theme::palette();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, id.with("sample-drag-chip")));
    let galley = painter.layout_no_wrap(label, egui::FontId::proportional(11.5), p.text);
    let box_rect = egui::Rect::from_min_size(pos + egui::vec2(14.0, 10.0), galley.size() + egui::vec2(14.0, 8.0));
    painter.rect(box_rect, crate::theme::RADIUS_SMALL, p.chrome, egui::Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
    painter.galley(box_rect.min + egui::vec2(7.0, 4.0), galley, p.text);
}

/// One list view's scroll and keyboard-focus state (the docked tab and the window each have one).
#[derive(Default)]
pub(crate) struct ListView {
    focus_next: Option<String>,
    scroll_to_row: Option<usize>,
    scroll_offset_y: f32,
    viewport_h: f32,
    /// A new search or filter: the next rows show from the top, and no row keeps the keyboard.
    to_top: bool,
}

impl ListView {
    fn scroll_to_top(&mut self) {
        *self = Self { to_top: true, viewport_h: self.viewport_h, ..Self::default() };
    }
}

/// After a change of the search or a filter: both lists start at the top again. A new search text
/// also drops the picked file and its sound, so Add and Assign never mean a file of the search
/// before. Files collected with Ctrl or Shift stay picked. A new sort order changes none of this.
pub(crate) fn note_new_query(app: &mut Application, state: &mut Browser) {
    let (query, filters) = &state.seen;
    if *query == state.query && *filters == state.filters {
        return;
    }
    let new_text = query.search.trim() != state.query.search.trim();
    let same_order = MediaQuery { sort_column: state.query.sort_column, sort_direction: state.query.sort_direction, ..query.clone() };
    if *query != same_order {
        state.name_order = state.query.sort_column == SortColumn::Name && state.query.sort_direction == SortDirection::Asc;
    }
    if same_order != state.query || *filters != state.filters {
        state.docked.scroll_to_top();
        state.wide.scroll_to_top();
        state.confirm_delete_mapset = None;
    }
    state.seen = (state.query.clone(), state.filters.clone());
    if new_text {
        state.selected_key = None;
        state.primary_index = None;
        state.selection_anchor = None;
        if state.selected_keys.len() < 2 {
            state.selected_keys.clear();
            state.visible_picks = 0;
            state.missing_pick = false;
        }
        app.cancel_media_preview();
    }
}

#[derive(Default)]
pub struct Browser {
    pub(crate) find_uses: Option<Result<PathBuf, String>>,
    pub location: MediaLocation,
    pub(crate) all_mapset_files: bool,
    /// Mapset location: list only the files the open difficulty does not play.
    pub(crate) unused_only: bool,
    pub(crate) editor_mode: crate::inspector::InspectorMode,
    pub query: MediaQuery,
    pub(crate) attack: Option<dawsu_application::desktop_services::attack::AttackQuery>,
    /// Pack, role, slot, tag and favorite filters.
    pub filters: BrowserFilters,
    pub filters_open: bool,
    pub(crate) selected_key: Option<String>,
    pub(crate) selected_keys: Vec<String>,
    /// Updated when the result set or the selection changes, never by scanning rows on paint.
    pub(crate) visible_picks: usize,
    pub(crate) primary_index: Option<usize>,
    pub(crate) missing_pick: bool,
    pub(crate) selection_anchor: Option<String>,
    pub(crate) services: state::Services,
    /// Watches the shown folder so new or removed samples show up (P2-04 S6).
    pub(crate) watch: dawsu_application::media_pool::FolderWatch,
    pub(crate) last_mapset_stamp: Option<(PathBuf, u64)>,
    pub(crate) source: Option<state::SourceCache>,
    /// The place the last frame asked for; `source` can still be the one before.
    pub(crate) wanted: Option<state::SourceKey>,
    /// The search and filters the lists were last reset for.
    pub(crate) seen: (MediaQuery, BrowserFilters),
    /// Name ascending was chosen explicitly. The initial Name order puts exact search matches first.
    pub(crate) name_order: bool,
    /// Puts the cursor in the docked search field on the next frame.
    pub(crate) focus_search: bool,
    /// Add lane opened this library for this document. Changing places or reopening ends the visit.
    pub(crate) adding: Option<u64>,
    pub(crate) source_gen: u64,
    pub(crate) query_cache: Option<state::QueryCache>,
    #[cfg(test)]
    pub(crate) cache_rebuilds: u64,
    /// The place's root key (for favorites and tags).
    pub(crate) root_key: String,
    pub(crate) docked: ListView,
    pub(crate) wide: ListView,
    /// A docked row has keyboard focus: the main window leaves its plain keys to the list.
    pub row_focused: bool,
    /// A row in the window has focus. Never feeds the main window's key routing.
    pub(crate) window_row_focused: bool,
    /// The full sample browser is also open in its own OS window.
    pub window_open: bool,
    /// Optional whole-pack/multi-select mode: match samples by osu! hitsound slot to replace
    /// existing map lanes in place; unmatched samples are added as new lanes. Off by default.
    pub auto_fit_pack: bool,
    pub(crate) tree_expanded: BTreeSet<String>,
    /// A new folder being named or made.
    pub(crate) new_folder: folders::NewFolder,
    /// The docked tab's open filter grid.
    pub(crate) docked_filter: facets_ui::DockedFilter,
    /// Imports waiting for "Start at hit" to stage their samples on a worker, in order.
    pub(crate) pending_imports: Vec<imports::PendingImport>,
    /// New lanes of samples dropped on a drum row, for the row to take: map, row id and lane key.
    pub(crate) new_drum_lanes: Vec<(PathBuf, String, String)>,
    /// Facets, folder tree and query being rebuilt on workers.
    pub(crate) jobs: state::Jobs,
    /// Mapset-only pending delete confirmation (relative sample paths inside the open mapset).
    pub confirm_delete_mapset: Option<Vec<String>>,
}

impl Browser {
    fn adding_lanes(&self, app: &Application) -> bool {
        self.adding == Some(app.document_generation()) && matches!(self.location, MediaLocation::HitsoundLibrary)
    }

    pub(crate) fn switch_location(&mut self, next: MediaLocation) {
        self.location = next;
        self.adding = None;
        self.selected_key = None;
        self.selected_keys.clear();
        self.visible_picks = 0;
        self.primary_index = None;
        self.missing_pick = false;
        self.selection_anchor = None;
        self.confirm_delete_mapset = None;
        self.query.similar_to = None;
        self.attack = None;
        self.query.folder = None;
        self.filters.packs.clear();
        self.source = None;
        self.query_cache = None;
        self.jobs.drop_all();
        self.docked = ListView::default();
        self.wide = ListView::default();
        self.tree_expanded.clear();
        self.new_folder.leave();
    }

    #[cfg(test)]
    pub(crate) fn docked_offset(&self) -> f32 {
        self.docked.scroll_offset_y
    }

    #[cfg(test)]
    pub(crate) fn cached_row_count(&self) -> usize {
        self.query_cache.as_ref().map_or(0, |c| c.result.rows.len())
    }
}

/// The docked Media tab. Keeps the full docked browser visible even when the pop-out window is open.
pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser) {
    ui.push_id("browser-docked", |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        let prev_stamp = state.last_mapset_stamp.clone();
        let place = state::refresh(ui.ctx(), app, scene, state);
        folders::poll(ui.ctx(), app, state, place.scanning);
        if prev_stamp != state.last_mapset_stamp || !matches!(state.location, MediaLocation::Mapset) {
            state.confirm_delete_mapset = None;
        }
        state.root_key = place.root_key.clone();
        let data_root = app.data_root().to_path_buf();
        let (pool, fingerprints) = (state.services.pool(&data_root), state.services.fingerprints(&data_root));
        crate::browser_filters::show_top_bar(ui, app, state, &pool, &fingerprints);
        if state.window_open {
            window::show_popout_strip(ui, state);
        }
        kit_switch(ui, state, scene);
        entry_ui::show(ui, app, state, place.root.as_deref());
        let focus = std::mem::take(&mut state.focus_search);
        search_row(ui, state, focus);
        if state.filters_open {
            crate::browser_filters::show(ui, &mut state.query);
        }
        let mut import_pack = false;
        if let (Some(source), Some(cache)) = (state.source.as_ref(), state.query_cache.as_ref()) {
            let tag_names = state.services.tags.as_ref().map(|t| t.tag_names()).unwrap_or_default();
            let view = facets_ui::FacetView { facets: &source.facets, counts: &cache.result.counts, tag_names: &tag_names };
            facets_ui::docked_filters(ui, &mut state.filters, &view, &mut state.docked_filter);
            if state.filters.active_count() > 0 {
                facets_ui::active_row(ui, &mut state.filters, &source.facets, cache.result.rows.len(), cache.result.total_indexed);
            }
            import_pack = facets_ui::pack_import_strip(
                ui,
                facets_ui::PackImportState {
                    pack_active: !state.filters.packs.is_empty(),
                    folder_active: state.query.folder.is_some(),
                    shown: cache.result.rows.len(),
                    blocked: lane_block(app, state),
                },
                &mut state.auto_fit_pack,
            );
        }
        if import_pack {
            actions::import_visible_pack(app, state);
        }
        table_and_preview(ui, app, scene, state, &place, false);
    });
}

/// Measure the footer from the bottom before allocating the virtual list. On very short
/// screens the outer scroll area keeps the last row of actions reachable.
fn table_and_preview(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser, place: &state::Place, wide: bool) {
    // The search field and filters above may have changed this frame.
    note_new_query(app, state);
    let h = ui.available_height();
    // The largest stacked footer uses 274 points, plus a table and its 10-point gap.
    let min_height = if state.confirm_delete_mapset.is_some() { 470. } else { 364. } + if state.attack.is_some() { 190. } else { 0. };
    let mut draw = |ui: &mut egui::Ui| {
        let mut area = ui.available_rect_before_wrap();
        area.set_height(h.max(min_height));
        if !wide {
            let width = area.width();
            // The compact dock already has four points of padding, the overlay eight, and the wide dock twelve.
            let inset = if width < 200. {
                8.
            } else if width < 240. {
                4.
            } else {
                ((width - 240.) / 2.).min(2.)
            };
            area = area.shrink2(egui::vec2(inset, 0.));
        }
        let mut bottom = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::bottom_up(egui::Align::Min)));
        preview(&mut bottom, app, scene, state, if wide && h > 540. { 72. } else { 33. });
        show_delete_confirm_bar(&mut bottom, app, state);
        let top = ui.cursor().top();
        if state.attack.is_some() {
            attack::controls(ui, app, state);
        }
        let budget = (bottom.available_height() - 10. - (ui.cursor().top() - top)).max(80.);
        if let Some(ev) = list(ui, app, scene, state, place, budget, wide) {
            actions::handle_table_event(app, scene, state, place.root.as_deref(), &place.root_key, ev);
        }
        ui.advance_cursor_after_rect(bottom.min_rect());
    };
    if h < min_height {
        egui::ScrollArea::vertical().id_salt("sample-actions").auto_shrink([false, false]).show(ui, draw);
    } else {
        draw(ui);
    }
}

fn kit_switch(ui: &mut egui::Ui, state: &mut Browser, scene: Option<&SceneSnapshot>) {
    if !matches!(state.location, MediaLocation::Mapset) || !state.editor_mode.is_drums() || scene.is_none_or(|s| s.drum_rows.is_none()) {
        return;
    }
    let choices = [(false, "Active kit", ""), (true, "All files", "")];
    if crate::controls::pick_value(ui, crate::controls::Pick::SMALL, &mut state.all_mapset_files, &choices) {
        state.switch_location(MediaLocation::Mapset);
        ui.ctx().request_repaint();
    }
}

/// The search field, with the Unused filter beside it for the mapset's own files.
fn search_row(ui: &mut egui::Ui, state: &mut Browser, focus: bool) {
    if !matches!(state.location, MediaLocation::Mapset) {
        return crate::browser_filters::show_search_bar(ui, &mut state.query.search, focus);
    }
    // The button first, from the right: the field takes the rest, so the row never widens the panel.
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 28.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let hint = "Show only the files that no hit or slider of this difficulty plays. Another difficulty may still play them: Edit → Remove unused sounds… checks all of them.";
        if ui.add(crate::controls::toggle(state.unused_only, RichText::new("Unused").size(11.5))).on_hover_text(hint).clicked() {
            state.unused_only = !state.unused_only;
            state.switch_location(MediaLocation::Mapset);
            ui.ctx().request_repaint();
        }
        let rest = egui::vec2(ui.available_width(), 28.0);
        ui.allocate_ui_with_layout(rest, egui::Layout::top_down(egui::Align::Min), |ui| {
            crate::browser_filters::show_search_bar(ui, &mut state.query.search, focus);
        });
    });
}

/// A lane's shown name: its drum in Drums mode, else the mapper's own name or its sound.
fn lane_label(scene: &SceneSnapshot, row: usize, drums: bool) -> Option<String> {
    let lane = scene.lanes.get(row)?;
    let drum = drums.then(|| scene.drum_rows.iter().flatten().find(|r| r.row == Some(row) || r.rows.contains(&row)).and_then(|r| r.name.clone())).flatten();
    if let Some(name) = drum.or_else(|| scene.lane_layout.as_ref()?.lane_name(&lane.colour_key).map(str::to_owned)) {
        return Some(name);
    }
    let sound = crate::lanes::lane_sound(&lane.name, lane.group, lane.index, lane.family.as_deref());
    let set = sound.set.trim_end_matches(" · skin");
    Some(if lane.group.is_some() && !sound.name.starts_with(set) { format!("{set} {}", sound.name) } else { sound.name })
}

/// Only a kit row's actual playback lane is its sample. Merged aliases and unused
/// folder copies stay in All files without being labelled as other articulations.
fn drum_display_names(
    scene: Option<&SceneSnapshot>,
    state: &Browser,
    lane_rows: &std::collections::HashMap<String, usize>,
) -> std::collections::HashMap<String, String> {
    let mut names = std::collections::HashMap::new();
    if !matches!(state.location, MediaLocation::Mapset) || !state.editor_mode.is_drums() {
        return names;
    }
    let Some(scene) = scene else { return names };
    for row in scene.drum_rows.iter().flatten().filter(|r| r.drum_row_index.is_some()) {
        let Some(index) = row.row else { continue };
        let Some(sample) = scene.lanes.get(index).and_then(|l| l.sample.as_ref()) else { continue };
        let Some(name) = row.name.as_deref().filter(|s| !s.trim().is_empty()) else { continue };
        if lane_rows.contains_key(sample) {
            names.insert(sample.clone(), name.to_owned());
        }
    }
    names
}

/// The list (or its empty state) for either view. Returns the table's event.
pub(crate) fn list(
    ui: &mut egui::Ui,
    app: &mut Application,
    scene: Option<&SceneSnapshot>,
    state: &mut Browser,
    place: &state::Place,
    budget: f32,
    wide: bool,
) -> Option<TableEvent> {
    let p = crate::theme::palette();
    let Some(root) = place.root.as_deref() else {
        crate::browser_filters::show_empty_location(ui, app, &state.location, budget);
        return None;
    };
    if let Some(err) = &place.error {
        ui.allocate_ui(egui::vec2(ui.available_width(), budget), |ui| ui.label(RichText::new(err).size(11.5).color(p.error)));
        return None;
    }
    let data_root = app.data_root().to_path_buf();
    let thumbs = state.services.thumbs(&data_root);
    let (source, cache) = (state.source.as_ref()?, state.query_cache.as_ref()?);
    let entries = source.entries.as_slice();
    let rows = cache.result.rows.as_slice();
    if state.attack.is_some() && !state::rows_current(app, state) {
        ui.allocate_ui(egui::vec2(ui.available_width(), budget), |ui| ui.spinner());
        return None;
    }
    if rows.is_empty() {
        let mut clear = false;
        let mut add_folder = false;
        let unused = state.unused_only && matches!(state.location, MediaLocation::Mapset);
        ui.allocate_ui(egui::vec2(ui.available_width(), budget), |ui| {
            let msg = if place.scanning {
                format!("Indexing samples… ({})", place.scanned_count)
            } else if place.fp_scanning {
                "Analyzing audio similarity…".into()
            } else if state.attack.is_some() {
                "No attack matches to show. Check the reference or raise Max.".into()
            } else if entries.is_empty() && unused {
                "This difficulty plays every file here.".into()
            } else if entries.is_empty() && source.kit_only {
                "No linked kit samples. Relink in Drum Map Setup or choose All files.".into()
            } else if folders::is_empty(state) {
                "No samples in this folder yet. Copy some into it and they show up here.".into()
            } else if entries.is_empty() {
                "No audio samples in this folder.".into()
            } else {
                "No samples match. Clear the filters to see all of them.".into()
            };
            ui.label(RichText::new(msg).size(11.5).color(p.muted));
            let filtered = state.query.active_filter_count() > 0 || !state.query.search.trim().is_empty() || state.filters.active_count() > 0;
            clear = !place.scanning && !place.fp_scanning && !entries.is_empty() && filtered && ui.button("Clear filters").clicked();
            if !unused && !source.kit_only && !place.scanning && !place.fp_scanning && entries.is_empty() {
                add_folder = ui
                    .button("+ Add sample folder…")
                    .on_hover_text("Add a folder from your PC (e.g. your hitsound pack library) to browse and preview samples")
                    .clicked();
            }
        });
        if clear {
            state.query.reset_filters();
            state.query.search.clear();
            state.filters.clear();
        }
        if add_folder {
            crate::browser_filters::pick_and_add_custom_folder(app, state);
        }
        return None;
    }
    let live = state::rows_current(app, state);
    let truncated = source.truncated;
    let budget = if truncated { budget - 18.0 } else { budget };
    let display_names = &source.names;
    let adding = state.adding_lanes(app);
    let view = if wide { &mut state.wide } else { &mut state.docked };
    let focused = if wide { &mut state.window_row_focused } else { &mut state.row_focused };
    let event = crate::browser_table::show(
        ui,
        entries,
        rows,
        &mut state.query,
        budget,
        TableState {
            selected_key: state.selected_key.as_deref(),
            selected_keys: &state.selected_keys,
            visible_picks: state.visible_picks,
            drag_ctx: DragContext { is_external: !matches!(state.location, MediaLocation::Mapset), root: Some(root) },
            is_mapset: matches!(state.location, MediaLocation::Mapset),
            keysounds: state.editor_mode.is_keysounds(),
            focus_next: &mut view.focus_next,
            scroll_to_row: &mut view.scroll_to_row,
            scroll_offset_y: &mut view.scroll_offset_y,
            viewport_h: &mut view.viewport_h,
            to_top: &mut view.to_top,
            live,
            row_focused: focused,
            wide,
            data: RowData {
                attack: state.attack.as_ref().zip(cache.attack.as_ref()),
                adding,
                facets: &source.facets,
                tags: &cache.tags,
                roles: &cache.result.roles,
                thumbs: Some((&thumbs, root)),
                active_sample: scene
                    .filter(|_| matches!(state.location, MediaLocation::Mapset))
                    .and_then(|s| s.lanes.get(app.active_lane()))
                    .and_then(|lane| lane.sample.as_deref()),
                display_names,
                lane_names: matches!(state.location, MediaLocation::Mapset).then_some(&source.lane_names),
            },
        },
    );
    if thumbs.busy() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
    }
    if place.scanning {
        ui.label(RichText::new(format!("Indexing… ({})", place.scanned_count)).size(10.0).color(p.muted));
    }
    if truncated {
        ui.label(
            RichText::new(format!("Showing {MAX_MEDIA_POOL_FILES} files across packs. Add a pack folder as its own folder (+ Add Folder…) to see all of it."))
                .size(10.0)
                .color(p.warning),
        );
    }
    event
}

/// The preview card for either view (`wave_h` 36 docked, taller in the window).
pub(crate) fn preview(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser, wave_h: f32) {
    let p = crate::theme::palette();
    let selected = selected_details(state);
    let busy = app.is_busy();
    let has_map = app.document().is_some();
    let active_index = app.active_lane();
    let active_lane = scene.and_then(|s| s.lanes.get(active_index));
    let target = (!state.editor_mode.is_keysounds() && has_map && active_lane.is_some_and(|l| l.can_replace))
        .then(|| lane_label(scene?, active_index, state.editor_mode.is_drums()))
        .flatten();
    let selected_count = state.visible_picks;
    let key = state.selected_key.as_deref();
    let file = key.and_then(|k| k.rsplit('/').next());
    let selected_drum_label = key.and_then(|k| state.source.as_ref()?.names.get(k).cloned());
    let short = selected_drum_label.or_else(|| selected.as_ref().and_then(|d| d.short.clone())).unwrap_or_else(|| file.unwrap_or("No sample").to_owned());
    let blocked = lane_block(app, state).or_else(|| {
        if state.missing_pick {
            Some("Sample not found.")
        } else if selected_count == 0 && !state.selected_keys.is_empty() {
            Some("Select a visible sample.")
        } else if file.is_none() {
            Some("Choose a sample.")
        } else if selected.is_none() {
            Some("Sample not found.")
        } else {
            None
        }
    });
    let secondary = if selected_count > 1 {
        facets_ui::group_label(selected_count, state.auto_fit_pack)
    } else if !matches!(state.location, MediaLocation::Mapset) || selected.as_ref().is_some_and(|s| s.flac) || key.is_none() {
        format!("Add {}", file.unwrap_or("lane"))
    } else if state.source.as_ref().is_some_and(|s| key.is_some_and(|k| s.lane_rows.contains_key(k))) {
        "Show lane".into()
    } else {
        format!("Add or show {}", file.unwrap_or("lane"))
    };
    let preview_snap = state.selected_key.as_deref().and_then(|sel| app.media_preview_snapshot().filter(|s| s.key == sel));
    let tags_ready = state.services.tags.as_ref().is_some_and(|t| t.state() == TagsState::Ready);
    let favorite =
        tags_ready.then(|| state.query_cache.as_ref().zip(state.selected_key.as_ref()).is_some_and(|(c, k)| c.tags.get(k).is_some_and(|t| t.favorite)));
    let mut notes = Vec::new();
    if let Some(d) = &selected {
        if let Some(name) = file.filter(|_| state.source.as_ref().is_some_and(|s| s.kit_only)) {
            notes.push((name.to_owned(), p.muted));
        } else {
            notes.push((d.pack_line.clone(), p.muted));
        }
        notes.push((d.role.label().to_string(), wave_paint::role_color(d.role)));
        if let Some(n) = &d.role_note {
            notes.push((n.clone(), p.warning));
        }
    }
    if let Some(TagsState::Refused(reason)) = state.services.tags.as_ref().map(|t| t.state()) {
        notes.push((reason, p.warning));
    }
    if let Some(tags) = &state.services.tags {
        static FAILING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        crate::prefs::save_result(&FAILING, "Stars and tags", tags.save_problem().map_or(Ok(()), Err));
    }
    let footer = PreviewFooterState {
        auto_play: app.preferences().media_auto_play,
        similar_active: state.query.similar_to.is_some(),
        file,
        short,
        target,
        blocked,
        secondary,
        slider: active_lane.is_some_and(|l| !l.can_replace),
        selected_count,
        selected_is_flac: selected.as_ref().is_some_and(|d| d.flac),
        can_delete_mapset: !busy && has_map && matches!(state.location, MediaLocation::Mapset) && selected_count > 0,
        keysounds: state.editor_mode.is_keysounds(),
        auto_fit_pack: state.auto_fit_pack,
        trim_to_attack: app.preferences().media_trim_to_attack,
        favorite,
        wave_h,

        notes,
    };
    let card = if selected_count == 1
        && matches!(state.location, MediaLocation::Mapset)
        && let Some(row) = key.and_then(|key| state::lane_row(app, state, key))
        && let Some(doc) = app.document()
        && doc.composer.hitsounds().lane_slots().any(|(_, slot)| slot == &doc.composer.lanes[row])
    {
        crate::browser_preview::show_replaced
    } else if state.adding_lanes(app) {
        crate::browser_preview::show_add_first
    } else {
        crate::browser_preview::show
    };
    if let Some(action) = card(ui, preview_snap.as_ref(), footer) {
        actions::handle_preview_action(app, scene, state, action);
    }
}

/// Compact inline confirmation bar for deleting selected sample(s) from the open mapset folder.
pub(crate) fn show_delete_confirm_bar(ui: &mut egui::Ui, app: &mut Application, state: &mut Browser) {
    if !matches!(state.location, MediaLocation::Mapset) || app.document().is_none() || state.editor_mode.is_keysounds() {
        state.confirm_delete_mapset = None;
        return;
    }
    let Some(keys) = state.confirm_delete_mapset.clone() else {
        return;
    };
    if keys.is_empty() {
        state.confirm_delete_mapset = None;
        return;
    }
    let p = crate::theme::palette();
    let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let mut do_delete = false;
    let mut do_cancel = esc;
    let fill = egui::Color32::from_rgba_unmultiplied(p.error.r(), p.error.g(), p.error.b(), 20);
    let border = egui::Color32::from_rgba_unmultiplied(p.error.r(), p.error.g(), p.error.b(), 120);
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, border))
        .corner_radius(egui::CornerRadius::same(crate::theme::RADIUS_SMALL))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 64.), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                ui.label(RichText::new(format!("Delete {} sample(s) from mapset folder? (Backed up to removed-samples)", keys.len())).size(11.0).color(p.text));
                ui.horizontal(|ui| {
                    let danger_fill = egui::Color32::from_rgba_unmultiplied(p.error.r(), p.error.g(), p.error.b(), 36);
                    let ready = !app.is_busy();
                    let mut yes = egui::Button::new(RichText::new("Yes, delete").size(11.0).color(p.error))
                        .corner_radius(egui::CornerRadius::same(crate::theme::RADIUS_SMALL))
                        .min_size(egui::vec2(76.0, 22.0));
                    if ready {
                        yes = yes.fill(danger_fill).stroke(egui::Stroke::new(1.0, border));
                    }
                    let yes_btn = crate::controls::add_enabled(ui, ready, yes);
                    if yes_btn.clicked() {
                        do_delete = true;
                    }
                    let cancel_btn = ui.add(
                        egui::Button::new(RichText::new("Cancel").size(11.0).color(p.text))
                            .fill(p.control)
                            .stroke(egui::Stroke::new(1.0, p.border))
                            .corner_radius(egui::CornerRadius::same(crate::theme::RADIUS_SMALL))
                            .min_size(egui::vec2(54.0, 22.0)),
                    );
                    if cancel_btn.clicked() {
                        do_cancel = true;
                    }
                });
            });
        });
    if do_delete {
        actions::confirm_delete_mapset(app, state, &keys);
    } else if do_cancel {
        state.confirm_delete_mapset = None;
    }
}

/// What the preview card says about the selected sample.
pub(crate) struct SelectedDetails {
    pub(crate) role: Role,
    pub(crate) short: Option<String>,
    pub(crate) pack_line: String,
    pub(crate) role_note: Option<String>,
    pub(crate) flac: bool,
}

pub(crate) fn selected_details(state: &Browser) -> Option<SelectedDetails> {
    let key = state.selected_key.as_deref()?;
    let source = state.source.as_ref()?;
    let entries = source.entries.as_slice();
    let index = state.primary_index.filter(|&i| entries.get(i).is_some_and(|e| e.rel_path == key))?;
    let facet = source.facets.samples.get(index)?;
    let pack = source.facets.packs.get(facet.pack)?;
    let mut pack_line = format!("Pack: {}", pack.name);
    if let Some(c) = &pack.credit {
        pack_line.push_str(&format!(" by {}, {}, licence: {}", c.authors, c.source, c.license));
    } else if !pack.maybe.is_empty() {
        pack_line.push_str(&format!(", may be: {}", pack.maybe.join(", ")));
    }
    // The role the list and the Role filter use (the sound analysis can overrule a file-name guess).
    let role = state.query_cache.as_ref().and_then(|c| c.result.roles.get(&index).copied()).unwrap_or(facet.role);
    let role_note = match facet.role_source {
        RoleSource::PackListen => Some(format!("{}: role from the pack's guide, listen to check", facet.role.label())),
        RoleSource::FileName => None,
        RoleSource::Pack => None,
    };
    let short = facet.slot.map(|slot| crate::browser_table::slot_name(&slot.label(), slot.index));
    Some(SelectedDetails { short, role, pack_line, role_note, flac: entries[index].codec == AudioCodec::Flac })
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/browser/tests.rs"]
mod tests;
