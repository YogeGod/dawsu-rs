//! The Mixer (MAP.md W3-3, the bottom panel's Mixer tab: Tauri `Mixer`, `MixerStrip`, `Fader`,
//! `PluginWrapperBar`): the Song and Hitsounds buses, a strip per lane with hits, the master output,
//! each with a fader, a meter, mute and solo, and the VST3 insert effects of a strip. Gains go
//! through the same `Application` calls the Tauri `act` actions make; the FX through the
//! `mixer_fx_*` calls. The helpers are ported from `lib/mixer.js` and `lib/mixerFx.js`.

use crate::timeline::Lanes;
use dawsu_application::{Application, MixerFxSnapshot, view::SceneSnapshot};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Stroke};

/// The Song strip's teal and the Hitsounds strip's amber (`songColour`, `hitsoundColour`).
const SONG_COLOUR: &str = "#4fd8d0";
const HITSOUND_COLOUR: &str = "#f0a040";

/// v3's fader scale: dB at a place from the top (0) to the bottom (1) of the travel.
const FADER_STOPS: [(f64, f64); 8] = [(6.0, 0.0), (0.0, 0.14), (-5.0, 0.27), (-10.0, 0.4), (-20.0, 0.6), (-30.0, 0.75), (-40.0, 0.85), (-60.0, 1.0)];
const SCALE_MARKS: [(&str, f64); 8] = [("6", 0.0), ("0", 0.14), ("5", 0.27), ("10", 0.4), ("20", 0.6), ("30", 0.75), ("40", 0.85), ("∞", 1.0)];
/// The EBU/REAPER-style meter: dB to the bar's fill.
const METER_STOPS: [(f64, f64); 8] = [(0.0, 1.0), (-6.0, 0.85), (-12.0, 0.70), (-18.0, 0.55), (-24.0, 0.42), (-36.0, 0.24), (-48.0, 0.10), (-60.0, 0.0)];

fn to_db(gain: f64) -> f64 {
    if gain > 0.0 { 20.0 * gain.log10() } else { f64::NEG_INFINITY }
}

fn to_gain(db: f64) -> f64 {
    if db == f64::NEG_INFINITY { 0.0 } else { 10f64.powf(db / 20.0) }
}

/// `dbText`: "−3.10", "0.00" (never "−0.00"), or "−∞" for silence.
pub fn db_text(gain: f64) -> String {
    let db = to_db(gain);
    if db == f64::NEG_INFINITY {
        return "−∞".into();
    }
    let text = format!("{db:.2}");
    if text == "-0.00" { "0.00".into() } else { text.replacen('-', "−", 1) }
}

/// Peak box readout: `db_text(peak)` above the `-60 dB` floor (`> 0.001`), else `"−∞"` so silent
/// strips and the master output never show a blank peak box.
pub fn peak_text(peak: f64) -> String {
    if peak.is_finite() && peak > 0.001 { db_text(peak) } else { "−∞".into() }
}

/// `faderPosition`: where a gain sits on the fader's travel (0 top, 1 bottom).
pub fn fader_position(gain: f64) -> f64 {
    let db = to_db(gain);
    if db >= FADER_STOPS[0].0 {
        return 0.0;
    }
    for k in 1..FADER_STOPS.len() {
        let ((db0, p0), (db1, p1)) = (FADER_STOPS[k - 1], FADER_STOPS[k]);
        if db >= db1 {
            return p0 + (db0 - db) / (db0 - db1) * (p1 - p0);
        }
    }
    1.0
}

/// `positionGain`: the gain at a place on the travel, held to `min..=max`.
pub fn position_gain(position: f64, min: f64, max: f64) -> f64 {
    if position >= 1.0 {
        return 0f64.clamp(min, max);
    }
    let p = position.max(0.0);
    for k in 1..FADER_STOPS.len() {
        let ((db0, p0), (db1, p1)) = (FADER_STOPS[k - 1], FADER_STOPS[k]);
        if p <= p1 {
            return to_gain(db0 - (p - p0) / (p1 - p0) * (db0 - db1)).clamp(min, max);
        }
    }
    0f64.clamp(min, max)
}

/// `meterPosition`: a peak level's fill of the meter.
pub fn meter_position(level: f64) -> f64 {
    if level.is_nan() || level <= 0.0 {
        return 0.0;
    }
    let db = to_db(level);
    if db >= METER_STOPS[0].0 {
        return 1.0;
    }
    for k in 1..METER_STOPS.len() {
        let ((db0, pos0), (db1, pos1)) = (METER_STOPS[k - 1], METER_STOPS[k]);
        if db >= db1 {
            return pos1 + (db - db1) / (db0 - db1) * (pos0 - pos1);
        }
    }
    0.0
}

/// `meterPct`: the meter's fill in whole percent (nothing under 0.0005).
pub fn meter_pct(level: f64) -> u32 {
    if level > 0.0005 { (meter_position(level) * 100.0 + 0.5).floor() as u32 } else { 0 }
}

/// `stepGain`: a gain moved by `db`; below -60 dB it is silence.
pub fn step_gain(gain: f64, db: f64, min: f64, max: f64) -> f64 {
    let next = if to_db(gain) == f64::NEG_INFINITY { if db > 0.0 { -60.0 } else { f64::NEG_INFINITY } } else { to_db(gain) + db };
    (if next < -60.0 { 0.0 } else { to_gain(next) }).clamp(min, max)
}

/// `faderReach`: the travel a gain range reaches (above `top` and below `bottom` it can't go).
pub fn fader_reach(min: f64, max: f64) -> (f64, f64) {
    (fader_position(max), fader_position(min))
}

/// `stripShades`: a strip's colour, fill (20 % on the strip ground), selected fill (42 %) and edge.
pub fn strip_shades(colour: Option<&str>) -> [String; 4] {
    let strip = crate::colour::lane_shades(colour).strip;
    let mix = |p, base| crate::colour::mix_into_canvas(&strip, p, base);
    [strip.clone(), mix(20.0, "#181818"), mix(42.0, "#181818"), mix(30.0, "#151515")]
}

/// `stripFxKey`: the FX strip a lane's inserts belong to: its own `lane:` key, else `lane:` and its
/// colour key, else `lane:` and its source key.
pub fn strip_fx_key(fx_key: &str, colour_key: &str, source_key: &str) -> Option<String> {
    if fx_key.starts_with("lane:") {
        Some(fx_key.to_string())
    } else if !colour_key.is_empty() {
        Some(format!("lane:{colour_key}"))
    } else if !source_key.is_empty() {
        Some(format!("lane:{source_key}"))
    } else {
        None
    }
}

impl Mixer {
    /// Opens the Mixer tab with the FX state read fresh.
    pub fn open(&mut self) {
        self.open = true;
        self.fx = None;
    }
}

