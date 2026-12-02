//! The samples browser (MAP.md W2-4): the map folder's samples (the lanes' sample files) and the
//! hitsound library, folder by folder. A click auditions a sample; a library sample can be added as
//! a lane. The same `Application` calls as the Tauri Browser's.
//!
//! The instrument tags and Find similar sound (Tauri `BrowserHead`, `sampleBrowserAction`) list the
//! samples the backend's fingerprint index (`SampleFingerprintCache`, scanned on its own thread)
//! tags so or finds nearest, as Tauri's `sample_library_action` query does.

use dawsu_application::desktop_services::{PreviewSource, SampleFingerprintCache, SampleOutline, sample_outline};
use dawsu_application::{Application, library::Location, view::SceneSnapshot};
use eframe::egui::{self, RichText};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// `BROWSER_TAGS`: the instrument tag chips.
pub const BROWSER_TAGS: [&str; 7] = ["Kick", "Snare", "Clap", "Hat", "Tom", "Cymbal", "Perc"];
/// `browserRowLimit`.
const ROW_LIMIT: usize = 500;

/// A Browser sample being dragged (Tauri `sampleDragType`): its path in the tab's folder, and the
/// library folder when it comes from the Library.
#[derive(Clone, Debug, PartialEq)]
pub struct SampleDrag {
    pub path: String,
    pub library: bool,
    pub root: Option<PathBuf>,
}

/// What a drop sets: the lane (its source key) and the sample, from the Mapset or the Library.
#[derive(Debug, PartialEq)]
pub enum SampleDrop {
    Mapset { lane: String, path: String },
    Library { lane: String, root: PathBuf, path: String },
}

/// `sampleDropAction`: a sample dropped on a lane (its source key and whether its sample can be
/// replaced) becomes that lane's sample, as Use does for the active lane; none for a slider-body
/// lane, no lane, or a Library sample with no library folder.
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

/// Clamps a floating drag-chip's top-left corner on both X and Y inside `viewport.shrink(4.0)` so
/// dragging samples from the Right Zone near any window edge never clips off-screen.
pub(crate) fn clamp_drag_chip_pos(pos: egui::Pos2, chip_size: egui::Vec2, viewport: egui::Rect) -> egui::Pos2 {
    let bounds = if viewport.width() > 8.0 && viewport.height() > 8.0 {
        viewport.shrink(4.0)
    } else {
        viewport
    };
    let max_x = (bounds.right() - chip_size.x).max(bounds.left());
    let max_y = (bounds.bottom() - chip_size.y).max(bounds.top());
    egui::pos2(pos.x.clamp(bounds.left(), max_x), pos.y.clamp(bounds.top(), max_y))
}

/// Clamps the Browser list's scroll area height so short windows (including with the `32 px` Right
/// Zone tab bar above) never compute a negative max height.
fn list_max_height(available_height: f32, has_preview: bool) -> f32 {
    (available_height - if has_preview { 200.0 } else { 80.0 }).max(60.0)
}

/// A sample row: picked by a click, dragged onto a lane, and focused for the arrow keys.
fn sample_row(ui: &mut egui::Ui, selected: bool, label: &str, drag: SampleDrag, focus: bool) -> egui::Response {
    let row = list_row(ui, Some("Volume1"), 25.0, label, selected, egui::Sense::click_and_drag());
    row.dnd_set_drag_payload(drag);
    if row.dragged()
        && let Some(pos) = ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos()))
    {
        let p = crate::theme::palette();
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            ui.scope_id().with("sample-drag-chip"),
        ));
        let galley = painter.layout_no_wrap(label.to_string(), egui::FontId::proportional(11.5), p.text);
        let chip_size = galley.size() + egui::vec2(14.0, 8.0);
        let chip_pos = clamp_drag_chip_pos(pos + egui::vec2(14.0, 10.0), chip_size, ui.ctx().content_rect());
        let box_rect = egui::Rect::from_min_size(chip_pos, chip_size);
        painter.rect(box_rect, 4.0, p.chrome, egui::Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
        painter.galley(box_rect.min + egui::vec2(7.0, 4.0), galley, p.text);
    }
    if focus || row.clicked() {
        row.request_focus();
    }
    row
}

