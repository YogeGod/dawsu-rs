//! The sample browser: the side panel's Media tab, and the same browser in its own OS window
//! (`window.rs`) for a second screen. One state serves both views: place, folder, search,
//! filters, sort, selection and preview. The docked tab is the condensed view.
//!
//! Background NTFS-safe metadata indexing (`MediaPoolCache`), waveform thumbnails (`ThumbCache`),
//! pack/role/slot facets with pack credits (`media_facets`), favorites and tags (`sample_tags`),
//! a virtualized sortable list (`browser_table`) and the preview card (`browser_preview`).

pub(crate) mod actions;
pub(crate) mod facets_ui;
pub(crate) mod imports;
pub(crate) mod state;
pub(crate) mod tree_ui;
pub(crate) mod wave_paint;
pub(crate) mod window;

use crate::browser_preview::PreviewFooterState;
use crate::browser_table::{DragContext, RowData, TableEvent, TableState};
use dawsu_application::browser_query::BrowserFilters;
use dawsu_application::media_facets::{Role, RoleSource};
use dawsu_application::media_pool::{AudioCodec, MediaLocation, resolve_importable_sample};
use dawsu_application::media_pool_query::MediaQuery;
use dawsu_application::media_pool_wave::MAX_MEDIA_POOL_FILES;
use dawsu_application::sample_tags::TagsState;
use dawsu_application::sample_trim::ImportSource;
use dawsu_application::{Application, view::SceneSnapshot};
use eframe::egui::{self, RichText};
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const PREVIEW_CARD_RESERVE_H: f32 = 192.0;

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
            let canonical = resolve_importable_sample(app, &MediaLocation::Mapset, &path)?;
            dawsu_application::presentation::assign_sample(app, map, &lane, canonical, false)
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

/// The name chip that follows the pointer while samples are dragged.
pub(crate) fn paint_drag_chip(ctx: &egui::Context, id: egui::Id, pos: egui::Pos2, label: String) {
    let p = crate::theme::palette();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, id.with("sample-drag-chip")));
    let galley = painter.layout_no_wrap(label, egui::FontId::proportional(11.5), p.text);
    let box_rect = egui::Rect::from_min_size(pos + egui::vec2(14.0, 10.0), galley.size() + egui::vec2(14.0, 8.0));
    painter.rect(box_rect, 4.0, p.chrome, egui::Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
    painter.galley(box_rect.min + egui::vec2(7.0, 4.0), galley, p.text);
}

/// One list view's scroll and keyboard-focus state (the docked tab and the window each have one).
#[derive(Default)]
pub(crate) struct ListView {
    focus_next: Option<String>,
    scroll_to_row: Option<usize>,
    scroll_offset_y: f32,
    viewport_h: f32,
}

#[derive(Default)]
pub struct Browser {
    pub location: MediaLocation,
    pub query: MediaQuery,
    /// Pack, role, slot, tag and favorite filters.
    pub filters: BrowserFilters,
    pub filters_open: bool,
    pub(crate) selected_key: Option<String>,
    pub(crate) selected_keys: Vec<String>,
    pub(crate) selection_anchor: Option<String>,
    pub(crate) services: state::Services,
    /// Watches the shown folder so new or removed samples show up (P2-04 S6).
    pub(crate) watch: dawsu_application::media_pool::FolderWatch,
    pub(crate) last_mapset_stamp: Option<(PathBuf, u64)>,
    pub(crate) source: Option<state::SourceCache>,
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
    /// The browser is in its own OS window; the Media tab shows the picked sample instead.
    pub window_open: bool,
    pub(crate) tree_expanded: BTreeSet<String>,
    /// The docked tab's open filter grid.
    pub(crate) docked_filter: facets_ui::DockedFilter,
    /// Imports waiting for "Start at hit" to stage their samples on a worker, in order.
    pub(crate) pending_imports: Vec<imports::PendingImport>,
    /// Facets, folder tree and query being rebuilt on workers.
    pub(crate) jobs: state::Jobs,
}

