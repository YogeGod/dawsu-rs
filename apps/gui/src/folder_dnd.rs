//! Sample-set folder headers (Normal / Soft / Drum):
//! - Drag a folder header up or down past other sample-set folders (even tall expanded ones) to
//!   reorder folders in one non-dirty `Application::reorder_folders` undo step.
//! - `Alt`-click or right-click a folder header to tint it via the Cubase 8×2 color popover, move
//!   it up/down, color all lanes in the folder, or reset its color.

use crate::lanes::{HeaderRow, folder_name};
use crate::theme;
use crate::timeline::{Action, Lanes};
use crate::timeline_dnd::LaneDropGeometry;
use dawsu_application::Application;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, vec2};

/// A folder header press held, possibly dragging.
#[derive(Clone, Debug, PartialEq)]
pub struct FolderDrag {
    group: String,
    origin_y: f32,
    dragging: bool,
    /// Where it would land: insertion index among the shown folders, and the line's y.
    target: Option<(usize, f32)>,
}

/// Persistent state for a right-clicked sample-set folder context menu.
#[derive(Default)]
pub struct FolderMenuState {
    pub open: Option<(String, Pos2, u64)>,
}

impl FolderMenuState {
    pub fn open_at(&mut self, ctx: &egui::Context, group: String, at: Pos2) {
        self.open = Some((group, at, ctx.cumulative_frame_nr()));
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn close(&mut self) {
        self.open = None;
    }
}

/// The shown folders in order with their (top, bottom) y: a folder spans its header and lanes.
fn folder_spans(geom: &LaneDropGeometry, lanes: &Lanes) -> Vec<(String, f32, f32)> {
    let mut spans: Vec<(String, f32, f32)> = Vec::new();
    for (slot, header) in lanes.header.iter().enumerate() {
        let top = geom.rows_top + slot as f32 * geom.row_h;
        match header {
            HeaderRow::Folder { group, .. } => spans.push((group.clone(), top, top + geom.row_h)),
            // The lanes under the "Other lanes" divider belong to no folder.
            HeaderRow::Divider => break,
            HeaderRow::Lane(i) if lanes.rows.get(*i).is_some_and(|r| r.group.is_some()) => {
                if let Some(last) = spans.last_mut() {
                    last.2 = top + geom.row_h;
                }
            }
            _ => {}
        }
    }
    spans
}

/// Resolves the drop insertion index and indicator y when dragging folder `from` to `pointer_y`.
/// Snaps past tall expanded folders as soon as the pointer crosses their header row midpoint
/// (dragging down) or their bottom row midpoint (dragging up), so dragging past a 10-lane folder
/// feels immediate instead of requiring scrolling past its whole height.
pub fn resolve_folder_target(spans: &[(String, f32, f32)], from: usize, pointer_y: f32, row_h: f32) -> Option<(usize, f32)> {
    if spans.len() <= 1 || from >= spans.len() {
        return None;
    }
    let half = row_h * 0.5;
    let from_top = spans[from].1;
    let from_header_bottom = from_top + row_h;

    if pointer_y < from_top {
        // Dragging up: promote above the topmost folder whose bottom-row midpoint we crossed.
        let target = (0..from).find(|&i| pointer_y <= spans[i].2 - half)?;
        return Some((target, spans[target].1));
    }
    if pointer_y > from_header_bottom {
        // Dragging down: snap past the lowest folder whose header-row midpoint we crossed.
        let passed = ((from + 1)..spans.len()).rfind(|&i| pointer_y >= spans[i].1 + half)?;
        let insert_at = passed + 1;
        let line_y = spans.get(insert_at).map_or_else(|| spans[passed].2, |s| s.1);
        return Some((insert_at, line_y));
    }
    None
}

/// The folder order after moving `group` to insertion index `at` among `shown` (the folders
/// with no shown lanes keep their places after them, as `LaneLayout::normalise` lists them).
pub fn moved_order(shown: &[String], group: &str, at: usize) -> Vec<String> {
    let mut order: Vec<String> = shown.iter().filter(|g| *g != group).cloned().collect();
    let from = shown.iter().position(|g| g == group).unwrap_or(0);
    let at = if at > from { at - 1 } else { at };
    order.insert(at.min(order.len()), group.to_string());
    for g in ["normal", "soft", "drum"] {
        if !order.iter().any(|o| o == g) {
            order.push(g.to_string());
        }
    }
    order
}

pub fn shown_folder_order(lanes: &Lanes) -> Vec<String> {
    lanes
        .header
        .iter()
        .filter_map(|h| match h {
            HeaderRow::Folder { group, .. } => Some(group.clone()),
            _ => None,
        })
        .collect()
}

/// Starts, updates, paints and commits a folder-header drag. Returns true while it owns the pointer.
pub fn handle_folder_reorder(
    ui: &egui::Ui,
    geom: &LaneDropGeometry,
    lanes: &Lanes,
    state: &mut Option<FolderDrag>,
    enabled: bool,
    actions: &mut Vec<Action>,
) -> bool {
    if !enabled {
        *state = None;
        return false;
    }
    let (pos, pressed, released, down, esc, alt) = ui.input(|i| {
        (
            i.pointer.interact_pos().or(i.pointer.hover_pos()),
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.any_down(),
            i.key_pressed(egui::Key::Escape),
            i.modifiers.alt,
        )
    });
    if state.is_some() && esc {
        *state = None;
        return false;
    }
    if state.is_none()
        && pressed
        && !alt
        && let Some(p) = pos
        && geom.outer.contains(p)
        && p.x < geom.time_left
        && ui.ctx().layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background)
    {
        let slot = ((p.y - geom.rows_top) / geom.row_h).floor();
        if slot >= 0.0
            && let Some(HeaderRow::Folder { group, .. }) = lanes.header.get(slot as usize)
        {
            *state = Some(FolderDrag { group: group.clone(), origin_y: p.y, dragging: false, target: None });
        }
    }
    let Some(drag) = state.as_mut() else { return false };
    let spans = folder_spans(geom, lanes);
    if let Some(p) = pos {
        drag.dragging |= (p.y - drag.origin_y).abs() >= 4.0;
        if drag.dragging {
            let from = spans.iter().position(|s| s.0 == drag.group);
            drag.target = from.and_then(|f| resolve_folder_target(&spans, f, p.y, geom.row_h));
        }
    }
    let dragging = drag.dragging;
    if dragging {
        let p = crate::theme::palette();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("folder-reorder-line")));
        if let Some((_, top, _)) = spans.iter().find(|s| s.0 == drag.group) {
            let head = Rect::from_min_max(Pos2::new(geom.outer.left(), *top), Pos2::new(geom.time_left, *top + geom.row_h - 1.0));
            painter.rect_stroke(head, 0.0, Stroke::new(1.5, p.accent), egui::StrokeKind::Inside);
        }
        if let Some((_, y)) = drag.target {
            painter.hline(geom.outer.left()..=geom.outer.right(), y, Stroke::new(2.5, p.accent));
            painter.circle_filled(Pos2::new(geom.outer.left() + 4.0, y), 3.5, p.accent);
        }
        if let Some(cursor) = pos {
            let chip_text = format!("Moving {} folder", folder_name(&drag.group));
            let galley = painter.layout_no_wrap(chip_text, FontId::proportional(11.0), p.text);
            let chip_rect = Rect::from_min_size(Pos2::new(cursor.x + 12.0, cursor.y - 10.0), galley.size() + vec2(12.0, 6.0));
            painter.rect(chip_rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.panel, Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
            painter.galley(chip_rect.min + vec2(6.0, 3.0), galley, p.text);
        }
    }
    if released || !down {
        let finished = state.take().expect("checked above");
        if finished.dragging
            && let Some((at, _)) = finished.target
        {
            let shown: Vec<String> = spans.iter().map(|s| s.0.clone()).collect();
            actions.push(Action::ReorderFolders(moved_order(&shown, &finished.group, at)));
        }
    }
    dragging
}