/// One of Tauri's Browser rows (`.browser-row`): 28 px, 6 px corners, the icon, then the name in
/// 12 px cut with '…'; lit `#3a3a41` when picked.
fn list_row(ui: &mut egui::Ui, icon: Option<&str>, icon_x: f32, label: &str, selected: bool, sense: egui::Sense) -> egui::Response {
    let p = crate::theme::palette();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), sense);
    let fill = if selected { p.selected } else if response.hovered() { p.hover } else { egui::Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, 6.0, fill);
    if let Some(t) = icon.and_then(|n| crate::chrome::icon(ui.ctx(), n)) {
        let r = egui::Rect::from_center_size(egui::pos2(rect.left() + icon_x, rect.center().y), egui::vec2(13.0, 13.0));
        ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), p.muted);
    }
    let left = rect.left() + icon_x + 24.0;
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_string(), egui::FontId::proportional(12.0), p.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - left - 8.0).max(8.0));
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(egui::pos2(left, rect.center().y - galley.size().y / 2.0), galley, p.text);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    response
}

/// A 28 px Browser button on the control colour (Tauri's 11.5 px buttons).
fn foot_button(ui: &mut egui::Ui, enabled: bool, text: &str, width: f32) -> egui::Response {
    let p = crate::theme::palette();
    ui.add_enabled(enabled, egui::Button::new(RichText::new(text).size(11.5)).fill(p.control).stroke(egui::Stroke::NONE).corner_radius(6).min_size(egui::vec2(width, 28.0)))
}

/// `sampleKey`: with a sample row focused, Down and Up pick the next or previous sample, Enter
/// uses the focused one in the active lane. Returns the row to pick and whether to use it.
fn row_keys(ui: &egui::Ui, count: usize, focused: Option<usize>) -> Option<(usize, bool)> {
    let at = focused?;
    let (down, up, enter) = ui.input(|i| {
        let plain = !(i.modifiers.ctrl || i.modifiers.alt || i.modifiers.shift || i.modifiers.command);
        (plain && i.key_pressed(egui::Key::ArrowDown), plain && i.key_pressed(egui::Key::ArrowUp), plain && i.key_pressed(egui::Key::Enter))
    });
    if enter {
        return Some((at, true));
    }
    let next = if down { at + 1 } else if up { at.checked_sub(1)? } else { return None };
    (next < count).then_some((next, false))
}

/// `byFolderThenName` (ui/src/editor/helpers.js): folders first, then names as JS `localeCompare`
/// orders them, which for ASCII names means case is ignored first and lowercase goes first on a tie.
/// Differs from ICU on accented letters and some punctuation (`é` sorts after `z` here).
pub fn compare_entries((a, a_folder): (&str, bool), (b, b_folder): (&str, bool)) -> Ordering {
    let fold = |s: &str| -> Vec<char> { s.chars().flat_map(char::to_lowercase).collect() };
    b_folder.cmp(&a_folder).then_with(|| fold(a).cmp(&fold(b))).then_with(|| {
        a.chars().zip(b.chars()).find(|(x, y)| x != y).map_or(a.len().cmp(&b.len()), |(x, y)| x.is_uppercase().cmp(&y.is_uppercase()))
    })
}

/// The map folder's samples: each lane's sample file once, with the first lane that plays it.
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

#[derive(Default, PartialEq)]
enum Tab {
    #[default]
    Mapset,
    Library,
}

#[derive(Default)]
pub struct Browser {
    tab: Tab,
    search: String,
    /// The library folder shown, relative to the library root, and what each folder held.
    folder: PathBuf,
    listed: HashMap<PathBuf, Result<Vec<(String, bool)>, String>>,
    selected: Option<PathBuf>,
    /// The Mapset sample picked: its name and the lane row that plays it.
    mapset_selected: Option<(String, usize)>,
    /// The picked sample's preview: its name, and its length and outline once the backend answers.
    preview: Option<(String, Option<SampleOutline>)>,
    /// The instrument tag chip that is on, the sample Find similar sound started from (its path in
    /// the tab's folder) and the fingerprint index both read.
    tag: Option<&'static str>,
    similar_to: Option<String>,
    fingerprints: Option<SampleFingerprintCache>,
    /// The sample row the arrow keys moved to (focused on the next frame), whether a sample row has
    /// the keyboard (the timeline then leaves Up, Down and Enter to it), and an Enter to use it.
    focus_next: Option<String>,
    pub row_focused: bool,
    assign: bool,
}