impl Browser {
    pub(crate) fn switch_location(&mut self, next: MediaLocation) {
        self.location = next;
        self.selected_key = None;
        self.selected_keys.clear();
        self.selection_anchor = None;
        self.query.similar_to = None;
        self.query.folder = None;
        self.filters.packs.clear();
        self.source = None;
        self.query_cache = None;
        self.jobs.drop_all();
        self.docked = ListView::default();
        self.wide = ListView::default();
        self.tree_expanded.clear();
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

/// The docked Media tab.
pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser) {
    if state.window_open {
        window::picked_card(ui, app, scene, state);
        return;
    }
    ui.spacing_mut().item_spacing = egui::vec2(4.0, 6.0);
    ui.add_space(6.0);
    let place = state::refresh(ui.ctx(), app, scene, state);
    state.root_key = place.root_key.clone();
    let data_root = app.data_root().to_path_buf();
    let (pool, fingerprints) = (state.services.pool(&data_root), state.services.fingerprints(&data_root));
    crate::browser_filters::show_top_bar(ui, app, state, &pool, &fingerprints);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let pop = ui.add(egui::Button::new(RichText::new("Open in window").size(11.0)).min_size(egui::vec2(0.0, 22.0)));
        if pop.on_hover_text("Open the sample browser in its own window (you can move it to a second screen)").clicked() {
            state.window_open = true;
            state.row_focused = false;
        }
        folder_menu(ui, state, place.root.as_deref());
    });
    crate::browser_filters::show_search_bar(ui, &mut state.query.search, false);
    if state.filters_open {
        crate::browser_filters::show(ui, &mut state.query);
    }
    if let (Some(source), Some(cache)) = (state.source.as_ref(), state.query_cache.as_ref()) {
        let tag_names = state.services.tags.as_ref().map(|t| t.tag_names()).unwrap_or_default();
        let view = facets_ui::FacetView { facets: &source.facets, counts: &cache.result.counts, tag_names: &tag_names };
        facets_ui::docked_filters(ui, &mut state.filters, &view, &mut state.docked_filter);
        if state.filters.active_count() > 0 {
            facets_ui::active_row(ui, &mut state.filters, &source.facets, cache.result.rows.len(), cache.result.total_indexed);
        }
    }
    let budget = (ui.available_height() - PREVIEW_CARD_RESERVE_H).max(92.0);
    if let Some(ev) = list(ui, app, state, &place, budget, false) {
        actions::handle_table_event(app, scene, state, place.root.as_deref(), &place.root_key, ev);
    }
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        ui.add_space(6.0);
        preview(ui, app, scene, state, 36.0);
    });
}

/// The docked tab's folder button: the current folder, with the tree in its menu.
fn folder_menu(ui: &mut egui::Ui, state: &mut Browser, root: Option<&Path>) {
    let Some(tree) = state.source.as_ref().map(|s| std::sync::Arc::clone(&s.tree)) else { return };
    let root_name = root.and_then(Path::file_name).and_then(|n| n.to_str()).unwrap_or("Place").to_string();
    let current = state.query.folder.clone().filter(|f| !f.is_empty());
    let label = current.as_deref().map_or(root_name.clone(), |f| f.rsplit('/').next().unwrap_or(f).to_string());
    let button = egui::Button::new(RichText::new(format!("Folder: {label}")).size(11.0)).min_size(egui::vec2(ui.available_width(), 22.0));
    egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
        ui.set_min_width(240.0);
        ui.set_max_height(380.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some(picked) = tree_ui::show(ui, &tree, &root_name, current.as_deref(), &mut state.tree_expanded) {
                state.query.folder = picked;
            }
        });
        ui.separator();
        ui.checkbox(&mut state.query.folder_only, "This folder only (no subfolders)");
    });
}

