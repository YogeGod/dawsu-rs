//! Wave 2 Cubase-style Inspector chrome (`W2-Q2`, `W2-Q3`): elevated section headers & cards,
//! sticky compact Track Header Strip (M/S/Aud/Gain/Presets), and custom gradient volume slider.

use crate::theme::Palette;
use crate::timeline_ux::blend;
use dawsu_application::{Application, drum_view::DrumViewSnapshot, view::SceneSnapshot};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2, pos2, vec2};
use serde_json::{Value, json};

pub const VOLUME_MIN: i32 = 5;
pub const VOLUME_MAX: i32 = 100;
pub const LANE_GAIN_MIN: f32 = 0.0;
pub const LANE_GAIN_MAX: f32 = 2.0;
pub const KEYSOUND_GAIN_MIN_DB: f64 = -48.0;
pub const KEYSOUND_GAIN_MAX_DB: f64 = 6.0;

/// True during the frame when an Inspector slider (`gradient_volume_slider` or
/// `horizontal_gain_slider`) holds intentional keyboard focus, so `main.rs` suppresses timeline
/// navigation keys (`Arrow*`, `PageUp`/`PageDown`, `Home`/`End`) just like `problems::MARK_FOCUSED`.
pub(crate) static SLIDER_FOCUSED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn volume_from_fraction(t: f32) -> i32 {
    let c = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    (VOLUME_MIN as f32 + c * (VOLUME_MAX - VOLUME_MIN) as f32).round() as i32
}

pub fn volume_to_fraction(value: i32) -> f32 {
    (value.clamp(VOLUME_MIN, VOLUME_MAX) - VOLUME_MIN) as f32 / (VOLUME_MAX - VOLUME_MIN) as f32
}

pub fn format_lane_gain_pct(gain: f32) -> String {
    let g = if gain.is_finite() { gain.clamp(LANE_GAIN_MIN, LANE_GAIN_MAX) } else { 1.0 };
    format!("{}%", (g * 100.0).round() as i32)
}

pub fn clamp_keysound_gain_db(gain_db: f64) -> f64 {
    if !gain_db.is_finite() { return if gain_db.is_sign_negative() { KEYSOUND_GAIN_MIN_DB } else { 0.0 }; }
    let r = (gain_db.clamp(KEYSOUND_GAIN_MIN_DB, KEYSOUND_GAIN_MAX_DB) * 10.0).round() / 10.0;
    if r.abs() < 0.05 { 0.0 } else { r }
}

pub fn format_keysound_gain_db(gain_db: f64) -> String {
    if !gain_db.is_finite() { return if gain_db.is_sign_negative() { "-∞".into() } else { "0.0 dB".into() }; }
    if gain_db <= KEYSOUND_GAIN_MIN_DB { return "-∞".into(); }
    let db = clamp_keysound_gain_db(gain_db);
    if db.abs() < 0.05 { "0.0 dB".into() } else { format!("{db:+.1} dB") }
}

fn paint_icon(painter: &egui::Painter, ctx: &egui::Context, name: &str, center: Pos2, size: f32, tint: Color32) -> bool {
    let Some(tex) = crate::chrome::icon(ctx, name) else { return false };
    painter.image(tex.id(), Rect::from_center_size(center, Vec2::splat(size)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), tint);
    true
}

fn paint_truncated(ui: &mut egui::Ui, left: f32, center_y: f32, width: f32, text: &str, font: FontId, col: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(16.0));
    let g = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(pos2(left, center_y - g.size().y * 0.5), g, col);
}

fn slider_key_step(ui: &mut egui::Ui, value: f64, min: f64, max: f64, step: f64, page: f64) -> Option<f64> {
    let mut next = value;
    ui.input_mut(|i| {
        let mut hit = |k| i.consume_key(egui::Modifiers::NONE, k);
        if hit(egui::Key::ArrowLeft) || hit(egui::Key::ArrowDown) { next -= step; }
        if hit(egui::Key::ArrowRight) || hit(egui::Key::ArrowUp) { next += step; }
        if hit(egui::Key::PageDown) { next -= page; }
        if hit(egui::Key::PageUp) { next += page; }
        if hit(egui::Key::Home) { next = min; }
        if hit(egui::Key::End) { next = max; }
    });
    let clamped = next.clamp(min, max);
    ((clamped - value).abs() > 1e-6).then_some(clamped)
}

/// Elevated dark card frame wrapping open Cubase Inspector section contents.
pub fn section_card(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    let p = crate::theme::palette();
    egui::Frame::new().fill(blend(p.canvas, p.panel, 0.45)).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(5)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width().max(40.0));
        body(ui);
    });
}