/// `previewLength`: v3's "0.21 s".
pub fn preview_length(ms: f64) -> String {
    format!("{} s", crate::node_graph::fixed(ms / 1000.0, 2))
}

/// `outlineBars`: one bar per peak in a box `peaks.len()` wide and 1 high, centred on the middle
/// line and never thinner than a hairline (x, y, width, height).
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

/// A picked sample: a Mapset lane row, or a file under the library root.
#[derive(Clone)]
enum Source {
    Lane(usize),
    Library(PathBuf, PathBuf),
}

impl Source {
    fn preview(&self) -> PreviewSource {
        match self {
            Source::Lane(row) => PreviewSource::Lane { row: *row },
            Source::Library(root, path) => PreviewSource::Library { location: Location::new(root.clone(), path.clone()) },
        }
    }
}

/// Plays a sample and reads its length and outline for the preview (Tauri's `audition` and
/// `requestSamplePreview`); without an answer the preview shows the name alone.
fn pick(app: &mut Application, state: &mut Browser, name: String, source: Source) {
    match &source {
        Source::Lane(row) => {
            if let Some(lane) = app.document().and_then(|d| d.composer.lanes.get(*row).cloned()) {
                app.audition(&lane);
            }
        }
        Source::Library(root, path) => {
            if let Err(error) = Location::new(root.clone(), path.clone()).sample(Some(root)).and_then(|s| app.audition_sample_file(&s)) {
                app.set_error(Some(error));
            }
        }
    }
    let outline = sample_outline(app, source.preview()).ok();
    state.preview = Some((name, outline));
}