/// The list (or its empty state) for either view. Returns the table's event.
pub(crate) fn list(ui: &mut egui::Ui, app: &mut Application, state: &mut Browser, place: &state::Place, budget: f32, wide: bool) -> Option<TableEvent> {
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
    if rows.is_empty() {
        let mut clear = false;
        ui.allocate_ui(egui::vec2(ui.available_width(), budget), |ui| {
            let msg = if place.scanning {
                format!("Indexing samples… ({})", place.scanned_count)
            } else if place.fp_scanning {
                "Analyzing audio similarity…".into()
            } else if entries.is_empty() {
                "No audio samples in this folder.".into()
            } else {
                "No samples match. Clear the filters to see all of them.".into()
            };
            ui.label(RichText::new(msg).size(11.5).color(p.muted));
            let filtered = state.query.active_filter_count() > 0 || !state.query.search.trim().is_empty() || state.filters.active_count() > 0;
            clear = !place.scanning && !place.fp_scanning && !entries.is_empty() && filtered && ui.button("Clear filters").clicked();
        });
        if clear {
            state.query.reset_filters();
            state.query.search.clear();
            state.filters.clear();
        }
        return None;
    }
    let truncated = source.truncated;
    let budget = if truncated { budget - 18.0 } else { budget };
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
            drag_ctx: DragContext { is_external: !matches!(state.location, MediaLocation::Mapset), root: Some(root) },
            focus_next: &mut view.focus_next,
            scroll_to_row: &mut view.scroll_to_row,
            scroll_offset_y: &mut view.scroll_offset_y,
            viewport_h: &mut view.viewport_h,
            row_focused: focused,
            wide,
            data: RowData { facets: &source.facets, tags: &cache.tags, roles: &cache.result.roles, thumbs: Some((&thumbs, root)) },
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
            RichText::new(format!("Showing the first {MAX_MEDIA_POOL_FILES} files. Add a pack folder as its own folder (+ Add Folder…) to see all of it."))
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
    let active_lane = scene.and_then(|s| s.lanes.get(app.active_lane()));
    let target_title = active_lane.filter(|l| l.can_replace && !busy).map(|l| {
        let sound = crate::lanes::lane_sound(&l.name, l.group, l.index, l.family.as_deref());
        match l.group {
            Some(group) => format!("{}{} {}", group[..1].to_uppercase(), &group[1..], sound.name),
            None => sound.name,
        }
    });
    let select_tooltip = target_title.as_ref().map_or_else(|| "Select a replaceable lane first".to_string(), |t| format!("Assign to {t}"));
    let selected_count = actions::selected_visible(state).len();
    let import_tooltip = if selected_count > 1 {
        format!("Import {selected_count} selected samples as new timeline lanes")
    } else {
        "Import as a new timeline lane".to_string()
    };
    let preview_snap = state.selected_key.as_deref().and_then(|sel| app.media_preview_snapshot().filter(|s| s.key == sel));
    let tags_ready = state.services.tags.as_ref().is_some_and(|t| t.state() == TagsState::Ready);
    let favorite =
        tags_ready.then(|| state.query_cache.as_ref().zip(state.selected_key.as_ref()).is_some_and(|(c, k)| c.tags.get(k).is_some_and(|t| t.favorite)));
    let mut notes = Vec::new();
    if let Some(d) = &selected {
        notes.push((d.pack_line.clone(), p.muted));
        if let Some(n) = &d.role_note {
            notes.push((n.clone(), p.warning));
        }
    }
    if let Some(TagsState::Refused(reason)) = state.services.tags.as_ref().map(|t| t.state()) {
        notes.push((reason, p.warning));
    }
    let footer = PreviewFooterState {
        auto_play: app.preferences().media_auto_play,
        similar_active: state.query.similar_to.is_some(),
        has_selection: state.selected_key.is_some(),
        selected_count,
        selected_is_flac: selected_count <= 1 && selected.as_ref().is_some_and(|d| d.flac),
        can_select: has_map && target_title.is_some() && state.selected_key.is_some(),
        select_tooltip: &select_tooltip,
        can_import: !busy && has_map && selected_count > 0,
        import_tooltip: &import_tooltip,
        trim_to_attack: app.preferences().media_trim_to_attack,
        favorite,
        wave_h,
        wave_color: selected.as_ref().map_or(p.accent, |d| wave_paint::role_color(d.role)),
        notes,
    };
    if let Some(action) = crate::browser_preview::show(ui, preview_snap.as_ref(), footer) {
        actions::handle_preview_action(app, scene, state, action);
    }
}

/// What the preview card says about the selected sample.
pub(crate) struct SelectedDetails {
    pub(crate) role: Role,
    pub(crate) pack_line: String,
    pub(crate) role_note: Option<String>,
    pub(crate) flac: bool,
}

pub(crate) fn selected_details(state: &Browser) -> Option<SelectedDetails> {
    let key = state.selected_key.as_deref()?;
    let source = state.source.as_ref()?;
    let entries = source.entries.as_slice();
    let index = entries.iter().position(|e| e.rel_path == key)?;
    let facet = source.facets.samples.get(index)?;
    let pack = source.facets.packs.get(facet.pack)?;
    let mut pack_line = format!("Pack: {}", pack.name);
    if let Some(c) = &pack.credit {
        pack_line.push_str(&format!(" — by {} — {} — licence: {}", c.authors, c.source, c.license));
    } else if !pack.maybe.is_empty() {
        pack_line.push_str(&format!(" — may be: {}", pack.maybe.join(", ")));
    }
    // The role the list and the Role filter use (the sound analysis can overrule a file-name guess).
    let role = state.query_cache.as_ref().and_then(|c| c.result.roles.get(&index).copied()).unwrap_or(facet.role);
    let role_note = match facet.role_source {
        RoleSource::PackListen => Some(format!("{}: role from the pack's guide, listen to check", facet.role.label())),
        RoleSource::FileName => None,
        RoleSource::Pack => None,
    };
    Some(SelectedDetails { role, pack_line, role_note, flac: entries[index].codec == AudioCodec::Flac })
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
