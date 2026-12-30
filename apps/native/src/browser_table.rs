//! The browser's sortable, virtualized sample list, for the docked tab (adaptive rows) and the window
//! (40 px rows with star, slot and date). Each row shows a Cubase-style waveform thumbnail tinted
//! by its drum role, the pack, the role and a "+12 ms" mark for a hit that starts late.
//!
//! Smooth 60 Hz scrolling over thousands of samples (`ScrollArea::show_rows`), keyboard navigation
//! (`ArrowUp`/`ArrowDown`/`Space`/`Enter`/`F`) with viewport scroll clamping so focus never drops at
//! scroll edges, and `SampleDrag` drag-and-drop onto timeline lanes (docked tab only).

use crate::browser::wave_paint::{late_label, paint_wave, role_color};
use crate::browser::{SampleDrag, SampleDragBatch};
use dawsu_application::browser_query::{FileTags, sample_role};
use dawsu_application::media_facets::{FacetIndex, Role, RoleSource};
use dawsu_application::media_pool::{AudioCodec, MediaSampleEntry};
use dawsu_application::media_pool_query::{MediaQuery, MediaQueryRow, SortColumn, SortDirection};
use dawsu_application::media_pool_wave::{THUMB_MAX_SECONDS, ThumbCache};
use eframe::egui::{self, CornerRadius, FontId, RichText, Sense, Stroke};
use std::collections::HashMap;
use std::path::Path;

pub(crate) fn slot_name(label: &str, index: u32) -> String {
    let family = label.trim_end_matches(|c: char| c.is_ascii_digit());
    let sound = crate::lanes::lane_sound(label, family.split_once('-').map(|(set, _)| set), Some(index), Some(family));
    let set = sound.set.trim_end_matches(" · skin");
    if matches!(set, "Normal" | "Soft" | "Drum") && !sound.name.starts_with(set) { format!("{set} {}", sound.name) } else { sound.name }
}

/// Docked row height.
pub const ROW_HEIGHT: f32 = 35.0;
/// Window row height.
pub const WIDE_ROW_HEIGHT: f32 = 40.0;
const LENGTH_COL_W: f32 = 44.0;
const ROLE_COL_W: f32 = 52.0;
const SLOT_COL_W: f32 = 120.0;
const LATE_COL_W: f32 = 50.0;
const DATE_COL_W: f32 = 78.0;
const STAR_COL_W: f32 = 24.0;

#[derive(Clone, Copy)]
pub struct DragContext<'a> {
    pub is_external: bool,
    pub root: Option<&'a Path>,
}

/// What a row shows besides its file: facets, favorites, thumbnails, and optional drum-lane display names.
#[derive(Clone, Copy)]
pub struct RowData<'a> {
    pub attack: Option<(&'a dawsu_application::desktop_services::attack::AttackQuery, &'a dawsu_application::desktop_services::attack::AttackReport)>,
    pub adding: bool,
    pub facets: &'a FacetIndex,
    pub tags: &'a HashMap<String, FileTags>,
    /// Each row's role, as the query filtered it (by entry index).
    pub roles: &'a HashMap<usize, Role>,
    pub thumbs: Option<(&'a ThumbCache, &'a Path)>,
    /// Optional per-entry display name overrides (e.g. Drum lane name in Mapset Folder while in Drums mode).
    pub active_sample: Option<&'a str>,
    pub display_names: &'a HashMap<String, String>,
    /// Mapset location: which lane each file is on; a file without a line here has none and no hits.
    pub lane_names: Option<&'a HashMap<String, String>>,
}

pub enum TableEvent {
    Pick {
        idx: usize,
        ctrl: bool,
        shift: bool,
    },
    Assign(usize),
    TogglePlay,
    MoveFocus(usize),
    ToggleFavorite(usize),
    /// Right-click menu: add (`on`) or remove a user tag on the row (and the selection it is in).
    SetTag {
        idx: usize,
        tag: String,
        on: bool,
    },
    /// Right-click menu (Mapset location only): ask to delete the row / selection from the mapset.
    DeleteMapset(usize),
    FindUses(usize),
}

