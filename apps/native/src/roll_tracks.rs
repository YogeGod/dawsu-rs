//! Keysounds piano-roll side column: piano keyboard keys + track list with Alt-click
//! Track Color strip (`W3-Q2` Option A).

use crate::keysounds::{self as ks, RollAxis};
use crate::roll::{Ask, Frame, Roll};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke};
use serde_json::json;

const KEYS_W: f32 = 44.0;
const TRACK_H: f32 = 46.0;

/// The track list's line with no tracks yet. Worded like `ks::empty_roll_hint`: a plain click
/// in the roll places nothing in Select, so it names Draw (and its key) or the double-click.
fn no_tracks_hint(draw_key: Option<&str>) -> String {
    let draw = match draw_key.filter(|k| matches!(*k, "1" | "2" | "3" | "4")) {
        Some(key) => format!("Draw ({key})"),
        None => "Draw".to_string(),
    };
    format!("No keysound tracks yet. Add a track below, then double-click in the roll, or pick {draw}, to place notes.")
}

/// The lane column: the track list (matching `KeysoundTrackList.svelte`), then the 44 px keys.
pub(crate) fn show_side(ui: &mut egui::Ui, roll: &mut Roll, frame: &Frame, axis: &RollAxis, asks: &mut Vec<Ask>) {
    let p = &crate::theme::palette();
    let keys = Rect::from_min_max(Pos2::new(frame.side.right() - KEYS_W, frame.side.top()), frame.side.max);
    let list = Rect::from_min_max(frame.side.min, Pos2::new(keys.left(), frame.side.bottom()));
    let painter = ui.painter_at(frame.side);
    painter.rect_filled(frame.side, 0.0, p.panel);
    let (first, last) = ks::visible_rows(axis);
    let (primary_down, primary_pressed, pointer_pos, modifiers) =
        ui.input(|i| (i.pointer.primary_down(), i.pointer.primary_pressed(), i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()), i.modifiers));
    let ctrl = modifiers.ctrl || modifiers.command;
    let mut active_sidebar_pitch = None;
    for row in first..=last.max(0) as usize {
        let Some(&pitch) = axis.pitches.get(row) else { break };
        let y = keys.top() + row as f32 * roll.row_height() - axis.scroll_y as f32;
        let key = Rect::from_min_size(Pos2::new(keys.left(), y), egui::vec2(KEYS_W, roll.row_height() - 1.0));
        let held = roll.is_pitch_held(pitch);
        let fill = if held {
            p.accent
        } else if ks::is_black_key(pitch) {
            Color32::from_gray(30)
        } else {
            Color32::from_gray(200)
        };
        painter.rect_filled(key, crate::theme::RADIUS_MARK, fill);
        if pitch % 12 == 0 {
            painter.text(
                Pos2::new(key.right() - 3.0, key.center().y),
                Align2::RIGHT_CENTER,
                ks::pitch_name(pitch),
                FontId::proportional(9.0),
                if held { Color32::WHITE } else { Color32::from_gray(40) },
            );
        }
        let key_resp = ui
            .interact(key, ui.scope_id().with(("ks-key", pitch)), egui::Sense::click_and_drag())
            .on_hover_text(format!("Play {} (Ctrl+click selects all notes of pitch)", ks::pitch_name(pitch)));
        if ctrl && key_resp.clicked() {
            asks.push(Ask::SelectPitch { pitch, additive: modifiers.shift });
        } else if !ctrl
            && (key_resp.is_pointer_button_down_on()
                || (primary_pressed && key_resp.hovered())
                || (primary_down && roll.sidebar_mouse_pitch.is_some() && pointer_pos.is_some_and(|pt| key.contains(pt))))
        {
            active_sidebar_pitch = Some(pitch);
        }
    }
    if let Some(pitch) = active_sidebar_pitch {
        if roll.sidebar_mouse_pitch != Some(pitch) {
            asks.push(Ask::SidebarPress(pitch));
        }
        if !primary_down {
            asks.push(Ask::SidebarRelease);
        }
    } else if roll.sidebar_mouse_pitch.is_some() && (!primary_down || ctrl || pointer_pos.is_none_or(|pt| !keys.contains(pt))) {
        asks.push(Ask::SidebarRelease);
    }
    painter.vline(keys.left() - 0.5, frame.side.top()..=frame.side.bottom(), Stroke::new(1.0, p.canvas));
    let Some(summary) = &roll.summary else { return };
    let painter = ui.painter_at(list);
    let mut y = list.top();
    if summary.tracks.is_empty() {
        let hint = no_tracks_hint(frame.draw_key);
        let inner_w = (list.width() - 40.0).max(40.0);
        let galley = painter.layout(hint, FontId::proportional(12.0), p.secondary, inner_w);
        let box_h = galley.size().y + 24.0;
        let box_rect = Rect::from_min_size(Pos2::new(list.left() + 8.0, y + 10.0), egui::vec2((list.width() - 16.0).max(40.0), box_h));
        painter.rect_filled(box_rect, crate::theme::RADIUS_PANEL, Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 13));
        crate::chrome::dashed_rect(&painter, box_rect, Stroke::new(1.0, p.border), 5.0, 4.0);
        painter.galley(Pos2::new(box_rect.left() + 12.0, box_rect.top() + 12.0), galley, p.secondary);
        y = box_rect.bottom() + 10.0;
    }
    let any_solo = summary.tracks.iter().any(|t| t.solo);
    for (index, track) in summary.tracks.iter().enumerate() {
        let row = Rect::from_min_size(Pos2::new(list.left(), y), egui::vec2(list.width(), TRACK_H));
        if row.top() > list.bottom() {
            break;
        }
        let active = summary.active_track_id == Some(track.id);
        let audible = !track.muted && (!any_solo || track.solo);
        let bg = if active { Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 36) } else { p.panel };
        painter.rect_filled(row, 0.0, bg);

        // Left 24 px full-height number/color block (custom track color when set, else accent/selected).
        let num_rect = Rect::from_min_size(row.min, egui::vec2(24.0, TRACK_H - 1.0));
        let custom_num = track.color.as_deref().and_then(crate::event_color::parse_hex_color32);
        let num_fill = custom_num.unwrap_or(if active && audible {
            p.accent
        } else if active {
            p.disabled
        } else {
            p.selected
        });
        painter.rect_filled(num_rect, 0.0, num_fill);
        painter.text(
            num_rect.center(),
            Align2::CENTER_CENTER,
            (index + 1).to_string(),
            crate::theme::semibold(11.0),
            if num_fill == p.accent && custom_num.is_none() {
                p.accent_ink
            } else if active || custom_num.is_some() {
                Color32::BLACK
            } else if audible {
                p.secondary
            } else {
                p.muted
            },
        );

        // Right 24×25 M / S buttons (`gap: 3 px`, right margin `6 px`).
        let s_rect = Rect::from_min_size(Pos2::new(row.right() - 6.0 - 24.0, row.center().y - 12.5), egui::vec2(24.0, 25.0));
        let m_rect = Rect::from_min_size(Pos2::new(s_rect.left() - 3.0 - 24.0, row.center().y - 12.5), egui::vec2(24.0, 25.0));
        for (slot, (btn_rect, label, on, on_fill, kind, tip)) in [
            (m_rect, "M", track.muted, p.accent, "toggle_mute", format!("Mute {}", track.name)),
            (s_rect, "S", track.solo, p.warning, "toggle_solo", format!("Solo {}", track.name)),
        ]
        .into_iter()
        .enumerate()
        {
            let resp = ui.interact(btn_rect, ui.scope_id().with(("ks-ms", track.id, slot)), egui::Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &tip));
            let resp = resp.on_hover_text(tip);
            let fill = if on {
                on_fill
            } else if resp.hovered() {
                p.hover
            } else {
                p.control
            };
            let stroke = if on { Stroke::NONE } else { Stroke::new(1.0, p.border) };
            let ink = if on {
                if on_fill == p.accent { p.accent_ink } else { Color32::BLACK }
            } else if resp.hovered() {
                p.text
            } else {
                p.secondary
            };
            painter.rect(btn_rect, crate::theme::RADIUS_SMALL, fill, stroke, egui::StrokeKind::Inside);
            painter.text(btn_rect.center(), Align2::CENTER_CENTER, label, crate::theme::semibold(12.0), ink);
            if resp.clicked() {
                asks.push(Ask::Send(json!({ "kind": kind, "trackId": track.id })));
            }
        }

        // Track name (13 px medium) + caption (11 px muted), truncated clear of M/S.
        let text_left = num_rect.right() + 8.0;
        let text_w = (m_rect.left() - 4.0 - text_left).max(12.0);
        let mut name_job = egui::text::LayoutJob::simple_singleline(track.name.clone(), crate::theme::medium(13.0), if audible { p.text } else { p.muted });
        name_job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
        let name_g = ui.fonts_mut(|f| f.layout_job(name_job));
        painter.galley(Pos2::new(text_left, row.top() + 8.0), name_g, p.text);

        let mut cap_job = egui::text::LayoutJob::simple_singleline(ks::track_caption(Some(track)), FontId::proportional(11.0), p.muted);
        cap_job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
        let cap_g = ui.fonts_mut(|f| f.layout_job(cap_job));
        painter.galley(Pos2::new(text_left, row.top() + 26.0), cap_g, p.muted);

        // Split num_rect vs body_rect click handling so Alt-click opens Track Color while plain click selects track.
        let num_resp = ui.interact(num_rect, ui.scope_id().with(("ks-track-strip", track.id)), egui::Sense::click());
        num_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Track color strip {}", track.name)));
        let body_rect = Rect::from_min_max(Pos2::new(num_rect.right(), row.top()), Pos2::new(m_rect.left() - 2.0, row.bottom()));
        let body_resp = ui.interact(body_rect, ui.scope_id().with(("ks-track", track.id)), egui::Sense::click()).on_hover_text(&track.name);
        if num_resp.on_hover_text("Alt-click to choose track color").clicked() || body_resp.clicked() {
            if ui.input(|i| i.modifiers.alt) {
                asks.push(Ask::TrackColor { track_id: track.id, label: track.name.clone(), current: track.color.clone(), at: num_rect.right_bottom() });
            } else if !active {
                asks.push(Ask::SelectTrack(track.id));
            }
        }

        // Bottom 1 px `#0e0e10` separator and 1 px inset `#5ac8fa` active border.
        painter.hline(row.left()..=row.right(), row.bottom() - 0.5, Stroke::new(1.0, p.canvas));
        if active {
            painter.rect_stroke(
                Rect::from_min_max(row.min, Pos2::new(row.right(), row.bottom() - 1.0)),
                0.0,
                Stroke::new(1.0, p.accent),
                egui::StrokeKind::Inside,
            );
        }
        y += TRACK_H;
    }
    // 34 px full-width Add track / Import .mid… action rows (`14×14` Plus icon + 13 px medium).
    for (id_tag, label, ask) in [("add", "Add track", Ask::AddTrack), ("import", "Import .mid…", Ask::ImportMidi)] {
        let row = Rect::from_min_size(Pos2::new(list.left(), y), egui::vec2(list.width(), 34.0));
        if row.top() > list.bottom() {
            break;
        }
        let resp = ui.interact(row, ui.scope_id().with(("ks-foot-row", id_tag)), egui::Sense::click()).on_hover_text(label);
        painter.rect_filled(row, 0.0, if resp.hovered() { p.hover } else { p.panel });
        let ink = if resp.hovered() { p.text } else { p.secondary };
        if let Some(icon) = crate::chrome::icon(ui.ctx(), "Plus") {
            let ir = Rect::from_center_size(Pos2::new(row.left() + 23.0, row.center().y), egui::vec2(14.0, 14.0));
            painter.image(icon.id(), ir, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), ink);
        }
        painter.text(Pos2::new(row.left() + 38.0, row.center().y), Align2::LEFT_CENTER, label, crate::theme::medium(13.0), ink);
        painter.hline(row.left()..=row.right(), row.bottom() - 0.5, Stroke::new(1.0, p.canvas));
        if resp.clicked() {
            asks.push(ask);
        }
        y += 34.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plain click in the roll does nothing in Select: the hint names the double-click and Draw.
    #[test]
    fn the_no_tracks_hint_names_draw_and_the_double_click() {
        assert_eq!(no_tracks_hint(Some("2")), "No keysound tracks yet. Add a track below, then double-click in the roll, or pick Draw (2), to place notes.");
        assert!(no_tracks_hint(None).contains("or pick Draw, to place notes"));
        assert!(!no_tracks_hint(Some("q")).contains("(q)"));
    }
}