/// The preview (name, length, outline, Play) and the actions under the list: + Add as lane and
/// Use in the active lane (Tauri `BrowserPreview.svelte`).
fn preview_and_actions(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser) {
    let p = &crate::theme::palette();
    let busy = app.is_busy();
    let library = state.tab == Tab::Library;
    let root = app.preferences().hitsound_library.clone();
    // The source the actions use: the library file, or the Mapset sample and its lane row.
    let picked: Option<Source> = if library {
        state.selected.clone().zip(root.clone()).map(|(path, root)| Source::Library(root, path))
    } else {
        state.mapset_selected.as_ref().map(|(_, row)| Source::Lane(*row))
    };
    // The picked sample's path in the tab's folder, for Find similar sound.
    let picked_path = if library { state.selected.as_ref().map(|p| rel_path(p)) } else { state.mapset_selected.as_ref().map(|s| s.0.clone()) };
    // Drawn bottom up, so the actions sit at the panel's foot as Tauri's do.
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
    ui.add_space(8.0);
    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
    let full = ui.available_width();
    let map = app.document().map(|d| d.path.clone());
    let active = scene.and_then(|s| s.lanes.get(app.active_lane()));
    // The lane Use replaces, by the name its header shows (Tauri `laneTitle`: "Soft Normal").
    let target = active.filter(|l| l.can_replace && !busy).map(|l| {
        let sound = crate::lanes::lane_sound(&l.name, l.group, l.index, l.family.as_deref());
        let title = match l.group {
            Some(group) => format!("{}{} {}", group[..1].to_uppercase(), &group[1..], sound.name),
            None => sound.name,
        };
        (l.source_key.clone(), title)
    });
    let label = target.as_ref().map_or_else(|| "Use in active lane".to_string(), |t| format!("Use in {}", t.1));
    let enter = std::mem::take(&mut state.assign);
    if (foot_button(ui, target.is_some() && picked.is_some(), &label, full).on_hover_text(&label).clicked() || (enter && target.is_some()))
        && let (Some((lane_key, _)), Some(map), Some(source)) = (target.clone(), map.clone(), picked.clone())
    {
        let assigned = match source {
            Source::Library(lib, path) => Location::new(lib.clone(), path).sample(Some(&lib)).and_then(|s| dawsu_application::presentation::assign_sample(app, &map, &lane_key, s, false)),
            Source::Lane(_) => {
                let sample = state.mapset_selected.as_ref().map(|s| PathBuf::from(&s.0)).unwrap_or_default();
                dawsu_application::presentation::assign_sample(app, &map, &lane_key, sample, true)
            }
        };
        if let Err(error) = assigned {
            app.set_error(Some(error));
        }
    }
    ui.horizontal(|ui| {
        let half = (full - 6.0) / 2.0;
        // A Mapset sample already has its lane, so Add is for library samples.
        let can_add = !busy && map.is_some() && library && state.selected.is_some();
        let add = foot_button(ui, can_add, "+ Add as lane", half);
        let add = if !library && state.mapset_selected.is_some() { add.on_disabled_hover_text("This sample's lane is already on the timeline") } else { add };
        if add.clicked()
            && let (Some(Source::Library(lib, path)), Some(map)) = (picked.clone(), map.clone())
            && let Err(error) = Location::new(lib.clone(), path).sample(Some(&lib)).and_then(|s| app.add_lane_from_file(&map, &s))
        {
            app.set_error(Some(error));
        }
        // Browse…: a sample file from disk for the active lane (Tauri `pick_sample`).
        if foot_button(ui, !busy && map.is_some(), "Browse…", half).on_hover_text("Pick a sample file for the active lane").clicked()
            && let (Some(map), Some(lane)) = (map.clone(), app.document().and_then(|d| d.composer.lanes.get(app.active_lane()).cloned()))
            && let Some(file) = rfd::FileDialog::new().add_filter("Sample", &["wav", "ogg", "mp3"]).pick_file()
            && let Err(error) = app.replace_lane_sample(&map, &lane, &file)
        {
            app.set_error(Some(error));
        }
    });
    ui.add_space(4.0);
    if let Some((name, outline)) = state.preview.clone() {
        ui.vertical(|ui| {
        ui.label(RichText::new(&name).size(12.0).strong());
        if let Some(outline) = &outline {
            ui.label(RichText::new(format!("Sample preview · {}", preview_length(outline.ms))).small().color(p.secondary));
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy && picked.is_some(), egui::Button::new("▶")).on_hover_text(format!("Play {name}")).clicked()
                && let Some(source) = picked.clone()
            {
                pick(app, state, name.clone(), source);
            }
            if ui.add_enabled(!busy && picked_path.is_some(), egui::Button::new("Find similar sound")).clicked() {
                state.similar_to = if state.similar_to == picked_path { None } else { picked_path.clone() };
            }
            let peaks: Vec<f64> = outline.as_ref().map(|o| o.peaks.iter().map(|v| f64::from(*v)).collect()).unwrap_or_default();
            let bars = outline_bars(&peaks);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::hover());
            if !bars.is_empty() {
                let (w, h) = (f64::from(rect.width()) / bars.len() as f64, f64::from(rect.height()));
                for (x, y, width, height) in bars {
                    let min = egui::pos2(rect.left() + (x * w) as f32, rect.top() + (y * h) as f32);
                    ui.painter().rect_filled(egui::Rect::from_min_size(min, egui::vec2(((width * w) as f32).max(1.0), (height * h) as f32)), 0.0, p.teal);
                }
            }
        });
        });
    }
    });
}

pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser) {
    let p = crate::theme::palette();
    ui.spacing_mut().item_spacing = egui::vec2(4.0, 6.0);
    ui.add_space(8.0);
    // The search field (black, with the search icon) and the mapset's and the library's folders.
    // Reserve 76 px for the two 28 px folder buttons, two 4 px gaps, and 12 px frame inner margin.
    ui.horizontal(|ui| {
        let search_w = (ui.available_width() - 76.0).max(96.0);
        egui::Frame::new().fill(crate::chrome::WELL).corner_radius(6).inner_margin(egui::Margin { left: 8, right: 4, top: 0, bottom: 0 }).show(ui, |ui| {
            ui.set_width(search_w);
            ui.set_height(30.0);
            ui.horizontal_centered(|ui| {
                if let Some(img) = crate::chrome::icon(ui.ctx(), "Search") {
                    ui.add(egui::Image::new((img.id(), egui::vec2(13.0, 13.0))).tint(p.muted));
                }
                ui.add(egui::TextEdit::singleline(&mut state.search).hint_text(RichText::new("Search samples").size(12.0)).frame(egui::Frame::NONE).font(egui::FontId::proportional(12.0)).desired_width((search_w - 22.0).max(72.0)));
            });
        });
        for (icon, folder, tip) in [("FolderOpen", dawsu_application::folders::Folder::Map, "Open mapset folder"), ("Folder", dawsu_application::folders::Folder::Library, "Open sample library folder")] {
            let btn = crate::chrome::icon_button(ui, icon, egui::vec2(28.0, 28.0), 15.0, egui::Color32::TRANSPARENT, p.selected, false, p.secondary);
            btn.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
            if btn.on_hover_text(tip).clicked() {
                let resolved = folder.resolve(app.document().map(|d| d.path.as_path()), app.preferences().hitsound_library.as_deref(), &dawsu_application::data_folder(), app.last_hitsound_only_export());
                if let Err(error) = resolved.and_then(|path| folder.open(&path)) {
                    app.set_error(Some(error));
                }
            }
        }
    });
    // Mapset and Library as Tauri's segmented control.
    egui::Frame::new().fill(p.chrome).corner_radius(6).inner_margin(2).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal(|ui| {
            let half = (ui.available_width() - 2.0) / 2.0;
            for (tab, label) in [(Tab::Mapset, "Mapset"), (Tab::Library, "Library")] {
                let on = state.tab == tab;
                let text = RichText::new(label).size(12.0).color(if on { p.accent } else { p.secondary });
                if ui.add(egui::Button::new(text).fill(if on { p.selected } else { egui::Color32::TRANSPARENT }).stroke(egui::Stroke::NONE).corner_radius(4).min_size(egui::vec2(half, 24.0))).clicked() && !on {
                    state.tab = tab;
                    // A similar search starts from a sample of one tab's folder, so another tab ends it.
                    state.similar_to = None;
                }
            }
        });
    });
    let search = state.search.to_lowercase();
    let matches = |name: &str| search.is_empty() || name.to_lowercase().contains(&search);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
        let chip = |ui: &mut egui::Ui, text: &str, on: bool| {
            let text = RichText::new(text).size(10.5).color(if on { p.accent } else { p.secondary });
            ui.add(egui::Button::new(text).fill(if on { p.selected } else { p.control }).stroke(egui::Stroke::NONE).corner_radius(3).min_size(egui::vec2(0.0, 20.0)))
        };
        for tag in BROWSER_TAGS {
            if chip(ui, tag, state.tag == Some(tag)).clicked() {
                state.tag = if state.tag == Some(tag) { None } else { Some(tag) };
            }
        }
        if let Some(similar) = state.similar_to.clone() {
            let name = similar.rsplit('/').next().unwrap_or(&similar).to_string();
            if chip(ui, &format!("Similar: {name} ×"), true).clicked() {
                state.similar_to = None;
            }
        }
    });
    ui.add_space(4.0);
    // Tauri's rows touch.
    ui.spacing_mut().item_spacing.y = 0.0;
    if state.tag.is_some() || state.similar_to.is_some() {
        semantic(ui, app, scene, state, &search);
        preview_and_actions(ui, app, scene, state);
        return;
    }
    match state.tab {
        Tab::Mapset => {
            let samples = scene.map(mapset_samples).unwrap_or_default();
            if samples.is_empty() {
                ui.label(RichText::new("No samples in this folder.").weak());
            }
            list_row(ui, Some("Folder"), 16.0, "Mapset samples", false, egui::Sense::hover());
            let mut picked = None;
            let shown: Vec<(String, usize)> = samples.into_iter().filter(|(s, _)| matches(s)).collect();
            let mut focused = None;
            egui::ScrollArea::vertical().id_salt("browser-mapset").max_height(list_max_height(ui.available_height(), state.preview.is_some())).show(ui, |ui| {
                for (i, (sample, row)) in shown.iter().enumerate() {
                    let selected = state.mapset_selected.as_ref().is_some_and(|s| s.0 == *sample);
                    let drag = SampleDrag { path: sample.clone(), library: false, root: None };
                    let r = sample_row(ui, selected, sample, drag, state.focus_next.as_deref() == Some(sample.as_str())).on_hover_text("Click to audition, or drag onto a lane");
                    if r.has_focus() {
                        focused = Some(i);
                    }
                    if r.clicked() {
                        picked = Some((sample.clone(), *row));
                    }
                }
            });
            state.row_focused = focused.is_some();
            if let Some((at, assign)) = row_keys(ui, shown.len(), focused) {
                let (sample, row) = shown[at].clone();
                state.focus_next = Some(sample.clone());
                state.assign = assign;
                if !assign || state.mapset_selected.as_ref().is_none_or(|s| s.0 != sample) {
                    picked = Some((sample, row));
                }
            } else if focused.is_some() {
                state.focus_next = None;
            }
            if let Some((sample, row)) = picked {
                state.mapset_selected = Some((sample.clone(), row));
                pick(app, state, sample, Source::Lane(row));
            }
        }
        Tab::Library => library(ui, app, state, &matches),
    }
    preview_and_actions(ui, app, scene, state);
}