pub struct TableState<'a> {
    pub selected_key: Option<&'a str>,
    pub selected_keys: &'a [String],
    pub visible_picks: usize,
    pub drag_ctx: DragContext<'a>,
    pub is_mapset: bool,
    /// Keysounds hides the lanes: no delete from here.
    pub keysounds: bool,
    pub focus_next: &'a mut Option<String>,
    pub scroll_to_row: &'a mut Option<usize>,
    pub scroll_offset_y: &'a mut f32,
    pub viewport_h: &'a mut f32,
    /// Show the list from the top and take the keyboard off its rows; cleared once live rows show.
    pub to_top: &'a mut bool,
    /// False while newer rows are being built: these are only drawn.
    pub live: bool,
    pub row_focused: &'a mut bool,
    /// The window's layout: taller rows, star, slot and date columns, no drag payload (a drag
    /// cannot leave its OS window).
    pub wide: bool,
    pub data: RowData<'a>,
}

/// Formats milliseconds compactly for table cells and preview readouts (e.g. `0.42s`, `1.25s`).
pub fn format_compact_duration(ms: f64) -> String {
    let secs = if ms.is_finite() && ms > 0.0 { ms / 1000.0 } else { 0.0 };
    if secs >= 100.0 {
        format!("{secs:.0}s")
    } else if secs >= 10.0 {
        format!("{secs:.1}s")
    } else {
        format!("{secs:.2}s")
    }
}

/// A file's modified date as `2024-03-02` (UTC).
pub fn format_date(mtime_ms: i128) -> String {
    if mtime_ms <= 0 {
        return "—".into();
    }
    let days = (mtime_ms / 86_400_000) as i64;
    // Civil-from-days (Howard Hinnant), proleptic Gregorian.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn columns(wide: bool) -> Vec<(&'static str, f32, Option<SortColumn>)> {
    if wide {
        vec![
            ("Slot", SLOT_COL_W, None),
            ("Late", LATE_COL_W, None),
            ("Length", LENGTH_COL_W, Some(SortColumn::Length)),
            ("Date", DATE_COL_W, Some(SortColumn::Date)),
        ]
    } else {
        vec![("Length", LENGTH_COL_W, Some(SortColumn::Length))]
    }
}