/// Cubase-style full-width `28 px` collapsible section header + bordered card body (`w2-q2-inspector.png`).
/// Uses `id_salt` separate from `title` so dynamic counts keep collapse state stable.
#[expect(clippy::too_many_arguments, reason = "Cubase section header options: id, title, a11y label, default open, icon, add button, body")]
pub fn section_header(ui: &mut egui::Ui, id_salt: &str, title: &str, a11y_label: Option<&str>, default_open: bool, icon_name: Option<&str>, add: Option<(&str, bool)>, body: impl FnOnce(&mut egui::Ui)) -> bool {
    let p = crate::theme::palette();
    let id = ui.make_persistent_id(("inspector-section", id_salt));
    let mut open = ui.data_mut(|d| *d.get_persisted_mut_or(id, default_open));
    let (full_rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(40.0), 28.0), Sense::hover());
    let toggle_rect = if add.is_some() { Rect::from_min_max(full_rect.min, pos2((full_rect.right() - 24.0).max(full_rect.left()), full_rect.bottom())) } else { full_rect };
    let resp = ui.interact(toggle_rect, id.with("toggle"), Sense::click());
    if resp.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_persisted(id, open));
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, a11y_label.unwrap_or(title)));

    let (fill, border, chev, chev_col, font, title_col, icon_col) = if open {
        (blend(p.chrome, p.accent, if resp.hovered() { 0.13 } else { 0.08 }), p.accent, "ChevronDown", p.accent, crate::theme::semibold(12.0), p.text, p.accent)
    } else {
        (if resp.hovered() { blend(p.chrome, p.hover, 0.45) } else { p.chrome }, p.border, "ChevronRight", p.muted, FontId::proportional(12.0), if resp.hovered() { p.text } else { p.secondary }, p.muted)
    };
    ui.painter().rect(full_rect, CornerRadius::same(4), fill, Stroke::new(1.0, border), egui::StrokeKind::Inside);
    paint_icon(ui.painter(), ui.ctx(), chev, pos2(full_rect.left() + 12.0, full_rect.center().y), 12.0, chev_col);
    // Reserve 38 px when icon-only (no `+`) so long titles stay clear of `dock::grip` at `[right - 34, right - 24]`.
    let right_reserve = if add.is_some() { 44.0 } else if icon_name.is_some() { 38.0 } else { 8.0 };
    paint_truncated(ui, full_rect.left() + 24.0, full_rect.center().y, full_rect.width() - 24.0 - right_reserve, title, font, title_col);
    if let Some(name) = icon_name {
        let ix = full_rect.right() - if add.is_some() { 34.0 } else { 14.0 };
        paint_icon(ui.painter(), ui.ctx(), name, pos2(ix, full_rect.center().y), 13.0, icon_col);
    }

    let mut plus_clicked = false;
    if let Some((tooltip, enabled)) = add {
        let btn_rect = Rect::from_center_size(pos2(full_rect.right() - 14.0, full_rect.center().y), vec2(20.0, 20.0));
        let btn_resp = ui.interact(btn_rect, id.with("plus"), if enabled { Sense::click() } else { Sense::hover() });
        if enabled && btn_resp.hovered() { ui.painter().rect_filled(btn_rect, CornerRadius::same(4), p.hover); }
        let tint = if enabled { p.text } else { p.disabled };
        if !paint_icon(ui.painter(), ui.ctx(), "Plus", btn_rect.center(), 12.0, tint) {
            ui.painter().text(btn_rect.center(), Align2::CENTER_CENTER, "+", crate::theme::semibold(13.0), tint);
        }
        btn_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));
        if btn_resp.on_hover_text(tooltip).clicked() && enabled { plus_clicked = true; }
    }
    if open {
        ui.add_space(4.0);
        section_card(ui, body);
    }
    ui.add_space(6.0);
    plus_clicked
}