/// `faderKey`: the gain a key moves a fader to: arrows a step, Page six, Home and End the ends;
/// `None` when the key (or a Ctrl, Alt or Cmd chord) belongs to the editor.
pub fn fader_key(key: egui::Key, modifiers: egui::Modifiers, gain: f64, min: f64, max: f64) -> Option<f64> {
    if modifiers.ctrl || modifiers.alt || modifiers.mac_cmd || modifiers.command {
        return None;
    }
    let step = match key {
        egui::Key::ArrowUp | egui::Key::ArrowRight => 1.0,
        egui::Key::ArrowDown | egui::Key::ArrowLeft => -1.0,
        egui::Key::PageUp => 6.0,
        egui::Key::PageDown => -6.0,
        egui::Key::Home => return Some(min),
        egui::Key::End => return Some(max),
        _ => return None,
    };
    Some(step_gain(gain, step, min, max))
}

/// `wetDryPercent`: an insert's mix in whole percent.
pub fn wet_dry_percent(wet_dry: f64) -> u32 {
    if wet_dry.is_nan() { 100 } else { (wet_dry.clamp(0.0, 1.0) * 100.0 + 0.5).floor() as u32 }
}

/// `latencyLabel`: "512 smp (10.7 ms)", or "0 smp".
pub fn latency_label(samples: f64, sample_rate: f64) -> String {
    let n = (samples + 0.5).floor().max(0.0);
    let sr = if sample_rate > 0.0 { sample_rate } else { 44100.0 }.max(1.0);
    if n == 0.0 { "0 smp".into() } else { format!("{n} smp ({:.1} ms)", n * 1000.0 / sr) }
}

/// The Mixer's state between frames: whether it shows, the strip whose FX are open, the FX state.
#[derive(Default)]
pub struct Mixer {
    pub open: bool,
    /// The spectrum panel beside the master strip.
    pub spectrum: crate::spectrum::Spectrum,
    fx_strip: Option<(String, String)>,
    /// The FX state, read again when the mixer opens and for another map.
    fx: Option<MixerFxSnapshot>,
    fx_for: Option<std::path::PathBuf>,
    effect: usize,
    fx_error: Option<String>,
}

/// Estimates a lane strip's live meter peak from its hits near `playhead_ms` (exponential decay
/// over 220 ms, weighted by hit volume, lane gain, and hitsounds bus gain).
pub(crate) fn estimate_lane_peak(hits_ms: &[f64], gains: &[i32], playhead_ms: f64, lane_gain: f64, bus_gain: f64) -> f64 {
    if hits_ms.is_empty() || lane_gain <= 0.0 || bus_gain <= 0.0 {
        return 0.0;
    }
    let end = hits_ms.partition_point(|&t| t <= playhead_ms);
    let mut peak = 0.0f64;
    for i in (0..end).rev() {
        let age = playhead_ms - hits_ms[i];
        if age > 220.0 {
            break;
        }
        let vol = f64::from(gains.get(i).copied().unwrap_or(100).clamp(0, 100)) / 100.0;
        let decay = (-age / 85.0).exp();
        peak = peak.max(vol * lane_gain * bus_gain * decay);
    }
    peak.min(1.2)
}

const METER_GREEN: Color32 = Color32::from_rgb(0x34, 0xc7, 0x59);
const METER_HOT: Color32 = Color32::from_rgb(0xff, 0xd6, 0x0a);
const METER_CLIP: Color32 = Color32::from_rgb(0xff, 0x45, 0x3a);
const FADER_CAP: Color32 = Color32::from_rgb(0xcd, 0xcd, 0xcd);
const FADER_LINE: Color32 = Color32::from_rgb(0x3c, 0x3c, 0x3c);
const TRACK_BLACK: Color32 = Color32::from_rgb(0x0a, 0x0a, 0x0a);

fn meter_colour(peak: f64) -> Color32 {
    if peak >= 0.98 {
        METER_CLIP
    } else if peak >= 0.5 {
        METER_HOT
    } else {
        METER_GREEN
    }
}

/// Exact Tauri `Fader.svelte` block: 30 px recessed slot with 22×12 `#cdcdcd` cap, middle right-aligned
/// 9 px scale marks, and right 11 px stereo L/R meter (`#0a0a0a`, 1 px pad, 1 px gap).
fn fader_in_rect(
    ui: &mut egui::Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    gain: f64,
    (min, max): (f64, f64),
    (peak_l, peak_r): (f64, f64),
) -> (Option<f64>, bool) {
    let p = &crate::theme::palette();
    let slot = Rect::from_min_max(rect.min, Pos2::new(rect.left() + 30.0, rect.bottom()));
    let meter = Rect::from_min_max(Pos2::new(rect.right() - 11.0, rect.top()), rect.max);
    let scale_right = meter.left() - 4.0;
    let travel = (slot.height() - 12.0).max(1.0);
    let response = ui.interact(slot, ui.scope_id().with(("mixer-fader", id)), egui::Sense::click_and_drag());
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    let painter = ui.painter_at(rect.expand(2.0));
    let (top, bottom) = fader_reach(min, max);
    // Slot background (`rgba(0,0,0,0.4)`) + unreachable reach dimming + 2 px `#0a0a0a` center track.
    painter.rect_filled(slot, 3.0, Color32::from_black_alpha(102));
    if top > 0.0 {
        let r = Rect::from_min_max(Pos2::new(slot.left() + 2.0, slot.top() + 6.0), Pos2::new(slot.right() - 2.0, slot.top() + 6.0 + top as f32 * travel));
        painter.rect_filled(r, 0.0, Color32::from_black_alpha(115));
        painter.hline(r.left()..=r.right(), r.bottom(), Stroke::new(1.0, p.muted));
    }
    if bottom < 1.0 {
        let r = Rect::from_min_max(Pos2::new(slot.left() + 2.0, slot.top() + 6.0 + bottom as f32 * travel), Pos2::new(slot.right() - 2.0, slot.bottom() - 6.0));
        painter.rect_filled(r, 0.0, Color32::from_black_alpha(115));
        painter.hline(r.left()..=r.right(), r.top(), Stroke::new(1.0, p.muted));
    }
    let track = Rect::from_min_max(Pos2::new(slot.center().x - 1.0, slot.top() + 6.0), Pos2::new(slot.center().x + 1.0, slot.bottom() - 6.0));
    painter.rect_filled(track, 1.0, TRACK_BLACK);
    // 22×12 `#cdcdcd` cap with centered 1 px `#3c3c3c` line and subtle shadow.
    let cap_y = slot.top() + 6.0 + fader_position(gain) as f32 * travel;
    let cap = Rect::from_center_size(Pos2::new(slot.center().x, cap_y), egui::vec2(22.0, 12.0));
    painter.rect_filled(cap.translate(egui::vec2(0.0, 1.0)), 2.0, Color32::from_black_alpha(128));
    painter.rect_filled(cap, 2.0, FADER_CAP);
    painter.hline(cap.left()..=cap.right(), cap.center().y, Stroke::new(1.0, FADER_LINE));
    // Scale marks: right-aligned 9 px `#98989f` between slot and meter.
    for (mark, at) in SCALE_MARKS {
        let y = slot.top() + 6.0 + at as f32 * travel;
        painter.text(Pos2::new(scale_right, y), Align2::RIGHT_CENTER, mark, FontId::proportional(9.0), p.muted);
    }
    // 11 px stereo L/R meter (`#0a0a0a`, 1 px pad, 1 px gap).
    painter.rect_filled(meter, 2.0, TRACK_BLACK);
    let ch_w = ((meter.width() - 3.0) / 2.0).max(2.0);
    for (i, peak) in [peak_l, peak_r].into_iter().enumerate() {
        let ch = Rect::from_min_max(
            Pos2::new(meter.left() + 1.0 + i as f32 * (ch_w + 1.0), meter.top() + 1.0),
            Pos2::new(meter.left() + 1.0 + i as f32 * (ch_w + 1.0) + ch_w, meter.bottom() - 1.0),
        );
        painter.rect_filled(ch, 1.0, Color32::from_white_alpha(10));
        let fill = meter_pct(peak) as f32 / 100.0;
        if fill > 0.0 {
            painter.rect_filled(Rect::from_min_max(Pos2::new(ch.left(), ch.bottom() - fill * ch.height()), ch.max), 1.0, meter_colour(peak));
        }
    }
    let mut next = None;
    if let Some(q) = response.interact_pointer_pos().filter(|_| response.dragged() || response.clicked()) {
        next = Some(position_gain(f64::from((q.y - slot.top() - 6.0) / travel), min, max));
    }
    if response.hovered() {
        let pressed = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => fader_key(*key, *modifiers, gain, min, max),
                egui::Event::MouseWheel { delta, modifiers, .. } if modifiers.alt && delta.y != 0.0 => {
                    Some(step_gain(gain, if delta.y > 0.0 { 0.5 } else { -0.5 }, min, max))
                }
                _ => None,
            })
        });
        if pressed.is_some() {
            next = pressed;
        }
    }
    let next = next.filter(|g| (g - gain).abs() >= 0.0005).map(|g| g.clamp(min, max));
    let committed = response.drag_stopped() || (next.is_some() && !response.dragged());
    (next, committed)
}

