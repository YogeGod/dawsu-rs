//! Sortable, virtualized `Name | Length | Rate` sample result table for the Media tab.
//!
//! Handles smooth 60 Hz scrolling over thousands of samples (`ScrollArea::show_rows`), keyboard
//! navigation (`ArrowUp`/`ArrowDown`/`Space`/`Enter`) with viewport scroll clamping so focus
//! never drops at scroll edges, and `SampleDrag` drag-and-drop onto timeline lanes.

use crate::browser::SampleDrag;
use dawsu_application::media_pool::AudioCodec;
use dawsu_application::media_pool_query::{MediaQuery, SortColumn, SortDirection};
use eframe::egui::{self, CornerRadius, FontId, RichText, Sense, Stroke};

pub const ROW_HEIGHT: f32 = 28.0;
const LENGTH_COL_W: f32 = 44.0;
const RATE_COL_W: f32 = 50.0;

pub struct TableRow<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub duration_ms: f64,
    pub sample_rate: u32,
    pub bit_depth: Option<u16>,
    pub channels: u16,
    pub codec: AudioCodec,
    pub lane_row: Option<usize>,
    pub drag: SampleDrag,
    pub similarity: Option<f32>,
}

pub enum TableEvent {
    Pick(usize),
    Assign(usize),
    TogglePlay,
    MoveFocus(usize),
}

pub struct TableState<'a> {
    pub selected_key: Option<&'a str>,
    pub focus_next: &'a mut Option<String>,
    pub scroll_to_row: &'a mut Option<usize>,
    pub scroll_offset_y: &'a mut f32,
    pub viewport_h: &'a mut f32,
    pub row_focused: &'a mut bool,
}

/// Formats milliseconds compactly for table cells and preview readouts (e.g. `0.42s`, `1.25s`).
pub fn format_compact_duration(ms: f64) -> String {
    let secs = if ms.is_finite() && ms > 0.0 {
        ms / 1000.0
    } else {
        0.0
    };
    if secs >= 100.0 {
        format!("{secs:.0}s")
    } else if secs >= 10.0 {
        format!("{secs:.1}s")
    } else {
        format!("{secs:.2}s")
    }
}

/// Formats sample rate compactly for narrow table cells (e.g. `48 kHz`, `44.1k`, `96 kHz`).
pub fn format_compact_rate(hz: u32) -> String {
    if hz == 0 {
        return "—".into();
    }
    if hz.is_multiple_of(1000) {
        format!("{} kHz", hz / 1000)
    } else {
        let khz = f64::from(hz) / 1000.0;
        format!("{khz:.1}k")
    }
}