/// Custom-painted gradient horizontal volume slider (`5..=100%`) coloured with `theme::volume_colour`.
pub fn gradient_volume_slider(ui: &mut egui::Ui, id_salt: &str, value: &mut i32, enabled: bool) -> egui::Response {
    let p = crate::theme::palette();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(48.0), 20.0), Sense::hover());
    let mut resp = ui.interact(rect, ui.make_persistent_id(("grad-vol-slider", id_salt)), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let track = Rect::from_min_max(pos2(rect.left() + 6.0, rect.center().y - 3.0), pos2(rect.right() - 6.0, rect.center().y + 3.0));

    if enabled {
        if (resp.clicked() || resp.dragged() || resp.is_pointer_button_down_on()) && let Some(pos) = resp.interact_pointer_pos() {
            // Match `snap.rs`: pointer drags never trap keyboard focus on the slider so timeline
            // navigation keys (`Home`, `End`, arrows) do not silently mutate selection volume.
            resp.surrender_focus();
            let next = volume_from_fraction(((pos.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0));
            if next != *value { *value = next; resp.mark_changed(); }
        }
        if resp.has_focus() {
            SLIDER_FOCUSED.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(next) = slider_key_step(ui, f64::from((*value).clamp(VOLUME_MIN, VOLUME_MAX)), f64::from(VOLUME_MIN), f64::from(VOLUME_MAX), 1.0, 10.0) {
                *value = next.round() as i32;
                resp.mark_changed();
            }
        }
        if resp.hovered() || resp.dragged() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    }

    let painter = ui.painter();
    const SEGMENTS: usize = 32;
    let seg_w = track.width() / SEGMENTS as f32;
    for i in 0..SEGMENTS {
        let base = crate::theme::volume_colour(volume_from_fraction((i as f32 + 0.5) / SEGMENTS as f32));
        let col = if enabled { base } else { blend(base, p.panel, 0.6) };
        let x0 = track.left() + i as f32 * seg_w;
        let x1 = if i + 1 == SEGMENTS { track.right() } else { x0 + seg_w + 0.5 };
        let radius = match i {
            0 => CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 },
            n if n + 1 == SEGMENTS => CornerRadius { nw: 0, sw: 0, ne: 3, se: 3 },
            _ => CornerRadius::ZERO,
        };
        painter.rect_filled(Rect::from_min_max(pos2(x0, track.top()), pos2(x1, track.bottom())), radius, col);
    }
    let thumb = pos2(track.left() + volume_to_fraction(*value) * track.width(), rect.center().y);
    let ring = if !enabled { p.border } else if resp.dragged() || resp.has_focus() { p.focus } else { p.accent };
    painter.circle(thumb, 6.0, if enabled { Color32::WHITE } else { p.muted }, Stroke::new(1.5, ring));
    resp.widget_info(|| egui::WidgetInfo::slider(enabled, f64::from(*value), ""));
    resp
}

/// Persistent draft state for the sticky Track Header Strip gain slider (prevents 60 Hz Undo floods).
#[derive(Default, Debug, Clone, PartialEq)]
pub struct TrackStripState {
    pub draft_gain: Option<(u64, f64)>,
    pub lane_draft_gain: Option<(usize, f32)>,
}

impl TrackStripState {
    pub fn displayed_keysound_gain(&mut self, track_id: u64, live_db: f64) -> f64 {
        match self.draft_gain {
            Some((id, db)) if id == track_id => db,
            _ => { self.draft_gain = None; clamp_keysound_gain_db(live_db) }
        }
    }
    pub fn set_keysound_draft(&mut self, track_id: u64, gain_db: f64) { self.draft_gain = Some((track_id, clamp_keysound_gain_db(gain_db))); }
    #[cfg(test)]
    pub fn commit_keysound_draft(&mut self, track_id: u64, fallback_db: f64) -> f64 {
        match self.draft_gain.take() { Some((id, db)) if id == track_id => clamp_keysound_gain_db(db), _ => clamp_keysound_gain_db(fallback_db) }
    }
    pub fn displayed_lane_gain(&mut self, lane_idx: usize, live_gain: f32) -> f32 {
        match self.lane_draft_gain {
            Some((idx, g)) if idx == lane_idx => g,
            _ => { self.lane_draft_gain = None; live_gain.clamp(LANE_GAIN_MIN, LANE_GAIN_MAX) }
        }
    }
    pub fn set_lane_draft(&mut self, lane_idx: usize, gain: f32) { self.lane_draft_gain = Some((lane_idx, gain.clamp(LANE_GAIN_MIN, LANE_GAIN_MAX))); }
    pub fn clear_lane_draft(&mut self) { self.lane_draft_gain = None; }
}

/// Actions emitted by [`track_header_strip`] for `workspace.rs` to dispatch cleanly.
#[derive(Clone, Debug, PartialEq)]
pub enum TrackStripAsk {
    OpenSaveSoundSet,
    OpenDrumMapSetup,
    LoadDrumBuiltin(String),
    KeysoundsSend(Value),
    LoadKeysoundInstrument,
    ReplaceLaneSample,
}

/// Context passed into [`track_header_strip`].
pub struct TrackStripCtx<'a> {
    pub app: &'a mut Application,
    pub scene: Option<&'a SceneSnapshot>,
    pub lanes: &'a crate::timeline::Lanes,
    pub drum_view: Option<&'a DrumViewSnapshot>,
    pub roll: &'a mut crate::roll::Roll,
    pub keys_mode: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum GainEvent { Drag(f64), Commit(f64) }