#[derive(Clone, Copy)]
enum StripIcon {
    Song,
    Hitsounds,
    Lane(crate::lanes::LaneIcon),
}

fn draw_strip_icon(painter: &egui::Painter, rect: Rect, kind: StripIcon, colour: Color32) {
    let ink = Stroke::new(1.3, colour);
    let s = rect.width() / 16.0;
    let p = |x: f32, y: f32| Pos2::new(rect.left() + x * s, rect.top() + y * s);
    match kind {
        StripIcon::Song => {
            for (x, y0, y1) in [(2.0, 7.0, 9.0), (4.5, 5.5, 10.5), (7.0, 3.0, 13.0), (9.5, 5.0, 11.0), (12.0, 6.5, 9.5), (14.0, 7.5, 8.5)] {
                painter.line_segment([p(x, y0), p(x, y1)], ink);
            }
        }
        StripIcon::Hitsounds => {
            painter.circle_stroke(rect.center(), 4.5 * s, ink);
            painter.circle_stroke(rect.center(), 1.8 * s, ink);
        }
        StripIcon::Lane(kind) => crate::timeline::draw_lane_icon(painter, rect, kind, colour),
    }
}

/// What a strip asked for.
enum StripAsk {
    Gain(f64),
    CommitGain,
    Mute,
    Solo,
    Fx,
    Select,
}

/// One strip after `MixerStrip.svelte`: 84 px wide, full-width 24 px M/S and 24 px FX bars (the
/// 24 px click target; Tauri drew 20 and 15 px), flex fader with 30 px slot + 11 px stereo meter, 16 px dB boxes, optional sample
/// subtitle when height allows, 14 px foot with 12×12 per-lane icon, and full-bleed 22 px
/// color-coded bottom name plate (`#000` ink).
/// The M/S and FX bars' height: the 24 px click target.
const STRIP_BUTTON_H: f32 = 24.0;