/// A path in a sample folder as the index keeps it: `/` between folders.
fn rel_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The tagged or similar samples of the tab's folder (Tauri's semantic rows): each with its tag, or
/// how similar it is in percent; a Mapset tab lists only the samples its lanes play.
fn semantic(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser, search: &str) {
    let library = state.tab == Tab::Library;
    let root = if library { app.preferences().hitsound_library.clone() } else { app.document().and_then(|d| d.path.parent().map(Path::to_path_buf)) };
    let Some(root) = root else {
        ui.label(RichText::new("No library folder chosen yet.").weak());
        return;
    };
    let cache = state.fingerprints.get_or_insert_with(|| SampleFingerprintCache::new(dawsu_application::data_folder().join("sample-fingerprints")));
    cache.ensure_scan(root.clone());
    let (index, scanning) = cache.snapshot(&root);
    if scanning {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(180));
    }
    let Some(index) = index else {
        ui.label(RichText::new("Analyzing samples…").weak());
        return;
    };
    let result = index.query(state.tag, state.similar_to.as_deref(), Some(search), ROW_LIMIT);
    let mapset = scene.map(mapset_samples).unwrap_or_default();
    let mut picked = None;
    let mut shown = 0;
    let mut keys: Vec<(String, String, Option<usize>)> = Vec::new();
    let mut focused = None;
    egui::ScrollArea::vertical().id_salt("browser-semantic").max_height(list_max_height(ui.available_height(), state.preview.is_some())).show(ui, |ui| {
        for hit in &result.entries {
            let rel = rel_path(Path::new(&hit.rel_path));
            let row = mapset.iter().find(|(s, _)| *s == rel).map(|(_, r)| *r);
            if !library && row.is_none() {
                continue;
            }
            let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
            if !search.is_empty() && !name.to_lowercase().contains(search) {
                continue;
            }
            shown += 1;
            let selected = if library { state.selected.as_ref().is_some_and(|p| rel_path(p) == rel) } else { state.mapset_selected.as_ref().is_some_and(|s| s.0 == rel) };
            // `Math.round(similarity * 100)`.
            let badge = hit.similarity.map_or_else(|| hit.tag.clone(), |s| format!("{}%", (f64::from(s) * 100.0 + 0.5).floor()));
            ui.horizontal(|ui| {
                let drag = SampleDrag { path: rel.clone(), library, root: library.then(|| root.clone()) };
                let r = sample_row(ui, selected, &name, drag, state.focus_next.as_deref() == Some(rel.as_str())).on_hover_text(&rel);
                if r.has_focus() {
                    focused = Some(keys.len());
                }
                if r.clicked() {
                    picked = Some((rel.clone(), name.clone(), row));
                }
                ui.label(RichText::new(&badge).small().color(crate::theme::palette().secondary));
            });
            keys.push((rel.clone(), name.clone(), row));
        }
        if shown == 0 && !scanning {
            ui.label(RichText::new("No matching samples.").weak());
        }
    });
    state.row_focused = focused.is_some();
    if let Some((at, assign)) = row_keys(ui, keys.len(), focused) {
        let (rel, name, row) = keys[at].clone();
        state.focus_next = Some(rel.clone());
        state.assign = assign;
        picked = Some((rel, name, row));
    } else if focused.is_some() {
        state.focus_next = None;
    }
    if let Some((rel, name, row)) = picked {
        if let Some(row) = row.filter(|_| !library) {
            state.mapset_selected = Some((rel, row));
            pick(app, state, name, Source::Lane(row));
        } else {
            state.selected = Some(PathBuf::from(&rel));
            pick(app, state, name, Source::Library(root, PathBuf::from(rel)));
        }
    }
}