/// Paints a single sample-set folder header row (optional custom tint, fold button, M/S, name,
/// count chip) and handles `Alt+click` (folder color popover) and right-click (folder menu).
#[expect(clippy::too_many_arguments, reason = "Folder header row painting from timeline::show")]
pub fn paint_folder_header(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect_left: f32,
    time_left: f32,
    top: f32,
    row_h: f32,
    lanes_data: &Lanes,
    group: &str,
    count: usize,
    actions: &mut Vec<Action>,
) {
    let p = crate::theme::palette();
    let mid = top + row_h / 2.0;
    let head = Rect::from_min_max(Pos2::new(rect_left, top), Pos2::new(time_left, top + row_h - 1.0));
    let folder_hex = lanes_data.folder_colours.get(group).map(String::as_str);
    let (head_fill, strip_col, fold_col) = if let Some(hex) = folder_hex {
        let shades = crate::colour::lane_shades(Some(hex));
        let h = crate::wave::hex_colour(&shades.header).unwrap_or(p.control);
        let s = crate::wave::hex_colour(&shades.strip).unwrap_or(p.accent);
        let t = crate::wave::hex_colour(&shades.tile).unwrap_or(p.disabled);
        (h, Some(s), t)
    } else {
        (p.control, None, p.disabled)
    };
    painter.rect_filled(head, 0.0, head_fill);
    if let Some(strip) = strip_col {
        painter.rect_filled(Rect::from_min_max(head.min, Pos2::new(head.left() + 4.0, head.bottom())), 0.0, strip);
    }

    let folded = !lanes_data.header.iter().any(|h| matches!(h, HeaderRow::Lane(j) if lanes_data.rows[*j].group == Some(group)));
    let fold = Rect::from_min_size(head.min, vec2(30.0, row_h - 1.0));
    let fold_resp = ui.interact(fold, ui.scope_id().with(("fold", group)), Sense::click());
    painter.rect_filled(fold, 0.0, if fold_resp.hovered() { p.muted } else { fold_col });
    if let Some(t) = crate::chrome::icon(ui.ctx(), if folded { "Folder" } else { "FolderOpen" }) {
        painter.image(t.id(), Rect::from_center_size(fold.center(), vec2(15.0, 15.0)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::BLACK);
    }
    let alt = ui.input(|i| i.modifiers.alt);
    if fold_resp
        .on_hover_text(format!("{} {} (Alt-click or Ctrl+Alt+wheel to color, drag to reorder)", if folded { "Show" } else { "Hide" }, folder_name(group)))
        .clicked()
    {
        if alt {
            actions.push(Action::FolderColor { group: group.to_owned(), at: fold.right_top() });
        } else {
            actions.push(Action::ToggleFolder(group.to_owned()));
        }
    }

    let keys: Vec<String> = lanes_data.rows.iter().filter(|r| r.group == Some(group)).flat_map(|r| r.keys.clone()).collect();
    let all_muted = lanes_data.rows.iter().filter(|r| r.group == Some(group)).all(|r| r.muted);
    let all_solo = lanes_data.rows.iter().filter(|r| r.group == Some(group)).all(|r| r.solo);
    let compact = time_left - rect_left < 170.0;
    let ms_side = if compact { 18.0 } else { (row_h - 8.0).clamp(18.0, 24.0) };
    let solo_x = rect_left + if compact { 54.0 } else { 62.0 };
    if folder_mute_solo(ui, Pos2::new(rect_left + 34.0, mid), ms_side, "M", all_muted, p.accent, &format!("Mute {}", folder_name(group)), ("folder-m", group)) {
        actions.push(Action::Mute(keys.clone()));
    }
    if folder_mute_solo(ui, Pos2::new(solo_x, mid), ms_side, "S", all_solo, p.warning, &format!("Solo {}", folder_name(group)), ("folder-s", group)) {
        actions.push(Action::Solo(keys));
    }

    // Label + count chip; the chip shows on hover (declutter, owner 2026-12-13).
    let label_left = rect_left + if compact { 74.0 } else { 92.0 };
    let count_text = count.to_string();
    let count_galley = painter.layout_no_wrap(count_text, FontId::proportional(11.0), p.muted);
    let chip_w = (count_galley.size().x + 12.0).max(20.0);
    let chip_rect = Rect::from_center_size(Pos2::new(time_left - 10.0 - chip_w * 0.5, mid), vec2(chip_w, 17.0));
    let show_count = ui.input(|i| i.pointer.hover_pos()).is_some_and(|h| head.contains(h));
    if show_count {
        painter.rect_filled(chip_rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.panel.gamma_multiply(0.85));
        painter.galley(Pos2::new(chip_rect.center().x - count_galley.size().x * 0.5, mid - count_galley.size().y * 0.5), count_galley, p.muted);
    }
    let name_max_x = if compact && !show_count { time_left - 2.0 } else { (chip_rect.left() - 6.0).max(label_left) };
    let name_painter = painter.with_clip_rect(Rect::from_min_max(Pos2::new(label_left, top), Pos2::new(name_max_x, top + row_h)));
    name_painter.text(Pos2::new(label_left, mid), Align2::LEFT_CENTER, folder_name(group), FontId::proportional(13.0), p.text);

    // Body area right of M/S: Alt+click opens folder color popover; right-click opens folder menu.
    let body_rect = Rect::from_min_max(Pos2::new(solo_x + ms_side + 2.0, top), Pos2::new(time_left, top + row_h - 1.0));
    let body_resp = ui.interact(body_rect, ui.scope_id().with(("folder-body", group)), Sense::click());
    if body_resp.clicked() && alt {
        let pos = ui.input(|i| i.pointer.interact_pos()).unwrap_or(body_rect.center());
        actions.push(Action::FolderColor { group: group.to_owned(), at: pos });
    } else if body_resp.secondary_clicked() {
        let pos = ui.input(|i| i.pointer.interact_pos()).unwrap_or(body_rect.center());
        actions.push(Action::FolderMenu { group: group.to_owned(), at: pos });
    }
}

/// Short Logic Pro-style sample-set label painted on the folder's timeline lane (`Normal`, `Soft`, `Drum`).
pub fn folder_lane_label(group: &str) -> &str {
    match group {
        "normal" => "Normal",
        "soft" => "Soft",
        "drum" => "Drum",
        other => other,
    }
}

/// Resolves the timeline background tint for a lane row: the lane's own colour (`8 %`, `16 %` when
/// active) wins; otherwise an uncoloured lane inside a coloured sample-set folder inherits a softer
/// folder tint (`5 %`, `10 %` when active).
pub fn resolved_lane_timeline_tint(row_colour: Option<&str>, group: Option<&str>, lanes_data: &Lanes, active: bool) -> Option<Color32> {
    if let Some(colour) = row_colour {
        return Some(crate::colour::colour32(colour, if active { 0x29 } else { 0x14 }));
    }
    let folder_hex = group.and_then(|g| lanes_data.folder_colours.get(g).map(String::as_str))?;
    Some(crate::colour::colour32(folder_hex, if active { 0x1A } else { 0x0D }))
}

/// Paints a folder's band across the timeline, neutral when the folder has no color. Its label is
/// pinned left, so it shows at any scroll, and clipped to the band.
pub fn paint_folder_timeline_lane(painter: &egui::Painter, time_left: f32, right: f32, top: f32, row_h: f32, lanes_data: &Lanes, group: &str) {
    if right <= time_left + 1.0 || row_h <= 1.0 {
        return;
    }
    let p = crate::theme::palette();
    let lane_rect = Rect::from_min_max(Pos2::new(time_left, top), Pos2::new(right, top + row_h));
    let lane_painter = painter.with_clip_rect(lane_rect);
    let folder_hex = lanes_data.folder_colours.get(group).map(String::as_str);

    let (pill_fill, pill_stroke, text_color) = if let Some(hex) = folder_hex {
        lane_painter.rect_filled(lane_rect, 0.0, crate::colour::colour32(hex, 0x24));
        let top_bar = Rect::from_min_max(lane_rect.left_top(), Pos2::new(lane_rect.right(), (lane_rect.top() + 2.0).min(lane_rect.bottom())));
        lane_painter.rect_filled(top_bar, 0.0, crate::colour::colour32(hex, 0x99));
        let left_bar = Rect::from_min_max(lane_rect.left_top(), Pos2::new((lane_rect.left() + 3.0).min(lane_rect.right()), lane_rect.bottom()));
        lane_painter.rect_filled(left_bar, 0.0, crate::colour::colour32(hex, 0xCC));
        (crate::colour::colour32(hex, 0x38), Stroke::new(1.0, crate::colour::colour32(hex, 0x99)), p.text)
    } else {
        lane_painter.rect_filled(lane_rect, 0.0, p.panel.gamma_multiply(0.55));
        let hairline = Stroke::new(1.0, p.border.gamma_multiply(0.75));
        lane_painter.hline(lane_rect.x_range(), lane_rect.top() + 0.5, hairline);
        lane_painter.hline(lane_rect.x_range(), lane_rect.bottom() - 0.5, hairline);
        (p.control.gamma_multiply(0.85), Stroke::new(1.0, p.border), p.secondary)
    };

    let mid = top + row_h * 0.5;
    let label = folder_lane_label(group);
    let galley = lane_painter.layout_no_wrap(label.to_owned(), crate::theme::semibold(11.0), text_color);
    let pill_h = (row_h - 8.0).clamp(14.0, 20.0);
    let pill_rect = Rect::from_min_size(Pos2::new(time_left + 10.0, mid - pill_h * 0.5), vec2(galley.size().x + 14.0, pill_h));
    lane_painter.rect(pill_rect, CornerRadius::same(crate::theme::RADIUS_SMALL), pill_fill, pill_stroke, egui::StrokeKind::Inside);
    lane_painter.galley(Pos2::new(pill_rect.center().x - galley.size().x * 0.5, mid - galley.size().y * 0.5), galley, text_color);
}

/// Cycles a sample-set folder's tint on `Ctrl+Alt+wheel` over its header row (`top..top + row_h`).
/// Returns `Some(next_colour)` when `header_wheel` landed on this folder header.
pub fn cycled_folder_color(header_wheel: Option<(f32, i32)>, top: f32, row_h: f32, lanes_data: &Lanes, group: &str) -> Option<Option<String>> {
    let (_, step) = header_wheel.filter(|(y, _)| (top..top + row_h).contains(y))?;
    let current = lanes_data.folder_colours.get(group).map(String::as_str);
    Some(crate::colour::cycle_lane_colour(current, step))
}

#[expect(clippy::too_many_arguments, reason = "compact M/S button")]
fn folder_mute_solo(ui: &mut egui::Ui, center_left: Pos2, side: f32, letter: &str, on: bool, active_col: Color32, tip: &str, id: (&str, &str)) -> bool {
    let p = theme::palette();
    let rect = Rect::from_min_size(Pos2::new(center_left.x, center_left.y - side * 0.5), vec2(side, side));
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    let fill = if on {
        active_col
    } else if resp.hovered() {
        p.hover
    } else {
        p.panel
    };
    let ink = if on { p.accent_ink } else { p.secondary };
    ui.painter().rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, FontId::proportional(11.0), ink);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tip));
    resp.on_hover_text(tip).clicked()
}