/// Renders the sticky column headers and the virtualized rows.
pub fn show(
    ui: &mut egui::Ui,
    entries: &[MediaSampleEntry],
    rows: &[MediaQueryRow],
    query: &mut MediaQuery,
    max_height: f32,
    state: TableState<'_>,
) -> Option<TableEvent> {
    let p = crate::theme::palette();
    let table_id = ui.scope_id();
    let mut event = None;
    let avail_w = ui.available_width();
    let row_h = if state.wide {
        WIDE_ROW_HEIGHT
    } else if avail_w < 200. {
        32.
    } else if avail_w < 240. {
        28.
    } else {
        ROW_HEIGHT
    };
    let wave_w = if state.wide {
        120.0
    } else if avail_w < 230.0 {
        25.0
    } else {
        42.0
    };
    // The docked tab has no Role column: the waveform's color says the role, the name gets the room.
    let role_w = if state.wide { ROLE_COL_W + 4.0 } else { 0.0 };
    let right_cols: f32 = columns(state.wide).iter().map(|c| c.1 + 4.0).sum::<f32>() + role_w;
    let lead_w = wave_w + if state.wide { STAR_COL_W + 4.0 } else { 0.0 } + 10.0;
    let name_w = (avail_w - lead_w - right_cols - 12.0).max(60.0);

    ui.horizontal(|ui| {
        ui.set_height(22.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        if state.data.attack.is_some() {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(avail_w, 20.), Sense::hover());
            let y = rect.center().y;
            let x = rect.left() + if state.wide { STAR_COL_W + 8. } else { 6. };
            text_at(ui, "Best first".into(), crate::theme::semibold(11.), p.accent_text(), x, y, rect.right() - x - 112., false);
            text_at(ui, "Audible".into(), FontId::proportional(11.), p.muted, rect.right() - 108., y, 52., true);
            text_at(ui, "Match".into(), FontId::proportional(11.), p.muted, rect.right() - 50., y, 42., true);
            return;
        }
        let name_w = if state.wide {
            ui.add_space(lead_w - 4.);
            name_w
        } else {
            name_w + lead_w
        };
        if !state.wide && state.visible_picks > 1 {
            let shown = state.visible_picks;
            ui.add_sized(
                [name_w, 20.],
                egui::Label::new(RichText::new(format!("{shown} selected")).font(crate::theme::semibold(12.)).color(p.accent_text())).halign(egui::Align::Min),
            );
        } else if state.is_mapset && !state.wide {
            header_cell(ui, "Name", name_w, egui::Align::LEFT, Some(SortColumn::Name), query);
        } else {
            header_cell(ui, "Name", name_w * 0.5 - 2.0, egui::Align::LEFT, Some(SortColumn::Name), query);
            header_cell(ui, "Pack", name_w * 0.5 - 2.0, egui::Align::LEFT, Some(SortColumn::Folder), query);
        }
        if state.wide {
            header_cell(ui, "Role", ROLE_COL_W, egui::Align::LEFT, None, query);
        }
        for (title, w, col) in columns(state.wide) {
            header_cell(ui, title, w, egui::Align::RIGHT, col, query);
        }
    });
    let (sep_rect, _) = ui.allocate_exact_size(egui::vec2(avail_w, 1.0), Sense::hover());
    ui.painter().rect_filled(sep_rect, 0.0, p.border);
    ui.add_space(2.0);

    let list_h = (max_height - 26.0).max(56.0);
    let effective_vh = if *state.viewport_h > row_h { (*state.viewport_h).min(list_h) } else { list_h };
    let (space_pressed, enter_pressed) = ui.input(|i| {
        let plain = !(i.modifiers.ctrl || i.modifiers.alt || i.modifiers.shift || i.modifiers.command);
        (plain && i.key_pressed(egui::Key::Space), plain && i.key_pressed(egui::Key::Enter))
    });

    // Clamp scroll offset upfront when keyboard navigation moves outside the current viewport so
    // `show_rows` always builds the target row and `request_focus()` succeeds.
    if let Some(target_idx) = state.scroll_to_row.take() {
        let row_top = target_idx as f32 * row_h;
        let row_bottom = row_top + row_h;
        if row_top < *state.scroll_offset_y {
            *state.scroll_offset_y = row_top;
        } else if row_bottom > *state.scroll_offset_y + effective_vh {
            *state.scroll_offset_y = (row_bottom - effective_vh).max(0.0);
        }
    }

    let mut focused: Option<usize> = None;
    let mut scroll = egui::ScrollArea::vertical().id_salt("media-pool-table").max_height(list_h).auto_shrink([false, false]);
    if state.focus_next.is_some() {
        scroll = scroll.vertical_scroll_offset(*state.scroll_offset_y);
    }
    if *state.to_top {
        scroll = scroll.vertical_scroll_offset(0.0);
    }

    let output = ui
        .scope(|ui| {
            // Set vertical item_spacing to 0 BEFORE `show_rows` so ScrollArea's internal
            // `row_height_with_spacing` matches the row height exactly.
            ui.spacing_mut().item_spacing.y = 0.0;
            scroll.show_rows(ui, row_h, rows.len(), |ui, row_range| {
                for idx in row_range {
                    let row = &rows[idx];
                    // Rows always come with their entries; a stale row is skipped, never a panic.
                    let Some(entry) = entries.get(row.entry_index) else { continue };
                    let selected = state.selected_keys.iter().any(|k| k == &entry.rel_path) || state.selected_key == Some(entry.rel_path.as_str());
                    let want_focus = state.focus_next.as_deref() == Some(entry.rel_path.as_str());
                    let (resp, star_clicked) = sample_table_row(
                        ui,
                        table_id,
                        entry,
                        row,
                        &state.data,
                        RowLayout { name_w, wave_w, wide: state.wide, best: idx == 0 },
                        row_h,
                        selected,
                        state.selected_key == Some(entry.rel_path.as_str()),
                    );
                    // Route delivered keys by the same widget focus as egui buttons. Native
                    // window activation can arrive after the focused row receives Enter.
                    let mut has_focus = ui.memory(|m| m.has_focus(resp.id));
                    if *state.to_top && has_focus {
                        resp.surrender_focus();
                        has_focus = false;
                    }
                    if !state.live {
                        if has_focus {
                            focused = Some(idx);
                        }
                        continue;
                    }
                    if !state.wide {
                        set_drag_payload(ui, table_id, &resp, entry, entries, rows, &state);
                    }
                    let primary_click = resp.clicked_by(egui::PointerButton::Primary) && !space_pressed && !enter_pressed;
                    if want_focus || primary_click {
                        resp.request_focus();
                    }
                    if has_focus || want_focus || primary_click {
                        ui.memory_mut(|m| {
                            m.set_focus_lock_filter(resp.id, egui::EventFilter { vertical_arrows: true, ..Default::default() });
                        });
                        focused = Some(idx);
                    }
                    let mut menu_action = None;
                    resp.context_menu(|ui| menu_action = tag_menu(ui, table_id, entry, &state.data, state.is_mapset, state.keysounds));
                    if let Some(RowMenuAction::SetTag(tag, on)) = menu_action {
                        event = Some(TableEvent::SetTag { idx, tag, on });
                    } else if matches!(menu_action, Some(RowMenuAction::FindUses)) {
                        event = Some(TableEvent::FindUses(idx));
                    } else if matches!(menu_action, Some(RowMenuAction::DeleteMapset)) {
                        event = Some(TableEvent::DeleteMapset(idx));
                    } else if star_clicked {
                        event = Some(TableEvent::ToggleFavorite(idx));
                    } else if resp.double_clicked() && state.selected_key == Some(entry.rel_path.as_str()) {
                        // Only on the row the first click picked: the list may have changed between them.
                        event = Some(TableEvent::Assign(idx));
                    } else if primary_click {
                        let (ctrl, shift) = ui.input(|i| (i.modifiers.command || i.modifiers.ctrl, i.modifiers.shift));
                        event = Some(TableEvent::Pick { idx, ctrl, shift });
                    }
                }
            })
        })
        .inner;
    *state.scroll_offset_y = output.state.clamped_offset().y;
    *state.viewport_h = output.inner_rect.height();
    *state.row_focused = focused.is_some();
    *state.focus_next = None;
    if state.live {
        *state.to_top = false;
    }

    if let Some(at) = focused {
        // Consume plain navigation/action keys so egui's built-in directional focus traversal
        // never escapes the virtualized ScrollArea into the Previewer below.
        let (enter_hit, space_hit, down_hit, up_hit, f_hit) = ui.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Space),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::F),
            )
        });
        let next = if down_hit && at + 1 < rows.len() {
            Some(at + 1)
        } else if up_hit && at > 0 {
            Some(at - 1)
        } else {
            None
        };
        if event.is_none() && state.live {
            if enter_hit {
                event = Some(TableEvent::Assign(at));
            } else if space_hit {
                event = Some(TableEvent::TogglePlay);
            } else if f_hit {
                event = Some(TableEvent::ToggleFavorite(at));
            } else if let Some(next) = next
                && let Some(next_entry) = entries.get(rows[next].entry_index)
            {
                let next_key = next_entry.rel_path.as_str();
                ui.memory_mut(|m| m.request_focus(row_id(table_id, next_key)));
                *state.focus_next = Some(next_key.to_string());
                *state.scroll_to_row = Some(next);
                event = Some(TableEvent::MoveFocus(next));
            }
        }
    }
    event
}