#[expect(clippy::too_many_arguments, reason = "custom-painted horizontal gain fader parameters")]
fn horizontal_gain_slider(ui: &mut egui::Ui, id: egui::Id, width: f32, value: f64, min: f64, max: f64, default_val: f64, step: f64, enabled: bool, p: &Palette) -> Option<GainEvent> {
    let (rect, _) = ui.allocate_exact_size(vec2(width.max(36.0), 22.0), Sense::hover());
    let resp = ui.interact(rect, id, if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let track = Rect::from_min_max(pos2(rect.left() + 6.0, rect.center().y - 2.0), pos2(rect.right() - 6.0, rect.center().y + 2.0));
    let span = (max - min).max(1e-6);
    let from_pos = |pt: Pos2| min + f64::from(((pt.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0)) * span;

    let mut event = None;
    if enabled {
        if resp.double_clicked() { resp.surrender_focus(); event = Some(GainEvent::Commit(default_val)); }
        else if resp.drag_stopped() { resp.surrender_focus(); event = Some(GainEvent::Commit(resp.interact_pointer_pos().map(from_pos).unwrap_or(value))); }
        else if resp.dragged() { if let Some(pt) = resp.interact_pointer_pos() { resp.surrender_focus(); event = Some(GainEvent::Drag(from_pos(pt))); } }
        else if resp.clicked() && let Some(pt) = resp.interact_pointer_pos() { resp.surrender_focus(); event = Some(GainEvent::Commit(from_pos(pt))); }
        if resp.has_focus() {
            SLIDER_FOCUSED.store(true, std::sync::atomic::Ordering::Relaxed);
            if event.is_none() && let Some(next) = slider_key_step(ui, value, min, max, step, step * 4.0) {
                event = Some(GainEvent::Commit(next));
            }
        }
        if resp.hovered() || resp.dragged() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    }

    let shown = match event { Some(GainEvent::Drag(v) | GainEvent::Commit(v)) => v, None => value };
    let thumb_x = track.left() + ((shown - min) / span).clamp(0.0, 1.0) as f32 * track.width();
    let painter = ui.painter();
    painter.rect(track, CornerRadius::same(2), p.control, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let fill = Rect::from_min_max(track.min, pos2(thumb_x.max(track.left()), track.bottom()));
    if fill.width() > 0.5 { painter.rect_filled(fill, CornerRadius::same(2), if enabled { p.accent } else { p.disabled }); }
    let ring = if !enabled { p.border } else if resp.dragged() || resp.hovered() || resp.has_focus() { p.focus } else { p.accent };
    painter.circle(pos2(thumb_x, rect.center().y), 5.5, if enabled { Color32::WHITE } else { p.muted }, Stroke::new(1.2, ring));
    resp.widget_info(|| egui::WidgetInfo::slider(enabled, shown, "Track gain"));
    let _ = resp.on_hover_text("Track gain (double-click to reset)");
    event
}

fn strip_toggle_button(ui: &mut egui::Ui, label: &str, active: bool, enabled: bool, active_fill: Color32, a11y: &str, p: &Palette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if !enabled { p.panel } else if active { active_fill } else if resp.hovered() { p.hover } else { p.control };
    let stroke = if active && enabled { Stroke::NONE } else { Stroke::new(1.0, p.border) };
    let ink = if !enabled { p.disabled } else if active { p.accent_ink } else if resp.hovered() { p.text } else { p.secondary };
    ui.painter().rect(rect, CornerRadius::same(4), fill, stroke, egui::StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, crate::theme::semibold(11.0), ink);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, a11y));
    resp.on_hover_text(a11y).on_disabled_hover_text(a11y)
}

fn mix_row_lanes(app: &mut Application, keys: &[String], op: &str) {
    let lanes: Vec<_> = keys.iter().filter_map(|k| dawsu_application::presentation::lane_by_key(app, k).ok()).collect();
    let clicked = lanes.first().cloned();
    dawsu_application::presentation::mix_lanes(app, lanes, op, clicked);
}

fn presets_menu_contents(ui: &mut egui::Ui, ctx: &mut TrackStripCtx<'_>, drums_active: bool, active_row: Option<&crate::timeline::Row>, active_ks: Option<&crate::keysounds::Track>) -> Option<TrackStripAsk> {
    let mut ask = None;
    ui.set_min_width(180.0);
    if ctx.keys_mode {
        if let Some(t) = active_ks.filter(|t| t.is_soundfont && !t.soundfont_presets.is_empty()) {
            ui.label(RichText::new("SoundFont presets").weak().small());
            egui::ScrollArea::vertical().id_salt("strip-sf-presets").max_height(200.0).show(ui, |ui| {
                for (i, name) in t.soundfont_presets.iter().enumerate() {
                    if ui.selectable_label(i == t.soundfont_preset, name).clicked() && i != t.soundfont_preset {
                        ask = Some(TrackStripAsk::KeysoundsSend(json!({ "kind": "set_soundfont_preset", "trackId": t.id, "presetIndex": i })));
                        ui.close();
                    }
                }
            });
            ui.separator();
        }
        if ui.button("Load instrument…").clicked() { ask = Some(TrackStripAsk::LoadKeysoundInstrument); ui.close(); }
    } else if drums_active {
        if let Some(dv) = ctx.drum_view {
            let (free, pro) = crate::drums::group_drum_presets(&dv.presets);
            for (heading, presets) in [("Free & Standard", free), ("GGD & Pro", pro)] {
                if presets.is_empty() { continue; }
                ui.label(RichText::new(heading).weak().small());
                for name in presets {
                    if ui.selectable_label(name == dv.name, name).clicked() && name != dv.name { ask = Some(TrackStripAsk::LoadDrumBuiltin(name.to_string())); ui.close(); }
                }
            }
            ui.separator();
        }
        if ui.button("Drum Map Setup…").clicked() { ask = Some(TrackStripAsk::OpenDrumMapSetup); ui.close(); }
    } else {
        // Lazily query Sound Set library only while the popup is open (never per frame).
        let map = ctx.app.document().map(|d| d.path.clone());
        match ctx.app.sound_set_library() {
            Ok(lib) if !lib.sets.is_empty() => {
                ui.label(RichText::new("Sound Sets").weak().small());
                egui::ScrollArea::vertical().id_salt("strip-sound-sets").max_height(180.0).show(ui, |ui| {
                    for set in &lib.sets {
                        let ok = map.is_some() && !set.duplicate && !set.missing;
                        if ui.add_enabled(ok, egui::Button::new(&set.name)).clicked() && let Some(mp) = map.as_ref() {
                            match ctx.app.place_library_sound_set(mp, &set.id) {
                                Ok(()) => crate::toasts::show(crate::toasts::Input { tone: "success", title: format!("Placed {}", set.name), body: "Press Ctrl+Z to undo.".into(), ..Default::default() }),
                                Err(err) => ctx.app.set_error(Some(err)),
                            }
                            ui.close();
                        }
                    }
                });
            }
            _ => { ui.label(RichText::new("No library Sound Sets").weak().small()); }
        }
        ui.separator();
        let has_sel = ctx.scene.and_then(|s| s.selection.as_ref()).is_some_and(|s| s.count > 0);
        if ui.add_enabled(has_sel, egui::Button::new("Save selection as Sound Set…")).clicked() { ask = Some(TrackStripAsk::OpenSaveSoundSet); ui.close(); }
        if ui.add_enabled(active_row.is_some_and(|r| r.can_replace), egui::Button::new("Replace sample…")).clicked() { ask = Some(TrackStripAsk::ReplaceLaneSample); ui.close(); }
    }
    ask
}

/// Sticky compact top Track Header Strip (`<= 62 px` tall, `w2-q2-inspector.png` Option A).
pub fn track_header_strip(ui: &mut egui::Ui, ctx: &mut TrackStripCtx<'_>, state: &mut TrackStripState) -> Option<TrackStripAsk> {
    let p = crate::theme::palette();
    let busy = ctx.app.is_busy() || ctx.app.is_stroke_open();
    let drums_active = !ctx.keys_mode && ctx.drum_view.is_some_and(|v| v.enabled);
    let active_lane = ctx.app.active_lane();
    let active_row = (!ctx.keys_mode).then(|| ctx.lanes.rows.iter().find(|r| r.members.contains(&active_lane)).cloned()).flatten();
    let active_ks = ctx.keys_mode.then(|| ctx.roll.summary.as_ref().and_then(crate::keysounds::Summary::active).cloned()).flatten();
    let ks_audible = active_ks.as_ref().is_some_and(|t| crate::keysounds::is_track_audible(ctx.roll.summary.as_ref(), t.id));

    let (title, swatch_col, has_target, muted, solo, aud_enabled, aud_tip) = if ctx.keys_mode {
        match &active_ks {
            Some(t) => (t.name.clone(), if ks_audible { p.accent } else { p.disabled }, true, t.muted, t.solo, !busy && ks_audible, if ks_audible { "Audition active track" } else { "Track is muted or not soloed" }),
            None => ("No track selected".into(), p.disabled, false, false, false, false, "Audition active track"),
        }
    } else {
        match &active_row {
            Some(row) => {
                let name = match row.set.split(" · ").next().unwrap_or(&row.set) { "" => row.name.clone(), s => format!("{} ({s})", row.name) };
                let hex = row.colour.clone().unwrap_or_else(crate::colour::lane_grey);
                (name, crate::colour::colour32(&hex, 255), true, row.muted, row.solo, !busy, "Audition active track")
            }
            None => ("No track selected".into(), p.disabled, false, false, false, false, "Audition active track"),
        }
    };

    let mut ask: Option<TrackStripAsk> = None;
    egui::Frame::new().fill(p.chrome).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(5)).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
        let inner_w = ui.available_width().max(140.0);
        ui.set_width(inner_w);
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);

        ui.horizontal(|ui| {
            ui.set_height(20.0);
            let (sw, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
            ui.painter().rect_filled(sw, CornerRadius::same(2), swatch_col);
            let name_budget = (inner_w - 42.0).max(40.0);
            let (nr, nresp) = ui.allocate_exact_size(vec2(name_budget, 20.0), Sense::hover());
            paint_truncated(ui, nr.left(), nr.center().y, name_budget, &title, crate::theme::semibold(12.0), if has_target { p.text } else { p.muted });
            if has_target { nresp.on_hover_text(&title); }

            let menu_enabled = has_target && !busy;
            let (mr, mresp) = ui.allocate_exact_size(vec2(22.0, 20.0), if menu_enabled { Sense::click() } else { Sense::hover() });
            if menu_enabled && mresp.hovered() { ui.painter().rect_filled(mr, CornerRadius::same(4), p.hover); }
            let tint = if !menu_enabled { p.disabled } else if mresp.hovered() { p.text } else { p.secondary };
            paint_icon(ui.painter(), ui.ctx(), "Sliders", mr.center(), 13.0, tint);
            mresp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, menu_enabled, "Track presets"));
            let mresp = mresp.on_hover_text("Track presets");
            if menu_enabled {
                egui::Popup::menu(&mresp).show(|ui| {
                    ask = ask.take().or_else(|| presets_menu_contents(ui, ctx, drums_active, active_row.as_ref(), active_ks.as_ref()));
                });
            }
        });

        ui.horizontal(|ui| {
            ui.set_height(22.0);
            let ctrl_enabled = has_target && !busy;
            if strip_toggle_button(ui, "M", muted, ctrl_enabled, p.accent, "Mute active track", &p).clicked() {
                if let Some(t) = &active_ks { ask = Some(TrackStripAsk::KeysoundsSend(json!({ "kind": "toggle_mute", "trackId": t.id }))); }
                else if let Some(row) = &active_row { mix_row_lanes(ctx.app, &row.keys, "mute"); }
            }
            if strip_toggle_button(ui, "S", solo, ctrl_enabled, p.warning, "Solo active track", &p).clicked() {
                if let Some(t) = &active_ks { ask = Some(TrackStripAsk::KeysoundsSend(json!({ "kind": "toggle_solo", "trackId": t.id }))); }
                else if let Some(row) = &active_row { mix_row_lanes(ctx.app, &row.keys, "solo"); }
            }
            let (ar, aresp) = ui.allocate_exact_size(vec2(22.0, 22.0), if aud_enabled { Sense::click() } else { Sense::hover() });
            let afill = if !aud_enabled { p.panel } else if aresp.hovered() { p.hover } else { p.control };
            ui.painter().rect(ar, CornerRadius::same(4), afill, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
            paint_icon(ui.painter(), ui.ctx(), "Volume2", ar.center(), 13.0, if !aud_enabled { p.disabled } else if aresp.hovered() { p.text } else { p.secondary });
            aresp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, aud_enabled, "Audition active track"));
            if aresp.on_hover_text(aud_tip).on_disabled_hover_text(aud_tip).clicked() && aud_enabled {
                if ctx.keys_mode { ctx.roll.preview(ctx.app, 60, 100); }
                else if let Some(row) = &active_row && let Some(lane) = ctx.app.document().and_then(|d| d.composer.lanes.get(active_lane).or_else(|| d.composer.lanes.get(row.scene_row)).cloned()) { ctx.app.audition(&lane); }
            }

            let slider_w = (inner_w - 74.0 - 46.0 - 8.0).max(40.0);
            let slider_id = ui.make_persistent_id("track-header-gain");
            let readout = if let Some(t) = &active_ks {
                let cur = state.displayed_keysound_gain(t.id, t.gain_db);
                match horizontal_gain_slider(ui, slider_id, slider_w, cur, KEYSOUND_GAIN_MIN_DB, KEYSOUND_GAIN_MAX_DB, 0.0, 1.0, ctrl_enabled, &p) {
                    Some(GainEvent::Drag(db)) => { state.set_keysound_draft(t.id, db); format_keysound_gain_db(db) }
                    Some(GainEvent::Commit(db)) => { let db = clamp_keysound_gain_db(db); state.draft_gain = None; ask = Some(TrackStripAsk::KeysoundsSend(json!({ "kind": "set_track_gain", "trackId": t.id, "gainDb": db }))); format_keysound_gain_db(db) }
                    None => format_keysound_gain_db(cur),
                }
            } else if let Some(row) = &active_row {
                let live = ctx.scene.and_then(|s| s.lanes.get(active_lane).or_else(|| s.lanes.get(row.scene_row))).map_or(1.0_f32, |l| l.gain as f32);
                let cur = state.displayed_lane_gain(active_lane, live);
                match horizontal_gain_slider(ui, slider_id, slider_w, f64::from(cur), f64::from(LANE_GAIN_MIN), f64::from(LANE_GAIN_MAX), 1.0, 0.05, ctrl_enabled, &p) {
                    Some(GainEvent::Drag(g)) => { state.set_lane_draft(active_lane, g as f32); dawsu_application::presentation::set_row_gain(ctx.app, active_lane, g as f32); format_lane_gain_pct(g as f32) }
                    Some(GainEvent::Commit(g)) => { state.clear_lane_draft(); dawsu_application::presentation::set_row_gain(ctx.app, active_lane, g as f32); format_lane_gain_pct(g as f32) }
                    None => format_lane_gain_pct(cur),
                }
            } else {
                let _ = horizontal_gain_slider(ui, slider_id, slider_w, 1.0, 0.0, 2.0, 1.0, 0.05, false, &p);
                "—".into()
            };

            let (rr, rresp) = ui.allocate_exact_size(vec2(42.0, 22.0), Sense::hover());
            ui.painter().text(pos2(rr.right(), rr.center().y), Align2::RIGHT_CENTER, &readout, FontId::proportional(10.5), if ctrl_enabled { p.secondary } else { p.disabled });
            rresp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Track gain {readout}")));
        });
    });
    ask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_formatting_covers_lane_percent_and_keysound_db_bounds() {
        assert_eq!(format_lane_gain_pct(0.0), "0%");
        assert_eq!(format_lane_gain_pct(0.8), "80%");
        assert_eq!(format_lane_gain_pct(1.0), "100%");
        assert_eq!(format_lane_gain_pct(2.0), "200%");
        assert_eq!(format_lane_gain_pct(3.5), "200%");
        assert_eq!(format_lane_gain_pct(-0.5), "0%");
        assert_eq!(format_lane_gain_pct(f32::NAN), "100%");

        assert_eq!(format_keysound_gain_db(-48.0), "-∞");
        assert_eq!(format_keysound_gain_db(-60.0), "-∞");
        assert_eq!(format_keysound_gain_db(f64::NEG_INFINITY), "-∞");
        assert_eq!(format_keysound_gain_db(0.0), "0.0 dB");
        assert_eq!(format_keysound_gain_db(-0.02), "0.0 dB");
        assert_eq!(format_keysound_gain_db(f64::NAN), "0.0 dB");
        assert_eq!(format_keysound_gain_db(-6.5), "-6.5 dB");
        assert_eq!(format_keysound_gain_db(3.25), "+3.3 dB");
        assert_eq!(format_keysound_gain_db(12.0), "+6.0 dB");
    }

    #[test]
    fn track_strip_draft_holds_drag_and_resets_when_track_changes() {
        let mut state = TrackStripState::default();
        assert_eq!(state.displayed_keysound_gain(1, -3.0), -3.0);
        state.set_keysound_draft(1, -12.34);
        assert_eq!(state.displayed_keysound_gain(1, -3.0), -12.3);
        assert_eq!(state.displayed_keysound_gain(2, 1.5), 1.5);
        assert_eq!(state.draft_gain, None);

        state.set_keysound_draft(2, 4.2);
        assert_eq!(state.commit_keysound_draft(2, 0.0), 4.2);
        assert_eq!(state.draft_gain, None);

        state.set_lane_draft(3, 1.4);
        assert_eq!(state.displayed_lane_gain(3, 1.0), 1.4);
        assert_eq!(state.displayed_lane_gain(4, 0.75), 0.75);
        assert_eq!(state.lane_draft_gain, None);
    }

    #[test]
    fn gradient_volume_slider_math_clamps_to_osu_volume_bounds() {
        assert_eq!(volume_from_fraction(-0.5), 5);
        assert_eq!(volume_from_fraction(0.0), 5);
        assert_eq!(volume_from_fraction(0.5), 53);
        assert_eq!(volume_from_fraction(1.0), 100);
        assert_eq!(volume_from_fraction(2.0), 100);
        assert_eq!(volume_from_fraction(f32::NAN), 5);

        assert!((volume_to_fraction(0) - 0.0).abs() < 1e-6);
        assert!((volume_to_fraction(5) - 0.0).abs() < 1e-6);
        assert!((volume_to_fraction(100) - 1.0).abs() < 1e-6);
        assert!((volume_to_fraction(150) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn gradient_volume_slider_handles_click_and_keyboard_and_emits_slider_role() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut value = 50;
        let mut slider_rect = Rect::NOTHING;

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.set_width(180.0);
                slider_rect = gradient_volume_slider(ui, "sel-vol", &mut value, true).rect;
            });
        });
        out.textures_delta.clear();
        let roles: Vec<egui::accesskit::Role> = out.platform_output.accesskit_update.expect("accesskit").nodes.into_iter().map(|(_, n)| n.role()).collect();
        assert!(roles.contains(&egui::accesskit::Role::Slider), "must emit Slider AccessKit role: {roles:?}");

        let mut slider_id = egui::Id::NULL;
        let right_pt = pos2(slider_rect.right() - 4.0, slider_rect.center().y);
        let mut out = ctx.run_ui(
            egui::RawInput {
                events: vec![
                    egui::Event::PointerMoved(right_pt),
                    egui::Event::PointerButton { pos: right_pt, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
                    egui::Event::PointerButton { pos: right_pt, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
                ],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.set_width(180.0);
                    slider_id = gradient_volume_slider(ui, "sel-vol", &mut value, true).id;
                });
            },
        );
        out.textures_delta.clear();
        assert_eq!(value, 100);

        // Mouse click must surrender focus so subsequent navigation keys do NOT silently alter volume.
        let mut out = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key { key: egui::Key::Home, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.set_width(180.0);
                    gradient_volume_slider(ui, "sel-vol", &mut value, true);
                });
            },
        );
        out.textures_delta.clear();
        assert_eq!(value, 100, "mouse click must not leave keyboard focus trapped on slider");

        // Explicit keyboard focus (Tab) still supports PageDown stepping and flags SLIDER_FOCUSED.
        ctx.memory_mut(|m| m.request_focus(slider_id));
        SLIDER_FOCUSED.store(false, std::sync::atomic::Ordering::Relaxed);
        let mut out = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key { key: egui::Key::PageDown, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.set_width(180.0);
                    gradient_volume_slider(ui, "sel-vol", &mut value, true);
                });
            },
        );
        out.textures_delta.clear();
        assert_eq!(value, 90);
        assert!(SLIDER_FOCUSED.swap(false, std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn section_header_keeps_collapse_state_across_dynamic_titles_and_emits_a11y_label() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut body_ran = 0usize;
        let mut header_rect = Rect::NOTHING;

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                section_header(ui, "selection", "Selection · 1 hit", Some("Selection"), true, Some("Sliders"), None, |_| { body_ran += 1; });
                header_rect = Rect::from_min_size(pos2(8.0, 8.0), vec2(200.0, 28.0));
            });
        });
        out.textures_delta.clear();
        assert_eq!(body_ran, 1);

        let mut out = ctx.run_ui(
            egui::RawInput {
                events: vec![
                    egui::Event::PointerMoved(header_rect.center()),
                    egui::Event::PointerButton { pos: header_rect.center(), button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
                    egui::Event::PointerButton { pos: header_rect.center(), button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
                ],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    section_header(ui, "selection", "Selection · 5 hits", Some("Selection"), true, Some("Sliders"), None, |_| { body_ran += 1; });
                });
            },
        );
        out.textures_delta.clear();
        assert_eq!(body_ran, 1, "clicking header collapses immediately and skips body");

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                section_header(ui, "selection", "Selection · 99 hits", Some("Selection"), true, Some("Sliders"), None, |_| { body_ran += 1; });
            });
        });
        out.textures_delta.clear();
        assert_eq!(body_ran, 1, "changing dynamic title must preserve collapsed state for stable id_salt");
        let labels: Vec<String> = out.platform_output.accesskit_update.expect("accesskit tree").nodes.into_iter().filter_map(|(_, node)| node.label().map(str::to_string)).collect();
        assert!(labels.iter().any(|l| l == "Selection"), "a11y_label must override dynamic title: {labels:?}");
    }
}