/// Renders the floating right-click menu for a sample-set folder (`Move up`, `Move down`,
/// `Folder color…`, `Color all lanes in folder…`, `Reset folder color`).
pub fn show_folder_menu(
    ctx: &egui::Context,
    app: &mut Application,
    lanes: &Lanes,
    state: &mut FolderMenuState,
    color_popover: &mut crate::color_popover::ColorPopoverState,
    dismiss: bool,
) {
    if dismiss {
        state.close();
        return;
    }
    let Some((group, anchor, opened_frame)) = state.open.clone() else {
        return;
    };
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.close();
        return;
    }
    let p = crate::theme::palette();
    let shown = shown_folder_order(lanes);
    let pos_idx = shown.iter().position(|g| g == &group);
    let can_up = pos_idx.is_some_and(|i| i > 0);
    let can_down = pos_idx.is_some_and(|i| i + 1 < shown.len());
    let has_color = lanes.folder_colours.contains_key(&group);
    let folder_lane_keys: Vec<String> = lanes.rows.iter().filter(|r| r.group == Some(group.as_str())).flat_map(|r| r.keys.clone()).collect();
    let busy = app.is_busy() || app.is_stroke_open();

    let screen = ctx.content_rect();
    let menu_w = 204.0;
    let menu_h = 152.0;
    let pos = Pos2::new(
        anchor.x.clamp(screen.left() + 8.0, (screen.right() - menu_w - 8.0).max(screen.left() + 8.0)),
        anchor.y.clamp(screen.top() + 8.0, (screen.bottom() - menu_h - 8.0).max(screen.top() + 8.0)),
    );
    let mut close = false;

    let area =
        egui::Area::new(egui::Id::unique("sample-folder-context-menu")).order(egui::Order::Foreground).fixed_pos(pos).interactable(true).show(ctx, |ui| {
            crate::theme::popover().show(ui, |ui| {
                crate::theme::menu(ui);
                ui.set_width(menu_w - 12.0);
                ui.label(RichText::new(format!("{} folder", folder_name(&group))).size(11.0).color(p.muted));
                ui.add_space(4.0);
                if menu_row(ui, !busy && can_up, "Move up").clicked() {
                    if let Some(i) = pos_idx {
                        let next = moved_order(&shown, &group, i - 1);
                        if let Err(err) = app.reorder_folders(next) {
                            app.set_error(Some(err));
                        }
                    }
                    close = true;
                }
                if menu_row(ui, !busy && can_down, "Move down").clicked() {
                    if let Some(i) = pos_idx {
                        let next = moved_order(&shown, &group, i + 2);
                        if let Err(err) = app.reorder_folders(next) {
                            app.set_error(Some(err));
                        }
                    }
                    close = true;
                }
                ui.separator();
                if menu_row(ui, !busy, "Folder color…").clicked() {
                    color_popover.open_at(
                        ctx,
                        anchor,
                        crate::color_popover::ColorTarget::SampleFolder {
                            group: group.clone(),
                            label: folder_name(&group).to_owned(),
                            current: lanes.folder_colours.get(&group).cloned(),
                        },
                    );
                    close = true;
                }
                if menu_row(ui, !busy && !folder_lane_keys.is_empty(), "Color all lanes in folder…").clicked() {
                    color_popover.open_at(
                        ctx,
                        anchor,
                        crate::color_popover::ColorTarget::HitsoundTracks {
                            keys: folder_lane_keys,
                            label: format!("{} lanes", folder_name(&group)),
                            current: None,
                        },
                    );
                    close = true;
                }
                if menu_row(ui, !busy && has_color, "Reset folder color").clicked() {
                    if let Err(err) = app.set_folder_color(&group, None) {
                        app.set_error(Some(err));
                    }
                    close = true;
                }
            });
        });

    if close {
        state.close();
        return;
    }

    if ctx.cumulative_frame_nr() > opened_frame {
        let outside = ctx.input(|i| {
            (i.pointer.primary_pressed() || i.pointer.secondary_pressed()) && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p))
        });
        if outside {
            state.close();
        }
    }
}

fn menu_row(ui: &mut egui::Ui, enabled: bool, label: &str) -> egui::Response {
    let p = crate::theme::palette();
    let btn = egui::Button::new(RichText::new(label).size(12.0).color(p.text))
        .fill(Color32::TRANSPARENT)
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
        .min_size(vec2(ui.available_width(), 24.0));
    crate::controls::add_enabled(ui, enabled, btn)
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/folder_dnd.rs"]
mod tests;