enum RowMenuAction {
    FindUses,
    SetTag(String, bool),
    DeleteMapset,
}

/// A row's right-click menu: a field to add a new tag, one-click buttons for this place's other
/// tags, a Remove button for each tag the row has, and (in Mapset only) "Delete from mapset…".
fn tag_menu(ui: &mut egui::Ui, table_id: egui::Id, entry: &MediaSampleEntry, data: &RowData<'_>, is_mapset: bool, keysounds: bool) -> Option<RowMenuAction> {
    let draft_id = table_id.with("tag-draft");
    if ui.button("Find where I used this sound").clicked() {
        ui.close();
        return Some(RowMenuAction::FindUses);
    }
    ui.separator();
    let mut draft: String = ui.data_mut(|d| d.get_temp(draft_id)).unwrap_or_default();
    let mut out = None;
    let title = ui.label(RichText::new("Add tag").strong());
    ui.horizontal(|ui| {
        let edit = ui.add(egui::TextEdit::singleline(&mut draft).hint_text("Punchy").desired_width(140.0).id(table_id.with("tag-field"))).labelled_by(title.id);
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let has_name = !draft.trim().is_empty();
        if (crate::controls::add_enabled(ui, has_name, egui::Button::new("Add")).clicked() || enter) && has_name {
            out = Some(RowMenuAction::SetTag(draft.trim().to_string(), true));
        }
    });
    let own = data.tags.get(&entry.rel_path).map(|t| &t.tags);
    let mut others: std::collections::BTreeSet<&String> = data.tags.values().flat_map(|t| t.tags.iter()).collect();
    others.retain(|t| !own.is_some_and(|o| o.contains(*t)));
    for tag in others.into_iter().take(8) {
        if ui.button(format!("Tag \"{tag}\"")).clicked() {
            out = Some(RowMenuAction::SetTag(tag.clone(), true));
        }
    }
    if let Some(own) = own.filter(|o| !o.is_empty()) {
        ui.separator();
        for tag in own {
            if ui.button(format!("Remove tag \"{tag}\"")).clicked() {
                out = Some(RowMenuAction::SetTag(tag.clone(), false));
            }
        }
    }
    if is_mapset {
        ui.separator();
        let p = crate::theme::palette();
        let delete = crate::controls::add_enabled(
            ui,
            !keysounds,
            egui::Button::new(RichText::new("Delete from mapset…").color(crate::schemes::text_on(p.error, p.control))),
        );
        if delete.on_disabled_hover_text(crate::browser::KEYSOUNDS_NO_DELETE).clicked() {
            out = Some(RowMenuAction::DeleteMapset);
        }
    }
    if out.is_some() {
        draft.clear();
        ui.close();
    }
    ui.data_mut(|d| d.insert_temp(draft_id, draft));
    out
}