#[expect(clippy::too_many_arguments, reason = "a strip's parts, as the Tauri MixerStrip props")]
fn strip(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + Copy + std::fmt::Debug,
    height: f32,
    name: &str,
    subtitle: Option<&str>,
    foot: (&str, &str),
    icon: StripIcon,
    colour: Option<&str>,
    (muted, solo, selected, quiet): (bool, bool, bool, bool),
    gain: f64,
    range: (f64, f64),
    peak: f64,
    fx: Option<usize>,
    fx_open: bool,
) -> Vec<StripAsk> {
    let p = &crate::theme::palette();
    let mut asks = Vec::new();
    let [strip_hex, fill_hex, lit_hex, edge_hex] = strip_shades(colour);
    let strip_col = crate::colour::colour32(&strip_hex, 255);
    let bg_col = crate::colour::colour32(if selected { &lit_hex } else { &fill_hex }, 255);
    let border_col = if selected { strip_col } else { crate::colour::colour32(&edge_hex, 255) };

    let (rect, _) = ui.allocate_exact_size(egui::vec2(84.0, height), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, bg_col);

    let x0 = rect.left() + 5.0;
    let inner_w = rect.width() - 10.0;
    let mut y = rect.top() + 5.0;

    // 24 px equal-split M / S row (`gap: 3 px`, `radius: 3 px`).
    let half_w = (inner_w - 3.0) / 2.0;
    let ms_idle = Color32::from_black_alpha(128);
    let ms_edge = Color32::from_white_alpha(36);
    for (slot_i, (label, on, on_fill, tip, ask)) in
        [("M", muted, p.accent, format!("Mute {name}"), StripAsk::Mute), ("S", solo, p.warning, format!("Solo {name}"), StripAsk::Solo)].into_iter().enumerate()
    {
        let r = Rect::from_min_size(Pos2::new(x0 + slot_i as f32 * (half_w + 3.0), y), egui::vec2(half_w, STRIP_BUTTON_H));
        let resp = ui.interact(r, ui.scope_id().with(("strip-ms", id, slot_i)), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &tip));
        let resp = resp.on_hover_text(tip);
        let fill = if on {
            on_fill
        } else if resp.hovered() {
            p.hover
        } else {
            ms_idle
        };
        let stroke = if on { Stroke::NONE } else { Stroke::new(1.0, ms_edge) };
        painter.rect(r, 3.0, fill, stroke, egui::StrokeKind::Inside);
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            crate::theme::semibold(12.0),
            if on { if on_fill == p.accent { p.accent_ink } else { Color32::BLACK } } else { p.secondary },
        );
        if resp.clicked() {
            asks.push(ask);
        }
    }
    y += STRIP_BUTTON_H + 4.0;

    // Full-width 24 px FX bar (`radius: 3 px`, `11 px` semibold).
    if let Some(count) = fx {
        let r = Rect::from_min_size(Pos2::new(x0, y), egui::vec2(inner_w, STRIP_BUTTON_H));
        let tip = format!("FX inserts for {name}");
        let resp = ui.interact(r, ui.scope_id().with(("strip-fx", id)), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, fx_open, &tip));
        let resp = resp.on_hover_text(tip);
        let fill = if fx_open {
            p.accent
        } else if resp.hovered() {
            p.hover
        } else {
            ms_idle
        };
        let stroke = if fx_open { Stroke::NONE } else { Stroke::new(1.0, ms_edge) };
        let ink = if fx_open {
            p.accent_ink
        } else if count > 0 {
            p.accent_text_on(p.hover)
        } else {
            p.secondary
        };
        painter.rect(r, 3.0, fill, stroke, egui::StrokeKind::Inside);
        let label = if count > 0 { format!("FX {count}") } else { "FX".into() };
        painter.text(r.center(), Align2::CENTER_CENTER, label, crate::theme::semibold(11.0), ink);
        if resp.clicked() {
            asks.push(StripAsk::Fx);
        }
        y += STRIP_BUTTON_H + 4.0;
    }

    // Dimmed 16 px pan placeholder when height allows (matches `MixerStrip.svelte` `.box.pan.off`).
    if height >= 245.0 {
        let pan_r = Rect::from_min_size(Pos2::new(x0, y), egui::vec2(inner_w, 16.0));
        painter.rect_filled(pan_r, 3.0, Color32::from_black_alpha(52));
        y += 20.0;
    }

    // Bottom-up fixed rows: 22 px full-bleed name plate, 14 px foot metadata, optional sample
    // filename subtitle when space allows, and 16 px dB boxes.
    let plate = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 22.0), rect.max);
    let plate_fill = if quiet { p.disabled } else { strip_col };
    painter.rect_filled(plate, egui::CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 }, plate_fill);
    let mut name_job = egui::text::LayoutJob::simple_singleline(name.to_string(), crate::theme::semibold(11.0), Color32::BLACK);
    name_job.wrap = egui::text::TextWrapping::truncate_at_width((plate.width() - 12.0).max(10.0));
    let name_g = ui.fonts_mut(|f| f.layout_job(name_job));
    painter.galley(Pos2::new(plate.left() + 6.0, plate.center().y - name_g.size().y / 2.0), name_g, Color32::BLACK);
    let is_lane = matches!(icon, StripIcon::Lane(_));
    let plate_tip = match (is_lane, subtitle) {
        (true, Some(sample)) => format!("{name}\n{sample}\nClick to select lane"),
        (true, None) => format!("{name}\nClick to select lane"),
        (false, _) => name.to_string(),
    };
    if ui.interact(plate, ui.scope_id().with(("strip-select", id)), egui::Sense::click()).on_hover_text(plate_tip).clicked() {
        asks.push(StripAsk::Select);
    }

    // 14 px foot metadata (`12×12` per-lane icon + set name left, lane number right).
    let foot_r = Rect::from_min_max(Pos2::new(x0 + 2.0, plate.top() - 4.0 - 14.0), Pos2::new(rect.right() - 7.0, plate.top() - 4.0));
    let icon_r = Rect::from_min_size(Pos2::new(foot_r.left(), foot_r.center().y - 6.0), egui::vec2(12.0, 12.0));
    draw_strip_icon(&painter, icon_r, icon, strip_col);
    let set_short = foot.0.trim_end_matches(" · skin");
    if !set_short.is_empty() {
        let mut set_job = egui::text::LayoutJob::simple_singleline(set_short.to_string(), crate::theme::semibold(10.0), p.secondary);
        set_job.wrap = egui::text::TextWrapping::truncate_at_width((foot_r.width() - 28.0).max(8.0));
        let set_g = ui.fonts_mut(|f| f.layout_job(set_job));
        painter.galley(Pos2::new(icon_r.right() + 3.0, foot_r.center().y - set_g.size().y / 2.0), set_g, p.secondary);
    }
    if !foot.1.is_empty() {
        painter.text(Pos2::new(foot_r.right(), foot_r.center().y), Align2::RIGHT_CENTER, foot.1, crate::theme::semibold(10.0), p.secondary);
    }
    if !foot.0.is_empty() || subtitle.is_some() {
        let foot_tip = match (foot.0.is_empty(), subtitle) {
            (false, Some(sample)) => format!("{}\n{sample}", foot.0),
            (false, None) => foot.0.to_string(),
            (true, Some(sample)) => sample.to_string(),
            (true, None) => String::new(),
        };
        ui.interact(foot_r, ui.scope_id().with(("strip-foot", id)), egui::Sense::hover()).on_hover_text(foot_tip);
    }

    // Optional muted sample filename subtitle when the strip is tall enough.
    let box_bottom = if let Some(sample) = subtitle.filter(|_| height >= 230.0) {
        let sub_r = Rect::from_min_max(Pos2::new(x0 + 2.0, foot_r.top() - 2.0 - 11.0), Pos2::new(rect.right() - 7.0, foot_r.top() - 2.0));
        let mut sub_job = egui::text::LayoutJob::simple_singleline(sample.to_string(), FontId::proportional(9.5), p.muted);
        sub_job.wrap = egui::text::TextWrapping::truncate_at_width(sub_r.width().max(8.0));
        let sub_g = ui.fonts_mut(|f| f.layout_job(sub_job));
        painter.galley(Pos2::new(sub_r.left(), sub_r.center().y - sub_g.size().y / 2.0), sub_g, p.muted);
        ui.interact(sub_r, ui.scope_id().with(("strip-sub", id)), egui::Sense::hover()).on_hover_text(sample);
        sub_r.top() - 3.0
    } else {
        foot_r.top() - 4.0
    };

    // 16 px dB readout boxes (left: gain dB, right: peak dB or muted "−∞" when silent).
    let box_y = box_bottom - 16.0;
    let level_r = Rect::from_min_size(Pos2::new(x0, box_y), egui::vec2(half_w, 16.0));
    let peak_r = Rect::from_min_size(Pos2::new(x0 + half_w + 3.0, box_y), egui::vec2(half_w, 16.0));
    painter.rect_filled(level_r, 3.0, Color32::from_black_alpha(115));
    painter.text(level_r.center(), Align2::CENTER_CENTER, db_text(gain), FontId::proportional(10.0), p.text);
    let has_peak = peak.is_finite() && peak > 0.001;
    painter.rect_filled(peak_r, 3.0, Color32::from_black_alpha(if has_peak { 115 } else { 52 }));
    painter.text(peak_r.center(), Align2::CENTER_CENTER, peak_text(peak), FontId::proportional(10.0), if has_peak { p.text } else { p.muted });

    // Fader fills the remaining vertical space cleanly between top bars and dB boxes (40 px at
    // least, which still clears the dB boxes on the shortest 166 px strip).
    let fader_bottom = (box_y - 4.0).max(y + 40.0);
    let fader_rect = Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x0 + inner_w, fader_bottom));
    let (next, committed) = fader_in_rect(ui, fader_rect, id, gain, range, (peak, peak));
    if let Some(next) = next {
        asks.push(StripAsk::Gain(next));
    }
    if committed {
        asks.push(StripAsk::CommitGain);
    }

    // 1 px inset border drawn last so it crisply frames the strip and plate.
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, border_col), egui::StrokeKind::Inside);
    asks
}