/// Renders sticky `Name | Length | Rate` column headers + virtualized result rows.
pub fn show(
    ui: &mut egui::Ui,
    rows: &[TableRow<'_>],
    query: &mut MediaQuery,
    max_height: f32,
    state: TableState<'_>,
) -> Option<TableEvent> {
    let p = crate::theme::palette();
    let table_id = ui.scope_id();
    let mut event = None;
    let avail_w = ui.available_width().max(180.0);
    let name_w = (avail_w - LENGTH_COL_W - RATE_COL_W - 12.0).max(72.0);

    // Sticky sortable header row
    ui.horizontal(|ui| {
        ui.set_height(22.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        header_cell(
            ui,
            "Name",
            name_w,
            egui::Align::LEFT,
            SortColumn::Name,
            query,
        );
        header_cell(
            ui,
            "Length",
            LENGTH_COL_W,
            egui::Align::RIGHT,
            SortColumn::Length,
            query,
        );
        header_cell(
            ui,
            "Rate",
            RATE_COL_W,
            egui::Align::RIGHT,
            SortColumn::Rate,
            query,
        );
    });
    let (sep_rect, _) = ui.allocate_exact_size(egui::vec2(avail_w, 1.0), Sense::hover());
    ui.painter().rect_filled(sep_rect, 0.0, p.border);
    ui.add_space(2.0);

    let list_h = (max_height - 26.0).max(56.0);
    let effective_vh = if *state.viewport_h > ROW_HEIGHT {
        (*state.viewport_h).min(list_h)
    } else {
        list_h
    };
    let (space_pressed, enter_pressed) = ui.input(|i| {
        let plain = !(i.modifiers.ctrl || i.modifiers.alt || i.modifiers.shift || i.modifiers.command);
        (
            plain && i.key_pressed(egui::Key::Space),
            plain && i.key_pressed(egui::Key::Enter),
        )
    });

    // Clamp scroll offset upfront when keyboard navigation moves outside the current viewport so
    // `show_rows` always builds the target row and `request_focus()` succeeds.
    if let Some(target_idx) = state.scroll_to_row.take() {
        let row_top = target_idx as f32 * ROW_HEIGHT;
        let row_bottom = row_top + ROW_HEIGHT;
        if row_top < *state.scroll_offset_y {
            *state.scroll_offset_y = row_top;
        } else if row_bottom > *state.scroll_offset_y + effective_vh {
            *state.scroll_offset_y = (row_bottom - effective_vh).max(0.0);
        }
    }

    let mut focused: Option<usize> = None;
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("media-pool-table")
        .max_height(list_h)
        .auto_shrink([false, false]);
    if state.focus_next.is_some() {
        scroll = scroll.vertical_scroll_offset(*state.scroll_offset_y);
    }

    let output = ui
        .scope(|ui| {
            // Set vertical item_spacing to 0 BEFORE `show_rows` so ScrollArea's internal
            // `row_height_with_spacing` matches `ROW_HEIGHT` exactly.
            ui.spacing_mut().item_spacing.y = 0.0;
            scroll.show_rows(ui, ROW_HEIGHT, rows.len(), |ui, row_range| {
                for idx in row_range {
                    let item = &rows[idx];
                    let selected = state.selected_key == Some(item.key);
                    let want_focus = state.focus_next.as_deref() == Some(item.key);
                    let resp = sample_table_row(ui, table_id, item, name_w, selected);
                    resp.dnd_set_drag_payload(item.drag.clone());
                    if resp.dragged()
                        && let Some(pos) = ui.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos()))
                    {
                        let p = crate::theme::palette();
                        let painter = ui.ctx().layer_painter(egui::LayerId::new(
                            egui::Order::Tooltip,
                            table_id.with("sample-drag-chip"),
                        ));
                        let galley = painter.layout_no_wrap(
                            item.name.to_string(),
                            egui::FontId::proportional(11.5),
                            p.text,
                        );
                        let box_rect = egui::Rect::from_min_size(
                            pos + egui::vec2(14.0, 10.0),
                            galley.size() + egui::vec2(14.0, 8.0),
                        );
                        painter.rect(
                            box_rect,
                            4.0,
                            p.chrome,
                            egui::Stroke::new(1.0, p.accent),
                            egui::StrokeKind::Inside,
                        );
                        painter.galley(box_rect.min + egui::vec2(7.0, 4.0), galley, p.text);
                    }

                    let primary_click = resp.clicked_by(egui::PointerButton::Primary)
                        && !space_pressed
                        && !enter_pressed;
                    if want_focus || primary_click {
                        resp.request_focus();
                    }
                    if resp.has_focus() || want_focus || primary_click {
                        ui.memory_mut(|m| {
                            m.set_focus_lock_filter(
                                resp.id,
                                egui::EventFilter {
                                    vertical_arrows: true,
                                    ..Default::default()
                                },
                            );
                        });
                        focused = Some(idx);
                    }
                    if resp.double_clicked() {
                        event = Some(TableEvent::Assign(idx));
                    } else if primary_click {
                        event = Some(TableEvent::Pick(idx));
                    }
                }
            })
        })
        .inner;
    *state.scroll_offset_y = output.state.clamped_offset().y;
    *state.viewport_h = output.inner_rect.height();
    *state.row_focused = focused.is_some();
    *state.focus_next = None;

    if let Some(at) = focused {
        // Consume plain navigation/action keys so egui's built-in directional focus traversal
        // never escapes the virtualized ScrollArea into the Previewer below.
        let (enter_hit, space_hit, down_hit, up_hit) = ui.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Space),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
            )
        });
        if event.is_none() {
            if enter_hit {
                event = Some(TableEvent::Assign(at));
            } else if space_hit {
                event = Some(TableEvent::TogglePlay);
            } else if down_hit && at + 1 < rows.len() {
                let next = at + 1;
                let next_id = row_id(table_id, rows[next].key);
                ui.memory_mut(|m| m.request_focus(next_id));
                *state.focus_next = Some(rows[next].key.to_string());
                *state.scroll_to_row = Some(next);
                event = Some(TableEvent::MoveFocus(next));
            } else if up_hit && at > 0 {
                let prev = at - 1;
                let prev_id = row_id(table_id, rows[prev].key);
                ui.memory_mut(|m| m.request_focus(prev_id));
                *state.focus_next = Some(rows[prev].key.to_string());
                *state.scroll_to_row = Some(prev);
                event = Some(TableEvent::MoveFocus(prev));
            }
        }
    }

    event
}