#[cfg(test)]
thread_local!(pub(crate) static BATCH_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

fn set_drag_payload(
    ui: &egui::Ui,
    table_id: egui::Id,
    resp: &egui::Response,
    entry: &MediaSampleEntry,
    entries: &[MediaSampleEntry],
    rows: &[MediaQueryRow],
    state: &TableState<'_>,
) {
    // egui retains the payload until release. Build it once, never for idle rows.
    if resp.drag_started() {
        let multi_drag = state.selected_keys.len() > 1 && state.selected_keys.iter().any(|k| k == &entry.rel_path);
        let root_buf = state.drag_ctx.is_external.then(|| state.drag_ctx.root.map(Path::to_path_buf)).flatten();
        let batch_items: Vec<SampleDrag> = if multi_drag {
            #[cfg(test)]
            BATCH_BUILDS.set(BATCH_BUILDS.get() + 1);
            let selected: std::collections::HashSet<_> = state.selected_keys.iter().collect();
            rows.iter()
                .filter_map(|r| entries.get(r.entry_index))
                .filter(|e| selected.contains(&e.rel_path))
                .map(|e| SampleDrag { path: e.rel_path.clone(), library: state.drag_ctx.is_external, root: root_buf.clone() })
                .collect()
        } else {
            Vec::new()
        };
        if batch_items.len() > 1 {
            resp.dnd_set_drag_payload(SampleDragBatch { items: batch_items });
        } else {
            resp.dnd_set_drag_payload(SampleDrag { path: entry.rel_path.clone(), library: state.drag_ctx.is_external, root: root_buf });
        }
    }
    if resp.dragged()
        && let Some(pos) = ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos()))
    {
        let label = match egui::DragAndDrop::payload::<SampleDragBatch>(ui.ctx()) {
            Some(batch) => format!("{} (+{} more)", entry.file_name, batch.items.len() - 1),
            None => entry.file_name.clone(),
        };
        crate::browser::paint_drag_chip(ui.ctx(), table_id, pos, label);
    }
}

fn header_cell(ui: &mut egui::Ui, title: &str, width: f32, align: egui::Align, col: Option<SortColumn>, query: &mut MediaQuery) {
    let p = crate::theme::palette();
    let active = col.is_some_and(|c| query.sort_column == c);
    let arrow_w = if active { 13.0 } else { 0.0 };
    let color = if active { p.accent_text_on(p.hover) } else { p.muted };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width.max(20.0), 20.0), if col.is_some() { Sense::click() } else { Sense::hover() });
    if resp.hovered() && col.is_some() {
        ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.hover);
    }
    let galley = ui.painter().layout_no_wrap(title.to_owned(), FontId::proportional(11.0), color);
    let x = match align {
        egui::Align::RIGHT => (rect.right() - galley.size().x - arrow_w - 2.0).max(rect.left()),
        _ => rect.left() + 4.0,
    };
    if active {
        let way = if query.sort_direction == SortDirection::Asc { crate::controls::Way::Up } else { crate::controls::Way::Down };
        crate::controls::paint_arrow(ui.painter(), egui::pos2(x + galley.size().x + 8.0, rect.center().y), way, color);
    }
    ui.painter().galley(egui::pos2(x, rect.center().y - galley.size().y * 0.5), galley, color);
    let Some(col) = col else { return };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    if resp.on_hover_text(format!("Sort by {title}")).clicked() {
        query.toggle_sort(col);
    }
}

fn row_id(table_id: egui::Id, key: &str) -> egui::Id {
    table_id.with(("media-pool-row", key))
}