/// The Mixer tab: `#0e0e10` container, `12 px` padding, `2 px`-spaced `84 px` strips, optional FX
/// wrapper bar and Spectrum panel, and pinned `180 px` Master output card on the right.
pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, lanes: &Lanes, mixer: &mut Mixer) {
    let p = &crate::theme::palette();
    let prefs = app.preferences().clone();
    let (master_peak, song_peak, hitsound_peak) = app.audio_peaks();
    let (master_l, master_r, phase_corr) = match app.audio_telemetry() {
        Some(t) => {
            let (l, r) = t.stereo_peaks();
            let pc = t.phase_correlation();
            (f64::from(l), f64::from(r), pc.is_finite().then_some(f64::from(pc)))
        }
        None => (f64::from(master_peak), f64::from(master_peak), None),
    };
    let playing = app.is_playing();
    let path = app.document().map(|d| d.path.clone());
    if mixer.fx_for != path {
        mixer.fx_for = path;
        mixer.fx = None;
        mixer.fx_strip = None;
    }
    if mixer.fx.is_none() {
        mixer.fx = Some(app.mixer_fx_snapshot());
    }
    let fx_count = |mixer: &Mixer, key: &str| mixer.fx.as_ref().and_then(|f| f.strips.get(key)).map_or(0, Vec::len);
    let fx_open = |mixer: &Mixer, key: &str| mixer.fx_strip.as_ref().is_some_and(|s| s.0 == key);
    let toggle_fx = |mixer: &mut Mixer, key: &str, label: &str| {
        mixer.fx_strip = if fx_open(mixer, key) { None } else { Some((key.to_string(), label.to_string())) };
    };

    egui::Frame::new().fill(p.canvas).inner_margin(12).show(ui, |ui| {
        let inner_h = ui.available_height().max(180.0);
        let right_w = 180.0 + if mixer.fx_strip.is_some() { 328.0 } else { 0.0 } + if mixer.spectrum.open { 272.0 } else { 0.0 };
        let strips_w = (ui.available_width() - right_w - 12.0).max(160.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;

            // Scrollable channel strips (`gap: 2 px`) with a visible solid horizontal scrollbar.
            ui.allocate_ui_with_layout(egui::vec2(strips_w, inner_h), egui::Layout::left_to_right(egui::Align::Min), |ui| {
                let mut scroll = egui::style::ScrollStyle::solid();
                scroll.bar_width = 8.0;
                scroll.bar_inner_margin = 4.0;
                scroll.bar_outer_margin = 0.0;
                ui.spacing_mut().scroll = scroll;
                egui::ScrollArea::horizontal()
                    .id_salt("mixer-strips")
                    .max_width(strips_w)
                    .max_height(inner_h)
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let strip_h = (inner_h - 14.0).max(164.0);
                            for ask in strip(
                                ui,
                                "song",
                                strip_h,
                                "Song",
                                None,
                                ("", ""),
                                StripIcon::Song,
                                Some(SONG_COLOUR),
                                (prefs.song_muted, app.song_solo(), false, prefs.song_muted || (app.hitsounds_solo() && !app.song_solo())),
                                f64::from(prefs.song_gain),
                                (0.0, 1.0),
                                f64::from(song_peak),
                                Some(fx_count(mixer, "song")),
                                fx_open(mixer, "song"),
                            ) {
                                match ask {
                                    StripAsk::Gain(g) => {
                                        app.update_preferences(|p| p.song_gain = g.clamp(0.0, 1.0) as f32);
                                        app.gains_changed();
                                    }
                                    StripAsk::CommitGain => app.save_preferences(),
                                    StripAsk::Mute => {
                                        app.update_preferences(|p| p.song_muted = !p.song_muted);
                                        app.gains_changed();
                                        app.save_preferences();
                                    }
                                    StripAsk::Solo => app.set_song_solo(!app.song_solo()),
                                    StripAsk::Fx => toggle_fx(mixer, "song", "Song"),
                                    StripAsk::Select => {}
                                }
                            }
                            for ask in strip(
                                ui,
                                "hitsounds",
                                strip_h,
                                "Hitsounds",
                                None,
                                ("", ""),
                                StripIcon::Hitsounds,
                                Some(HITSOUND_COLOUR),
                                (prefs.hitsounds_muted, app.hitsounds_solo(), false, prefs.hitsounds_muted || (app.song_solo() && !app.hitsounds_solo())),
                                f64::from(prefs.hitsound_gain),
                                (0.0, 2.0),
                                f64::from(hitsound_peak),
                                Some(fx_count(mixer, "hitsounds")),
                                fx_open(mixer, "hitsounds"),
                            ) {
                                match ask {
                                    StripAsk::Gain(g) => {
                                        app.update_preferences(|p| p.hitsound_gain = g.clamp(0.0, 2.0) as f32);
                                        app.gains_changed();
                                    }
                                    StripAsk::CommitGain => app.save_preferences(),
                                    StripAsk::Mute => {
                                        app.update_preferences(|p| p.hitsounds_muted = !p.hitsounds_muted);
                                        app.gains_changed();
                                        app.save_preferences();
                                    }
                                    StripAsk::Solo => app.set_hitsounds_solo(!app.hitsounds_solo()),
                                    StripAsk::Fx => toggle_fx(mixer, "hitsounds", "Hitsounds"),
                                    StripAsk::Select => {}
                                }
                            }
                            let any_solo = lanes.rows.iter().any(|r| r.solo);
                            let playhead_ms = app.visual_position_ms();
                            let bus_gain = if prefs.hitsounds_muted { 0.0 } else { f64::from(prefs.hitsound_gain) };
                            let mut number = 0;
                            for header in &lanes.header {
                                let crate::lanes::HeaderRow::Lane(index) = header else { continue };
                                let row = &lanes.rows[*index];
                                number += 1;
                                if row.hits_ms.is_empty() {
                                    continue;
                                }
                                let lane = scene.and_then(|s| s.lanes.get(row.scene_row));
                                let gain = lane.map_or(1.0, |l| l.gain);
                                let key = lane.and_then(|l| strip_fx_key(&l.fx_key, &l.colour_key, &l.source_key));
                                let quiet = row.muted || (any_solo && !row.solo);
                                let peak = if playing && !quiet { estimate_lane_peak(&row.hits_ms, &row.gains, playhead_ms, gain, bus_gain) } else { 0.0 };
                                let selected = row.members.contains(&app.active_lane());
                                let open = key.as_deref().is_some_and(|k| fx_open(mixer, k));
                                let count = key.as_deref().map(|k| fx_count(mixer, k));
                                let icon = StripIcon::Lane(row.icon);
                                for ask in strip(
                                    ui,
                                    row.scene_row,
                                    strip_h,
                                    &row.name,
                                    row.caption.as_deref(),
                                    (&row.set, &number.to_string()),
                                    icon,
                                    row.colour.as_deref(),
                                    (row.muted, row.solo, selected, quiet),
                                    gain,
                                    (0.0, 2.0),
                                    peak,
                                    count,
                                    open,
                                ) {
                                    match ask {
                                        StripAsk::Gain(g) => dawsu_application::presentation::set_row_gain(app, row.scene_row, g as f32),
                                        StripAsk::CommitGain => {}
                                        StripAsk::Mute | StripAsk::Solo => {
                                            let lanes: Vec<_> =
                                                row.keys.iter().filter_map(|k| dawsu_application::presentation::lane_by_key(app, k).ok()).collect();
                                            let clicked = lanes.first().cloned();
                                            dawsu_application::presentation::mix_lanes(
                                                app,
                                                lanes,
                                                if matches!(ask, StripAsk::Mute) { "mute" } else { "solo" },
                                                clicked,
                                            );
                                        }
                                        StripAsk::Fx => {
                                            if let Some(k) = &key {
                                                toggle_fx(mixer, k, &row.name);
                                            }
                                        }
                                        StripAsk::Select => app.set_active_lane(row.scene_row),
                                    }
                                }
                            }
                        });
                    });
            });

            if mixer.fx_strip.is_some() {
                fx_bar(ui, app, mixer, inner_h);
            }
            if mixer.spectrum.open {
                egui::Frame::new().fill(p.panel).corner_radius(4).stroke(Stroke::new(1.0, p.border)).inner_margin(8).show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(244.0);
                        ui.set_min_height((inner_h - 16.0).max(160.0));
                        mixer.spectrum.show(ui, app);
                    });
                });
            }

            // Pinned 180 px Master output card (`Mixer.svelte` `.master`).
            let master_fx_count = fx_count(mixer, "master");
            let master_fx_open = fx_open(mixer, "master");
            let mut want_master_fx = false;
            let mut want_spectrum = false;
            egui::Frame::new().fill(p.panel).corner_radius(4).stroke(Stroke::new(1.0, p.border)).inner_margin(12).show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(156.0);
                    ui.set_height((inner_h - 24.0).max(160.0));
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(RichText::new("Master output").size(12.0).family(crate::theme::semi_family()).color(p.text));
                    let dev = app.device_name().to_string();
                    if !dev.is_empty() {
                        let mut job = egui::text::LayoutJob::simple_singleline(dev.clone(), FontId::proportional(11.5), p.secondary);
                        job.wrap = egui::text::TextWrapping::truncate_at_width(156.0);
                        let g = ui.fonts_mut(|f| f.layout_job(job));
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(156.0, g.size().y), egui::Sense::hover());
                        ui.painter().galley(r.min, g, p.secondary);
                        resp.on_hover_text(dev);
                    }
                    ui.add_space(4.0);
                    let body_h = ui.available_height().clamp(120.0, 165.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let (fader_r, _) = ui.allocate_exact_size(egui::vec2(65.0, body_h.min(150.0)), egui::Sense::hover());
                        let (next, committed) = fader_in_rect(ui, fader_r, "master", f64::from(prefs.master_gain), (0.2, 1.0), (master_l, master_r));
                        if let Some(next) = next {
                            app.update_preferences(|p| p.master_gain = next.clamp(0.2, 1.0) as f32);
                            app.gains_changed();
                        }
                        if committed {
                            app.save_preferences();
                        }
                        ui.vertical(|ui| {
                            ui.set_width(81.0);
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let draw_box = |ui: &mut egui::Ui, text: String, dimmed: bool| {
                                let (r, _) = ui.allocate_exact_size(egui::vec2(81.0, 18.0), egui::Sense::hover());
                                ui.painter().rect_filled(r, 3.0, Color32::from_black_alpha(if dimmed { 52 } else { 115 }));
                                if !text.is_empty() {
                                    ui.painter().text(
                                        r.center(),
                                        Align2::CENTER_CENTER,
                                        text,
                                        FontId::proportional(11.0),
                                        if dimmed { p.muted } else { p.text },
                                    );
                                }
                            };
                            ui.label(RichText::new("Level").size(11.0).color(p.muted));
                            draw_box(ui, db_text(f64::from(prefs.master_gain)), false);
                            ui.label(RichText::new("Peak").size(11.0).color(p.muted));
                            let has_peak = master_peak.is_finite() && master_peak > 0.001;
                            draw_box(ui, peak_text(f64::from(master_peak)), !has_peak);

                            // Stereo peak bars (2× 4 px, gap 3 px).
                            ui.add_space(2.0);
                            for pk in [master_l, master_r] {
                                let (r, _) = ui.allocate_exact_size(egui::vec2(81.0, 4.0), egui::Sense::hover());
                                ui.painter().rect_filled(r, 2.0, Color32::from_black_alpha(115));
                                let frac = meter_pct(pk) as f32 / 100.0;
                                if frac > 0.0 {
                                    ui.painter().rect_filled(Rect::from_min_size(r.min, egui::vec2(r.width() * frac, r.height())), 2.0, meter_colour(pk));
                                }
                            }
                            // Phase correlation bar (4 px, center tick + 4×6 indicator).
                            ui.add_space(2.0);
                            let (pr, _) = ui.allocate_exact_size(egui::vec2(81.0, 6.0), egui::Sense::hover());
                            let bar = Rect::from_min_size(Pos2::new(pr.left(), pr.top() + 1.0), egui::vec2(pr.width(), 4.0));
                            ui.painter().rect_filled(bar, 2.0, Color32::from_black_alpha(if phase_corr.is_some() { 115 } else { 52 }));
                            ui.painter().vline(bar.center().x, bar.top()..=bar.bottom(), Stroke::new(1.0, Color32::from_white_alpha(41)));
                            let frac = phase_corr.map_or(0.5, |c| ((c.clamp(-1.0, 1.0) + 1.0) * 0.5) as f32);
                            let dot_x = bar.left() + frac * bar.width();
                            let dot_col = if phase_corr.is_some_and(|c| c < 0.0) {
                                METER_CLIP
                            } else if phase_corr.is_some() {
                                METER_GREEN
                            } else {
                                METER_GREEN.gamma_multiply(0.45)
                            };
                            ui.painter().rect_filled(Rect::from_center_size(Pos2::new(dot_x, bar.center().y), egui::vec2(4.0, 6.0)), 1.0, dot_col);

                            // Bottom 20 px FX / Spectrum tool buttons (sized so "Spectrum" never clips).
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                let fx_w = if master_fx_count > 0 { 30.0 } else { 26.0 };
                                let spec_w = 81.0 - 3.0 - fx_w;
                                let fx_label = if master_fx_count > 0 { format!("FX {master_fx_count}") } else { "FX".into() };
                                let tool_btn = |ui: &mut egui::Ui, w: f32, label: &str, active: bool, accent_text: bool, tip: &str| {
                                    let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 20.0), egui::Sense::click());
                                    let fill = if active {
                                        p.accent
                                    } else if resp.hovered() {
                                        p.hover
                                    } else {
                                        p.control
                                    };
                                    let ink = if active {
                                        p.accent_ink
                                    } else if accent_text {
                                        p.accent_text_on(fill)
                                    } else {
                                        p.secondary
                                    };
                                    ui.painter().rect_filled(r, 3.0, fill);
                                    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, crate::theme::semibold(9.5), ink);
                                    resp.on_hover_text(tip).clicked()
                                };
                                if tool_btn(ui, fx_w, &fx_label, master_fx_open, master_fx_count > 0, "FX inserts for Master") {
                                    want_master_fx = true;
                                }
                                if tool_btn(ui, spec_w, "Spectrum", mixer.spectrum.open, false, "The master output's spectrum and pitch") {
                                    want_spectrum = true;
                                }
                            });
                        });
                    });
                });
            });
            if want_master_fx {
                toggle_fx(mixer, "master", "Master");
            }
            if want_spectrum {
                mixer.spectrum.toggle(app);
            }
        });
    });
}