fn header_cell(
    ui: &mut egui::Ui,
    title: &str,
    width: f32,
    align: egui::Align,
    col: SortColumn,
    query: &mut MediaQuery,
) {
    let p = crate::theme::palette();
    let active = query.sort_column == col;
    let arrow = if active {
        match query.sort_direction {
            SortDirection::Asc => " ▲",
            SortDirection::Desc => " ▼",
        }
    } else {
        ""
    };
    let text = format!("{title}{arrow}");
    let color = if active { p.accent } else { p.muted };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 20.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(3), p.hover);
    }
    let galley = ui
        .painter()
        .layout_no_wrap(text, FontId::proportional(11.0), color);
    let x = match align {
        egui::Align::RIGHT => (rect.right() - galley.size().x - 2.0).max(rect.left()),
        _ => rect.left() + 4.0,
    };
    ui.painter()
        .galley(egui::pos2(x, rect.center().y - galley.size().y * 0.5), galley, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    if resp.on_hover_text(format!("Sort by {title}")).clicked() {
        query.toggle_sort(col);
    }
}

fn row_id(table_id: egui::Id, key: &str) -> egui::Id {
    table_id.with(("media-pool-row", key))
}

fn sample_table_row(
    ui: &mut egui::Ui,
    table_id: egui::Id,
    item: &TableRow<'_>,
    name_w: f32,
    selected: bool,
) -> egui::Response {
    let p = crate::theme::palette();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
    let resp = ui.interact(rect, row_id(table_id, item.key), Sense::click_and_drag());

    let row_rect = rect.shrink2(egui::vec2(0.0, 1.0));
    if selected {
        let tint = egui::Color32::from_rgba_unmultiplied(
            p.accent.r(),
            p.accent.g(),
            p.accent.b(),
            36,
        );
        ui.painter().rect(
            row_rect,
            CornerRadius::same(4),
            tint,
            Stroke::new(1.0, p.accent),
            egui::StrokeKind::Inside,
        );
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(row_rect, CornerRadius::same(4), p.hover);
    }

    // Left: filename (truncated with ellipsis)
    let name_left = rect.left() + 6.0;
    let mut name_job = egui::text::LayoutJob::simple_singleline(
        item.name.to_string(),
        FontId::proportional(11.5),
        if selected { p.text } else { p.secondary },
    );
    name_job.wrap = egui::text::TextWrapping::truncate_at_width((name_w - 6.0).max(32.0));
    let name_galley = ui.fonts_mut(|f| f.layout_job(name_job));
    ui.painter().galley(
        egui::pos2(name_left, rect.center().y - name_galley.size().y * 0.5),
        name_galley,
        p.text,
    );

    // Middle: Length (or similarity % when Similar search is active)
    let len_text = match item.similarity {
        Some(sim) => format!("{}%", (f64::from(sim) * 100.0 + 0.5).floor()),
        None => format_compact_duration(item.duration_ms),
    };
    let len_galley = ui
        .painter()
        .layout_no_wrap(len_text, FontId::monospace(10.5), p.muted);
    let len_right = rect.right() - RATE_COL_W - 8.0;
    ui.painter().galley(
        egui::pos2(
            (len_right - len_galley.size().x).max(name_left + name_w),
            rect.center().y - len_galley.size().y * 0.5,
        ),
        len_galley,
        p.muted,
    );

    // Right: Sample rate
    let rate_text = format_compact_rate(item.sample_rate);
    let rate_galley = ui
        .painter()
        .layout_no_wrap(rate_text, FontId::monospace(10.5), p.muted);
    ui.painter().galley(
        egui::pos2(
            (rect.right() - rate_galley.size().x - 6.0).max(len_right + 2.0),
            rect.center().y - rate_galley.size().y * 0.5,
        ),
        rate_galley,
        p.muted,
    );

    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, item.name));
    let tip = if item.codec == AudioCodec::Flac {
        format!("{} · FLAC (preview only)", item.key)
    } else {
        format!("{} · Click to preview or drag onto a lane", item.key)
    };
    resp.on_hover_text(RichText::new(tip).size(11.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_compact_duration_and_sample_rates() {
        assert_eq!(format_compact_duration(0.0), "0.00s");
        assert_eq!(format_compact_duration(420.0), "0.42s");
        assert_eq!(format_compact_duration(1_250.0), "1.25s");
        assert_eq!(format_compact_duration(12_340.0), "12.3s");
        assert_eq!(format_compact_rate(48_000), "48 kHz");
        assert_eq!(format_compact_rate(44_100), "44.1k");
        assert_eq!(format_compact_rate(96_000), "96 kHz");
        assert_eq!(format_compact_rate(0), "—");
    }
}