#[derive(Clone, Copy)]
struct RowLayout {
    best: bool,
    name_w: f32,
    wave_w: f32,
    wide: bool,
}

#[allow(clippy::too_many_arguments)]
fn text_at(ui: &egui::Ui, text: String, font: FontId, color: egui::Color32, x: f32, y: f32, max_w: f32, right: bool) {
    let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(16.0));
    let g = ui.fonts_mut(|f| f.layout_job(job));
    let x = if right { x + max_w - g.size().x } else { x };
    ui.painter().galley(egui::pos2(x, y - g.size().y * 0.5), g, color);
}

/// One row. Returns the row's response and whether its star was clicked.
#[allow(clippy::too_many_arguments)]
fn sample_table_row(
    ui: &mut egui::Ui,
    table_id: egui::Id,
    entry: &MediaSampleEntry,
    row: &MediaQueryRow,
    data: &RowData<'_>,
    l: RowLayout,
    row_h: f32,
    selected: bool,
    primary: bool,
) -> (egui::Response, bool) {
    let p = crate::theme::palette();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), Sense::hover());
    let resp = ui.interact(rect, row_id(table_id, &entry.rel_path), Sense::click_and_drag());
    let row_rect = rect.shrink2(egui::vec2(0.0, 1.0));
    let picked = if primary { crate::ribbon::active_face(&p).0 } else { p.panel.lerp_to_gamma(p.accent_mark(), 0.14) };
    let side = match (selected, resp.hovered()) {
        (true, _) => crate::schemes::text_on(p.muted, picked),
        (_, true) => crate::schemes::text_on(p.muted, p.hover),
        _ => p.muted,
    };
    if selected {
        let border = if primary { Stroke::new(1., p.accent_mark().gamma_multiply(0.7)) } else { Stroke::NONE };
        ui.painter().rect(row_rect, crate::theme::RADIUS_SMALL, picked, border, egui::StrokeKind::Inside);
        let mut mark = row_rect.shrink2(egui::vec2(1., 4.));
        mark.set_width(3.);
        ui.painter().rect_filled(mark, crate::theme::RADIUS_MARK, p.accent_mark());
    } else if resp.hovered() {
        ui.painter().rect_filled(row_rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.hover);
    }

    if data.active_sample.is_some_and(|name| name.eq_ignore_ascii_case(&entry.rel_path)) {
        ui.painter().rect_stroke(row_rect, crate::theme::RADIUS_SMALL, Stroke::new(1.5, p.accent_mark()), egui::StrokeKind::Inside);
    }
    let facets = data.facets.samples.get(row.entry_index);
    let role = match data.roles.get(&row.entry_index) {
        Some(&role) => role,
        None if facets.is_some() => sample_role(data.facets, row.entry_index, entry, None),
        None => Role::Other,
    };
    let tint = if l.wide {
        role_color(role)
    } else if selected {
        p.accent_text_on(picked)
    } else {
        p.muted.lerp_to_gamma(p.accent_mark(), 0.25)
    };
    let file_tags = data.tags.get(&entry.rel_path);
    let mut x = rect.left() + 4.0;

    let mut star_clicked = false;
    if l.wide {
        let fav = file_tags.is_some_and(|t| t.favorite);
        let star_rect = egui::Rect::from_center_size(egui::pos2(x + STAR_COL_W * 0.5, rect.center().y), egui::vec2(STAR_COL_W, STAR_COL_W));
        let star = ui.interact(star_rect, row_id(table_id, &entry.rel_path).with("star"), Sense::click());
        let (glyph, color) = if fav { ("★", p.warning) } else { ("☆", p.disabled) };
        text_at(ui, glyph.into(), FontId::proportional(13.0), color, star_rect.left() + 3.0, rect.center().y, STAR_COL_W, false);
        star.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, fav, "Favorite"));
        star_clicked = star.on_hover_text("Favorite (F)").clicked();
        x += STAR_COL_W + 4.0;
    }

    let thumb = data.thumbs.and_then(|(cache, root)| {
        let got = cache.get(root, entry);
        if got.is_none() && entry.size_bytes > 0 {
            cache.request(root, entry);
        }
        got
    });
    let late = thumb.as_ref().and_then(|t| late_label(t.attack));
    // Name, and the pack (with the slot in the docked tab) under it.
    let pack = facets.and_then(|f| data.facets.packs.get(f.pack));
    let slot = facets.and_then(|f| f.slot).map(|s| s.label());
    let drum_label = data.display_names.get(&entry.rel_path).map(String::as_str);
    let lane = data.lane_names.map(|names| names.get(&entry.rel_path).map_or("Unused here", String::as_str).to_owned());
    let name_color = if selected { p.text } else { p.secondary };
    if let Some((request, report)) = data.attack {
        let duration = report.matches.get(&row.entry_index);
        let y = rect.center().y;
        let end = rect.right() - 112.;
        let wave_w = ((end - x - 64.) * 0.45).clamp(0., 160.);
        let name_w = end - x - wave_w - 4.;
        let font = if l.best || primary { crate::theme::semibold(12.) } else { FontId::proportional(12.) };
        text_at(ui, drum_label.unwrap_or(&entry.file_name).to_owned(), font, name_color, x, y - if l.wide { 7. } else { 0. }, name_w, false);
        if l.wide {
            let sub = if drum_label.is_some() { entry.file_name.as_str() } else { lane.as_deref().unwrap_or_else(|| pack.map_or("", |p| p.name.as_str())) };
            text_at(ui, sub.to_owned(), FontId::proportional(10.5), side, x, y + 7., name_w, false);
        }
        if let Some(wave) = duration.filter(|_| wave_w >= 20.) {
            let plot = egui::Rect::from_min_size(egui::pos2(end - wave_w, rect.top() + 5.), egui::vec2(wave_w, row_h - 10.));
            crate::browser::attack::waveform(ui, plot, wave, request, false);
        }
        // Keep both measurements inside the actual scroll viewport, even with a scrollbar.
        let mut cells = ui.new_child(
            egui::UiBuilder::new().max_rect(rect.with_min_x(end).with_max_x(rect.right() - 8.)).layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        cells.spacing_mut().item_spacing.x = 6.;
        let color = if l.best { crate::schemes::text_on(p.play, if selected { picked } else { p.panel }) } else { name_color };
        let score = row.similarity.map_or_else(|| "—".into(), |v| format!("{:.0}%", f64::from(v) * 100.));
        let time = duration.map_or_else(|| "—".into(), |w| format!("{:.0} ms", w.duration_ms));
        for (text, width, tint) in [(score, 42., color), (time, 52., name_color)] {
            let label = egui::Label::new(RichText::new(text).font(FontId::monospace(11.)).color(tint)).selectable(false).sense(Sense::hover());
            cells.allocate_ui_with_layout(egui::vec2(width, row_h), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.set_min_width(width);
                ui.add(label);
            });
        }
    } else {
        let wave_rect = egui::Rect::from_min_size(egui::pos2(x, rect.top() + 4.0), egui::vec2(l.wave_w, row_h - 8.0));
        if l.wide {
            ui.painter().rect_filled(wave_rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.panel);
        }
        if let Some(t) = &thumb {
            paint_wave(ui.painter(), wave_rect.shrink2(egui::vec2(2.0, 1.0)), &t.wave, tint, 1.0);
        } else {
            let mid = wave_rect.center().y;
            ui.painter().line_segment([egui::pos2(wave_rect.left() + 2.0, mid), egui::pos2(wave_rect.right() - 2.0, mid)], Stroke::new(1.0, p.border));
        }
        x += l.wave_w + 6.0;

        if l.wide {
            text_at(ui, drum_label.unwrap_or(&entry.file_name).to_owned(), crate::theme::medium(12.), name_color, x, rect.center().y - 7., l.name_w, false);
            let sub = match (&lane, drum_label) {
                (_, Some(_)) => entry.file_name.clone(),
                (Some(lane), _) => lane.clone(),
                _ => pack.map_or_else(String::new, |p| p.name.clone()),
            };
            text_at(ui, sub, FontId::proportional(10.5), side, x, rect.center().y + 7., l.name_w, false);
        } else {
            let font = if primary { crate::theme::semibold(12.) } else { FontId::proportional(12.) };
            let short = facets.and_then(|f| f.slot).filter(|_| l.wave_w < 42.).map(|s| slot_name(&s.label(), s.index));
            let titled = drum_label.filter(|_| entry.title.is_some()).map(|name| format!("{name} - {}", entry.file_name));
            let label = titled.as_deref().or(drum_label).or(short.as_deref()).unwrap_or(&entry.file_name);
            let name = crate::browser_preview::fit(ui, label, &font, l.name_w);
            let lane = lane.as_ref().filter(|_| drum_label.is_none() && row_h >= ROW_HEIGHT);
            text_at(ui, name, font, name_color, x, rect.center().y - if lane.is_some() { 6. } else { 0. }, l.name_w, false);
            if let Some(lane) = lane {
                let small = FontId::proportional(10.);
                text_at(ui, crate::browser_preview::fit(ui, lane, &small, l.name_w), small, side, x, rect.center().y + 7., l.name_w, false);
            }
        }
        x += l.name_w + 4.0;

        // Role badge: filled for a sure role, outlined when the pack says "listen to check" or the
        // name is only a guess.
        let sure = facets.is_some_and(|f| f.role_source == RoleSource::Pack);
        if l.wide {
            let badge = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 8.0), egui::vec2(ROLE_COL_W - 4.0, 16.0));
            if sure {
                ui.painter().rect_filled(badge, crate::theme::radius_round(badge), tint.gamma_multiply(0.25));
            }
            ui.painter().rect_stroke(badge, crate::theme::radius_round(badge), Stroke::new(1.0, tint), egui::StrokeKind::Inside);
            text_at(ui, role.label().into(), FontId::proportional(10.5), tint, badge.left() + 6.0, badge.center().y, badge.width() - 8.0, false);
            x += ROLE_COL_W + 4.0;
        }

        if l.wide {
            text_at(ui, slot.clone().unwrap_or_else(|| "—".into()), FontId::monospace(10.5), side, x, rect.center().y, SLOT_COL_W, false);
            x += SLOT_COL_W + 4.0;
            text_at(ui, late.clone().unwrap_or_default(), FontId::monospace(10.5), p.warning, x, rect.center().y, LATE_COL_W, true);
            x += LATE_COL_W + 4.0;
        }
        let len_text = match row.similarity {
            Some(sim) => format!("{}%", (f64::from(sim) * 100.0 + 0.5).floor()),
            None => format_compact_duration(entry.duration_ms),
        };
        let len_color = if selected {
            p.accent_text_on(picked)
        } else if !l.wide && late.is_some() {
            p.muted.lerp_to_gamma(p.warning, 0.4)
        } else {
            p.muted
        };
        text_at(ui, len_text, FontId::monospace(10.5), len_color, x, rect.center().y, LENGTH_COL_W, true);
        x += LENGTH_COL_W + 4.0;
        if l.wide {
            text_at(ui, format_date(entry.mtime_ms), FontId::monospace(10.5), side, x, rect.center().y, DATE_COL_W, true);
        }
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, drum_label.unwrap_or(&entry.file_name)));
    let mut tip = match drum_label {
        Some(label) => format!("{label} ({})\n{}", entry.rel_path, role.label()),
        None => format!("{}\n{}", entry.rel_path, role.label()),
    };
    if let Some(lane) = &lane {
        tip.push_str(&format!("\n{lane}"));
    }
    if let Some(late) = &late {
        tip.push_str(&format!("\nStarts {late} late: the hit sounds after the beat. \"Start at hit\" cuts the silence when it goes into the map."));
    }
    match facets.map(|f| f.role_source) {
        Some(RoleSource::PackListen) => tip.push_str("\nRole from the pack's guide: listen to check."),
        Some(RoleSource::FileName) => tip.push_str("\nRole guessed from the file name."),
        _ => {}
    }
    if entry.duration_ms > (THUMB_MAX_SECONDS * 1000) as f64 {
        tip.push_str(&format!("\nThe waveform shows the first {THUMB_MAX_SECONDS} s."));
    }
    if entry.codec == AudioCodec::Flac {
        tip.push_str("\nFLAC converts to WAV.");
    }
    tip.push_str(if data.adding {
        "\nClick to preview. Double-click or Enter adds this sound as a new lane."
    } else {
        "\nClick to preview. Double-click or Enter puts it on the active lane."
    });
    (resp.on_hover_text(RichText::new(tip).size(11.0)), star_clicked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_compact_duration() {
        assert_eq!(format_compact_duration(0.0), "0.00s");
        assert_eq!(format_compact_duration(420.0), "0.42s");
        assert_eq!(format_compact_duration(1_250.0), "1.25s");
        assert_eq!(format_compact_duration(12_340.0), "12.3s");
    }

    #[test]
    fn formats_dates_as_utc_days() {
        assert_eq!(format_date(0), "—");
        assert_eq!(format_date(1_709_337_600_000), "2024-03-02");
        assert_eq!(format_date(951_782_400_000), "2000-02-29");
    }
}