fn library(ui: &mut egui::Ui, app: &mut Application, state: &mut Browser, matches: &dyn Fn(&str) -> bool) {
    let Some(root) = app.preferences().hitsound_library.clone() else {
        ui.label(RichText::new("No hitsound library folder yet.").weak());
        if ui.button("Choose a library folder…").clicked()
            && let Some(folder) = rfd::FileDialog::new().set_title("Hitsound library").pick_folder()
        {
            app.update_preferences(|p| p.hitsound_library = Some(folder));
            app.save_preferences();
            state.listed.clear();
        }
        return;
    };
    ui.horizontal(|ui| {
        if ui.add_enabled(state.folder.parent().is_some(), egui::Button::new("⬆")).on_hover_text("Up a folder").clicked() {
            state.folder.pop();
        }
        let full_path = format!("{}", root.join(&state.folder).display());
        ui.add(egui::Label::new(RichText::new(&full_path).weak().small()).truncate()).on_hover_text(full_path);
    });
    let location = Location::new(root.clone(), state.folder.clone());
    let entries = state.listed.entry(state.folder.clone()).or_insert_with(|| {
        location.entries(Some(&root)).map(|mut list| {
            list.sort_by(|a, b| compare_entries((&a.0, a.1), (&b.0, b.1)));
            list
        })
    });
    let mut open = None;
    let mut picked: Option<(String, PathBuf)> = None;
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let mut focused = None;
    egui::ScrollArea::vertical().id_salt("browser-library").max_height(list_max_height(ui.available_height(), state.preview.is_some())).show(ui, |ui| match entries {
        Err(error) => {
            ui.label(RichText::new(error.as_str()).color(crate::theme::palette().error));
        }
        Ok(list) => {
            for (name, folder) in list.iter().filter(|(n, f)| *f || matches(n)) {
                let path = state.folder.join(name);
                if *folder {
                    if list_row(ui, Some("Folder"), 16.0, name, false, egui::Sense::click()).clicked() {
                        open = Some(path);
                    }
                    continue;
                }
                let rel = rel_path(&path);
                let drag = SampleDrag { path: rel.clone(), library: true, root: Some(root.clone()) };
                let r = sample_row(ui, state.selected.as_deref() == Some(path.as_path()), name, drag, state.focus_next.as_deref() == Some(rel.as_str()));
                if r.has_focus() {
                    focused = Some(files.len());
                }
                if r.clicked() {
                    picked = Some((name.clone(), path.clone()));
                }
                files.push((name.clone(), path));
            }
        }
    });
    if let Some(folder) = open {
        state.folder = folder;
    }
    state.row_focused = focused.is_some();
    if let Some((at, assign)) = row_keys(ui, files.len(), focused) {
        let (name, path) = files[at].clone();
        state.focus_next = Some(rel_path(&path));
        state.assign = assign;
        picked = Some((name, path));
    } else if focused.is_some() {
        state.focus_next = None;
    }
    if let Some((name, path)) = picked {
        state.selected = Some(path.clone());
        pick(app, state, name, Source::Library(root, path));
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
            let want: Vec<(f64, f64, f64, f64)> = x[1].as_array().unwrap().iter().map(|b| (b["x"].as_f64().unwrap(), b["y"].as_f64().unwrap(), b["width"].as_f64().unwrap(), b["height"].as_f64().unwrap())).collect();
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
        assert_eq!(drop_action(&library, lane), Some(SampleDrop::Library { lane: "file:kick.wav".into(), root: "E:/lib".into(), path: "kits/clap.wav".into() }));
        let a = SampleDrag { path: "a.wav".into(), library: false, root: None };
        assert_eq!(drop_action(&a, Some(("file:kick.wav", false))), None, "a slider-body lane keeps its sample");
        assert_eq!(drop_action(&a, None), None, "no lane under the drop");
        assert_eq!(drop_action(&SampleDrag { library: true, ..a }, lane), None);
    }

    /// Recorded from the original: `byFolderThenName` in ui/src/editor/helpers.js sorting these
    /// entries with Node (2026-11-30). Folders are the names without an extension here.
    #[test]
    fn entries_sort_as_the_js_does() {
        let want = ["Drums", "hats", "sfx", "(old) clap.wav", "808 kick.wav", "a.wav", "B.wav", "drum-hitnormal10.wav", "drum-hitnormal2.wav", "kick 2.wav", "kick.wav", "Kick.wav", "normal-hitwhistle.wav", "Normal-hitwhistle.wav", "sfx/boom.wav", "Snare.ogg", "snare.wav", "soft-hitclap.wav", "soft-hitclap2.wav", "zz.mp3"];
        let folder = |n: &str| ["Drums", "hats", "sfx"].contains(&n);
        let mut got: Vec<&str> = want.to_vec();
        got.reverse();
        got.sort_by(|a, b| compare_entries((a, folder(a)), (b, folder(b))));
        assert_eq!(got, want);
    }

    #[test]
    fn clamp_drag_chip_pos_keeps_chip_inside_all_four_viewport_edges() {
        let viewport = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1024.0, 640.0));
        let chip = egui::vec2(120.0, 24.0);

        // Interior position stays unchanged.
        assert_eq!(clamp_drag_chip_pos(egui::pos2(300.0, 200.0), chip, viewport), egui::pos2(300.0, 200.0));
        // Top-left edge clamps inside the 4 px inset margin.
        assert_eq!(clamp_drag_chip_pos(egui::pos2(-18.0, 1.0), chip, viewport), egui::pos2(4.0, 4.0));
        // Right edge (dragging from Right Zone) clamps X so chip stays within viewport.right() - 4.
        assert_eq!(clamp_drag_chip_pos(egui::pos2(980.0, 200.0), chip, viewport), egui::pos2(900.0, 200.0));
        // Bottom edge clamps Y so chip stays within viewport.bottom() - 4.
        assert_eq!(clamp_drag_chip_pos(egui::pos2(300.0, 630.0), chip, viewport), egui::pos2(300.0, 612.0));
        // Bottom-right corner clamps both X and Y simultaneously.
        assert_eq!(clamp_drag_chip_pos(egui::pos2(1015.0, 638.0), chip, viewport), egui::pos2(900.0, 612.0));

        // Oversized chip or tiny viewport never panics and pins cleanly to the inset origin.
        let tiny = egui::Rect::from_min_max(egui::pos2(10.0, 20.0), egui::pos2(50.0, 40.0));
        assert_eq!(clamp_drag_chip_pos(egui::pos2(100.0, 100.0), chip, tiny), egui::pos2(14.0, 24.0));
        let micro = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(4.0, 4.0));
        assert_eq!(clamp_drag_chip_pos(egui::pos2(10.0, 10.0), chip, micro), egui::pos2(0.0, 0.0));
    }

    #[test]
    fn list_max_height_never_drops_below_floor_on_short_windows() {
        assert_eq!(list_max_height(400.0, false), 320.0);
        assert_eq!(list_max_height(400.0, true), 200.0);
        assert_eq!(list_max_height(100.0, true), 60.0);
        assert_eq!(list_max_height(20.0, false), 60.0);
        assert_eq!(list_max_height(-10.0, true), 60.0);
    }

    #[test]
    fn browser_search_row_fits_narrow_and_standard_right_zone_widths() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        for panel_w in [220.0_f32, 230.0, 240.0] {
            let mut app = Application::headless();
            let mut browser = Browser::default();
            let mut panel_rect = egui::Rect::NOTHING;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let resp = egui::Panel::right(format!("test-browser-{panel_w}"))
                    .exact_size(panel_w)
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        show(ui, &mut app, None, &mut browser);
                    });
                panel_rect = resp.response.rect;
            });
            out.textures_delta.clear();
            assert!(
                panel_rect.width() <= panel_w + 0.5,
                "browser search row must not overflow a {panel_w} px Right Zone (got {:.2})",
                panel_rect.width()
            );
        }
    }
}