/// The open strip's VST3 inserts (Tauri `PluginWrapperBar`): each insert's power, name, latency,
/// order, A/B bank, mix and window; Add FX from the scanned effects; the FX undo and redo.
fn fx_bar(ui: &mut egui::Ui, app: &mut Application, mixer: &mut Mixer, height: f32) {
    let p = &crate::theme::palette();
    let Some((key, label)) = mixer.fx_strip.clone() else { return };
    let Some(fx) = mixer.fx.clone() else { return };
    let slots = fx.strips.get(&key).cloned().unwrap_or_default();
    let mut result: Option<Result<MixerFxSnapshot, String>> = None;
    egui::Frame::new().fill(p.panel).corner_radius(4).stroke(Stroke::new(1.0, p.border)).inner_margin(10).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width(296.0);
            ui.set_height((height - 20.0).max(160.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{label} FX")).size(12.0).family(crate::theme::semi_family()).color(p.text));
                let strip_latency: u32 = slots.iter().map(|s| s.latency_samples).sum();
                ui.label(
                    RichText::new(format!(
                        "PDC {} · Strip {}",
                        latency_label(f64::from(fx.total_pdc_samples), f64::from(fx.sample_rate)),
                        latency_label(f64::from(strip_latency), f64::from(fx.sample_rate))
                    ))
                    .size(10.5)
                    .color(p.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::close_button(ui).clicked() {
                        mixer.fx_strip = None;
                    }
                });
            });
            ui.horizontal(|ui| {
                if crate::chrome::secondary_button(ui, "Undo", fx.can_undo).clicked() {
                    result = Some(app.mixer_fx_undo());
                }
                if crate::chrome::secondary_button(ui, "Redo", fx.can_redo).clicked() {
                    result = Some(app.mixer_fx_redo());
                }
            });
            if let Some(error) = &mixer.fx_error {
                ui.label(RichText::new(error).small().color(p.error));
            }
            egui::ScrollArea::vertical().id_salt("fx-slots").max_height((ui.available_height() - 32.0).max(40.0)).show(ui, |ui| {
                if slots.is_empty() {
                    ui.label(RichText::new("No VST3 insert effects on this strip yet.").size(11.5).color(p.muted));
                }
                for (index, slot) in slots.iter().enumerate() {
                    let id = slot.slot_id.clone();
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::Button::selectable(!slot.bypassed, if slot.bypassed { "Off" } else { "On" }).small())
                            .on_hover_text(format!("Soft bypass {}", slot.name))
                            .clicked()
                        {
                            result = Some(app.mixer_fx_set_bypass(&key, &id, !slot.bypassed));
                        }
                        ui.label(&slot.name).on_hover_text(&slot.plugin_path);
                        if !slot.available {
                            ui.label(RichText::new("Offline").small().color(p.warning));
                        } else if slot.latency_samples > 0 {
                            ui.label(RichText::new(format!("{} smp", slot.latency_samples)).small());
                        }
                        if ui.add_enabled(index > 0, egui::Button::new("↑").small()).clicked() {
                            result = Some(app.mixer_fx_move_insert(&key, &id, index - 1));
                        }
                        if ui.add_enabled(index + 1 < slots.len(), egui::Button::new("↓").small()).clicked() {
                            result = Some(app.mixer_fx_move_insert(&key, &id, index + 1));
                        }
                        if ui.add(egui::Button::new(RichText::new("✕").color(p.error)).small()).on_hover_text(format!("Remove {}", slot.name)).clicked() {
                            result = Some(app.mixer_fx_remove_insert(&key, &id));
                        }
                    });
                    ui.horizontal(|ui| {
                        let b = format!("{:?}", slot.active_bank).eq_ignore_ascii_case("b");
                        if ui.small_button(if b { "B" } else { "A" }).on_hover_text("Toggle the A/B bank").clicked() {
                            result = Some(app.mixer_fx_switch_ab(&key, &id));
                        }
                        if ui.small_button(if b { "B→A" } else { "A→B" }).on_hover_text("Copy the bank").clicked() {
                            result = Some(app.mixer_fx_copy_ab(&key, &id));
                        }
                        let mut mix = wet_dry_percent(f64::from(slot.wet_dry));
                        let slider = ui.add(egui::Slider::new(&mut mix, 0..=100).text("Mix").suffix("%"));
                        if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                            result = Some(app.mixer_fx_set_wet_dry(&key, &id, mix as f32 / 100.0));
                        }
                        if ui.add_enabled(slot.available, egui::Button::selectable(slot.editor_open, "UI").small()).clicked() {
                            result = Some(if slot.editor_open { app.mixer_fx_close_editor(&key, &id) } else { app.mixer_fx_open_editor(&key, &id) });
                        }
                        if ui.add(egui::Button::selectable(slot.pinned, "Pin").small()).clicked() {
                            result = Some(app.mixer_fx_set_pinned(&key, &id, !slot.pinned));
                        }
                    });
                }
            });
            ui.horizontal(|ui| {
                if fx.available_effects.is_empty() {
                    ui.label(RichText::new("Scan VST3 folders in Preferences to list effects.").small().weak());
                } else {
                    mixer.effect = mixer.effect.min(fx.available_effects.len() - 1);
                    let picked = &fx.available_effects[mixer.effect];
                    egui::ComboBox::from_id_salt("fx-effect").selected_text(&picked.name).width(190.0).show_ui(ui, |ui| {
                        for (i, effect) in fx.available_effects.iter().enumerate() {
                            let label = if effect.vendor.is_empty() { effect.name.clone() } else { format!("{} — {}", effect.name, effect.vendor) };
                            ui.selectable_value(&mut mixer.effect, i, label);
                        }
                    });
                    if crate::chrome::primary_button(ui, "Add FX", slots.len() < 8).clicked() {
                        result = Some(app.mixer_fx_add_insert(&key, picked.path.to_string_lossy().into_owned(), picked.uid.clone(), Some(picked.name.clone())));
                    }
                }
            });
        });
    });
    match result {
        Some(Ok(snapshot)) => {
            mixer.fx = Some(snapshot);
            mixer.fx_error = None;
        }
        Some(Err(error)) => mixer.fx_error = Some(error),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Recorded from the originals (lib/mixer.js, lib/mixerFx.js) run in Node, 2026-11-30.
    fn cases() -> Value {
        serde_json::from_str(include_str!("cases/mixer.json")).unwrap()
    }

    fn f(v: &Value) -> f64 {
        v.as_f64().unwrap_or(f64::NAN)
    }

    /// Floats as the JS gave them, to the last place.
    fn same(a: f64, b: f64) -> bool {
        a == b || (a - b).abs() <= 1e-12 * a.abs().max(1.0)
    }

    #[test]
    fn fader_and_meter_maths_match_the_js() {
        let c = cases();
        for x in c["mixerDb"].as_array().unwrap() {
            assert_eq!(db_text(f(&x[0])), x[1].as_str().unwrap(), "{x}");
        }
        for x in c["mixerFader"].as_array().unwrap() {
            assert!(same(fader_position(f(&x[0])), f(&x[1])), "{x} got {}", fader_position(f(&x[0])));
        }
        for x in c["mixerPositionGains"].as_array().unwrap() {
            let got = position_gain(f(&x[0]), f(&x[1]), f(&x[2]));
            assert!(same(got, f(&x[3])), "{x} got {got}");
        }
        for x in c["mixerMeters"].as_array().unwrap() {
            assert!(same(meter_position(f(&x[0])), f(&x[1])), "{x}");
            assert_eq!(u64::from(meter_pct(f(&x[0]))), x[2].as_u64().unwrap(), "{x}");
        }
        for x in c["mixerSteps"].as_array().unwrap() {
            let got = step_gain(f(&x[0]), f(&x[1]), f(&x[2]), f(&x[3]));
            assert!(same(got, f(&x[4])), "{x} got {got}");
        }
        for x in c["mixerReach"].as_array().unwrap() {
            let (top, bottom) = fader_reach(f(&x[0]), f(&x[1]));
            assert!(same(top, f(&x[2]["top"])) && same(bottom, f(&x[2]["bottom"])), "{x}");
        }
    }

    /// bottom-panel.test.mjs "arrow, Page, Home and End move a fader; other keys and modifiers go
    /// to the editor", with its own values.
    #[test]
    fn fader_keys_move_a_fader_and_leave_the_rest_to_the_editor() {
        use egui::{Key, Modifiers};
        let key = |k: Key, m: Modifiers| fader_key(k, m, 0.5, 0.2, 1.0);
        assert_eq!(key(Key::ArrowUp, Modifiers::NONE), Some(step_gain(0.5, 1.0, 0.2, 1.0)));
        assert_eq!(key(Key::ArrowLeft, Modifiers::NONE), Some(step_gain(0.5, -1.0, 0.2, 1.0)));
        assert_eq!(key(Key::PageDown, Modifiers::NONE), Some(step_gain(0.5, -6.0, 0.2, 1.0)));
        assert_eq!(key(Key::Home, Modifiers::NONE), Some(0.2));
        assert_eq!(key(Key::End, Modifiers::NONE), Some(1.0));
        assert_eq!(key(Key::ArrowUp, Modifiers::CTRL), None);
        assert_eq!(key(Key::A, Modifiers::NONE), None);
    }

    #[test]
    fn strip_shades_and_fx_labels_match_the_js() {
        let c = cases();
        for x in c["mixerShades"].as_array().unwrap() {
            let [colour, fill, selected, edge] = strip_shades(x[0].as_str());
            assert_eq!(
                [colour.as_str(), fill.as_str(), selected.as_str(), edge.as_str()],
                [x[1]["colour"].as_str().unwrap(), x[1]["fill"].as_str().unwrap(), x[1]["selected"].as_str().unwrap(), x[1]["edge"].as_str().unwrap()],
                "{x}"
            );
        }
        for x in c["fxWet"].as_array().unwrap() {
            assert_eq!(u64::from(wet_dry_percent(f(&x[0]))), x[1].as_u64().unwrap(), "{x}");
        }
        for x in c["fxLatency"].as_array().unwrap() {
            assert_eq!(latency_label(f(&x[0]), f(&x[1])), x[2].as_str().unwrap(), "{x}");
        }
        // The lane cases (song, hitsounds and master are their own keys, a strip with no lane none).
        for x in c["fxKeys"].as_array().unwrap().iter().filter(|x| x[0] == "lane" && x[1].is_object()) {
            let s = |k: &str| x[1][k].as_str().unwrap_or("").to_string();
            assert_eq!(strip_fx_key(&s("fxKey"), &s("colourKey"), &s("sourceKey")).as_deref(), x[2].as_str(), "{x}");
        }
    }

    #[test]
    fn peak_text_shows_minus_infinity_when_silent_and_db_when_active() {
        assert_eq!(peak_text(0.0), "−∞");
        assert_eq!(peak_text(0.001), "−∞");
        assert_eq!(peak_text(-0.5), "−∞");
        assert_eq!(peak_text(f64::NAN), "−∞");
        assert_eq!(peak_text(f64::INFINITY), "−∞");
        assert_eq!(peak_text(1.0), "0.00");
        assert_eq!(peak_text(0.5), "−6.02");
        assert_eq!(peak_text(0.002), db_text(0.002));
    }

    #[test]
    fn lane_meter_estimates_decay_from_nearby_hits() {
        let hits = [1000.0, 2000.0];
        let gains = [80, 100];
        assert_eq!(estimate_lane_peak(&hits, &gains, 999.0, 1.0, 1.0), 0.0);
        assert!((estimate_lane_peak(&hits, &gains, 1000.0, 1.0, 1.0) - 0.8).abs() < 1e-6);
        let mid = estimate_lane_peak(&hits, &gains, 1085.0, 1.0, 1.0);
        assert!(mid > 0.25 && mid < 0.35, "expected ~0.294 decay, got {mid}");
        assert_eq!(estimate_lane_peak(&hits, &gains, 1250.0, 1.0, 1.0), 0.0);
    }

    #[test]
    fn master_limiter_ceiling_stays_below_red_clip_colour() {
        assert_eq!(meter_colour(0.25), METER_GREEN);
        assert_eq!(meter_colour(0.89), METER_HOT);
        assert_ne!(meter_colour(0.89), METER_CLIP);
        assert_eq!(meter_colour(0.98), METER_CLIP);
    }

    /// R-UX-COPY-POLISH-2: a strip's M, S and FX bars are 24 px click targets (they were 20 and
    /// 15 px), on the shortest strip the mixer draws.
    #[test]
    fn strip_buttons_are_24_px_targets() {
        use egui_kittest::kittest::Queryable;
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(120.0, 200.0))
            .with_step_dt(1.0 / 60.0)
            .allow_missing_glyphs()
            .build_ui(|ui| {
                crate::theme::apply(ui.ctx());
                strip(ui, "lane", 166.0, "Kick", None, ("", ""), StripIcon::Hitsounds, None, (false, false, false, false), 1.0, (0.0, 2.0), 0.0, Some(0), false);
            });
        harness.run();
        for label in ["Mute Kick", "Solo Kick", "FX inserts for Kick"] {
            let rect = harness.get_by_label(label).rect();
            assert!(rect.height() >= 24.0, "{label}: {rect:?} is under the 24 px target");
        }
    }
}
