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

/// A fader with its scale and meter (v3 §6): a drag sets the gain; arrows step it by 1 dB.
fn fader(ui: &mut egui::Ui, size: egui::Vec2, gain: f64, (min, max): (f64, f64), peak: f64) -> Option<f64> {
    let p = &crate::theme::palette();
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let slot = Rect::from_min_max(Pos2::new(rect.center().x - 6.0, rect.top()), Pos2::new(rect.center().x + 2.0, rect.bottom()));
    let travel = (slot.height() - 12.0).max(1.0);
    let painter = ui.painter_at(rect.expand(2.0));
    let (top, bottom) = fader_reach(min, max);
    painter.rect_filled(slot, 3.0, p.control);
    for (y0, y1) in [(0.0, top), (bottom, 1.0)] {
        if y1 > y0 {
            painter.rect_filled(Rect::from_min_max(Pos2::new(slot.left(), slot.top() + 6.0 + y0 as f32 * travel), Pos2::new(slot.right(), slot.top() + 6.0 + y1 as f32 * travel)), 0.0, Color32::from_black_alpha(90));
        }
    }
    for (mark, at) in SCALE_MARKS {
        let y = slot.top() + 6.0 + at as f32 * travel;
        painter.text(Pos2::new(slot.left() - 4.0, y), Align2::RIGHT_CENTER, mark, FontId::proportional(8.0), p.muted);
    }
    // The meter beside the slot, green to hot to clip.
    let meter = Rect::from_min_max(Pos2::new(slot.right() + 4.0, slot.top() + 6.0), Pos2::new(slot.right() + 8.0, slot.bottom() - 6.0));
    painter.rect_filled(meter, 1.0, Color32::from_black_alpha(120));
    let fill = meter_pct(peak) as f32 / 100.0;
    if fill > 0.0 {
        let colour = if peak >= 0.98 { p.error } else if peak >= 0.5 { p.warning } else { Color32::from_rgb(0x3d, 0xd6, 0x8c) };
        painter.rect_filled(Rect::from_min_max(Pos2::new(meter.left(), meter.bottom() - fill * meter.height()), meter.max), 1.0, colour);
    }
    let cap_y = slot.top() + 6.0 + fader_position(gain) as f32 * travel;
    painter.rect_filled(Rect::from_center_size(Pos2::new(slot.center().x, cap_y), egui::vec2(20.0, 10.0)), 2.0, p.text);
    painter.line_segment([Pos2::new(slot.center().x - 7.0, cap_y), Pos2::new(slot.center().x + 7.0, cap_y)], Stroke::new(1.0, p.canvas));
    let mut next = None;
    if let Some(q) = response.interact_pointer_pos().filter(|_| response.dragged() || response.clicked()) {
        next = Some(position_gain(f64::from((q.y - slot.top() - 6.0) / travel), min, max));
    }
    if response.hovered() {
        let pressed = ui.input(|i| i.events.iter().find_map(|e| match e {
            egui::Event::Key { key, pressed: true, modifiers, .. } => fader_key(*key, *modifiers, gain, min, max),
            _ => None,
        }));
        if pressed.is_some() {
            next = pressed;
        }
    }
    next.filter(|g| (g - gain).abs() >= 0.0005).map(|g| g.clamp(min, max))
}

/// What a strip asked for.
enum StripAsk {
    Gain(f64),
    Mute,
    Solo,
    Fx,
    Select,
}

/// One strip (v3 §6): mute and solo, the FX pill, the fader, the level and peak, its set and number, its name.
#[expect(clippy::too_many_arguments, reason = "a strip's parts, as the Tauri MixerStrip props")]
fn strip(ui: &mut egui::Ui, name: &str, foot: (&str, &str), colour: Option<&str>, (muted, solo, selected): (bool, bool, bool), gain: f64, range: (f64, f64), peak: f64, fx: Option<usize>, fx_open: bool) -> Vec<StripAsk> {
    let p = &crate::theme::palette();
    let mut asks = Vec::new();
    let [edge, fill, lit, _] = strip_shades(colour);
    let frame = egui::Frame::new().fill(crate::colour::colour32(if selected { &lit } else { &fill }, 255)).stroke(Stroke::new(1.0, crate::colour::colour32(&edge, if selected { 255 } else { 90 }))).corner_radius(4.0).inner_margin(5.0);
    frame.show(ui, |ui| {
        ui.set_width(74.0);
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if ui.add(egui::Button::selectable(muted, "M").small()).on_hover_text(format!("Mute {name}")).clicked() {
                    asks.push(StripAsk::Mute);
                }
                if ui.add(egui::Button::selectable(solo, "S").small()).on_hover_text(format!("Solo {name}")).clicked() {
                    asks.push(StripAsk::Solo);
                }
            });
            if let Some(count) = fx {
                let label = if count > 0 { format!("FX {count}") } else { "FX".into() };
                if ui.add(egui::Button::selectable(fx_open, label).small()).on_hover_text(format!("FX inserts for {name}")).clicked() {
                    asks.push(StripAsk::Fx);
                }
            }
            let height = 110.0;
            if let Some(next) = fader(ui, egui::vec2(74.0, height), gain, range, peak) {
                asks.push(StripAsk::Gain(next));
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(db_text(gain)).small().monospace());
                if peak > 0.001 {
                    ui.label(RichText::new(db_text(peak)).small().monospace().color(p.secondary));
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(foot.0.trim_end_matches(" · skin")).small().color(p.muted));
                ui.label(RichText::new(foot.1).small().color(p.muted));
            });
            // A click on the strip's name selects its lane (an overlay over the strip would take the
            // buttons' clicks).
            if ui.add(egui::Label::new(RichText::new(name).small().strong()).sense(egui::Sense::click())).on_hover_text("Select this lane").clicked() {
                asks.push(StripAsk::Select);
            }
        });
    });
    asks
}

/// The Mixer tab: the strips, the open strip's FX, the master output.
pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, lanes: &Lanes, mixer: &mut Mixer) {
    let p = &crate::theme::palette();
    let prefs = app.preferences().clone();
    let (master_peak, song_peak, hitsound_peak) = app.audio_peaks();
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
    ui.horizontal(|ui| {
        egui::ScrollArea::horizontal().id_salt("mixer-strips").max_width((ui.available_width() - 330.0 - if mixer.fx_strip.is_some() { 330.0 } else { 0.0 }).max(200.0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let song_icon = Some(SONG_COLOUR);
                for ask in strip(ui, "Song", ("", ""), song_icon, (prefs.song_muted, app.song_solo(), false), f64::from(prefs.song_gain), (0.0, 1.0), f64::from(song_peak), Some(fx_count(mixer, "song")), fx_open(mixer, "song")) {
                    match ask {
                        StripAsk::Gain(g) => {
                            app.update_preferences(|p| p.song_gain = g.clamp(0.0, 1.0) as f32);
                            app.gains_changed();
                        }
                        StripAsk::Mute => {
                            app.update_preferences(|p| p.song_muted = !p.song_muted);
                            app.gains_changed();
                        }
                        StripAsk::Solo => app.set_song_solo(!app.song_solo()),
                        StripAsk::Fx => toggle_fx(mixer, "song", "Song"),
                        StripAsk::Select => {}
                    }
                }
                for ask in strip(ui, "Hitsounds", ("", ""), Some(HITSOUND_COLOUR), (prefs.hitsounds_muted, app.hitsounds_solo(), false), f64::from(prefs.hitsound_gain), (0.0, 2.0), f64::from(hitsound_peak), Some(fx_count(mixer, "hitsounds")), fx_open(mixer, "hitsounds")) {
                    match ask {
                        StripAsk::Gain(g) => {
                            app.update_preferences(|p| p.hitsound_gain = g.clamp(0.0, 2.0) as f32);
                            app.gains_changed();
                        }
                        StripAsk::Mute => {
                            app.update_preferences(|p| p.hitsounds_muted = !p.hitsounds_muted);
                            app.gains_changed();
                        }
                        StripAsk::Solo => app.set_hitsounds_solo(!app.hitsounds_solo()),
                        StripAsk::Fx => toggle_fx(mixer, "hitsounds", "Hitsounds"),
                        StripAsk::Select => {}
                    }
                }
                // A strip per lane with hits, in the lanes' order; its meter estimates live hits near the playhead.
                let any_solo = lanes.rows.iter().any(|r| r.solo);
                let playhead_ms = app.position_ms();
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
                    for ask in strip(ui, &row.name, (&row.set, &number.to_string()), row.colour.as_deref(), (row.muted, row.solo, selected), gain, (0.0, 2.0), peak, count, open) {
                        match ask {
                            StripAsk::Gain(g) => dawsu_application::presentation::set_row_gain(app, row.scene_row, g as f32),
                            StripAsk::Mute | StripAsk::Solo => {
                                let lanes: Vec<_> = row.keys.iter().filter_map(|k| dawsu_application::presentation::lane_by_key(app, k).ok()).collect();
                                let clicked = lanes.first().cloned();
                                dawsu_application::presentation::mix_lanes(app, lanes, if matches!(ask, StripAsk::Mute) { "mute" } else { "solo" }, clicked);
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
        if mixer.fx_strip.is_some() {
            ui.separator();
            fx_bar(ui, app, mixer);
        }
        ui.separator();
        // The master output: its fader (0.2 to 1), level and peak, and its FX.
        ui.vertical(|ui| {
            ui.label(RichText::new("Master output").strong());
            ui.label(RichText::new(app.device_name()).small().color(p.muted));
            ui.horizontal(|ui| {
                let height = 130.0;
                if let Some(next) = fader(ui, egui::vec2(74.0, height), f64::from(prefs.master_gain), (0.2, 1.0), f64::from(master_peak)) {
                    app.update_preferences(|p| p.master_gain = next.clamp(0.2, 1.0) as f32);
                    app.gains_changed();
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new("Level").small().color(p.muted));
                    ui.label(RichText::new(db_text(f64::from(prefs.master_gain))).monospace());
                    ui.label(RichText::new("Peak").small().color(p.muted));
                    ui.label(RichText::new(if master_peak > 0.001 { db_text(f64::from(master_peak)) } else { String::new() }).monospace());
                    let count = fx_count(mixer, "master");
                    if ui.add(egui::Button::selectable(fx_open(mixer, "master"), if count > 0 { format!("FX {count}") } else { "FX".into() })).on_hover_text("FX inserts for Master").clicked() {
                        toggle_fx(mixer, "master", "Master");
                    }
                    if ui.add(egui::Button::selectable(mixer.spectrum.open, "Spectrum")).on_hover_text("The master output's spectrum and pitch").clicked() {
                        mixer.spectrum.toggle(app);
                    }
                });
                if mixer.spectrum.open {
                    ui.separator();
                    ui.vertical(|ui| mixer.spectrum.show(ui, app));
                }
            });
        });
    });
}

/// The open strip's VST3 inserts (Tauri `PluginWrapperBar`): each insert's power, name, latency,
/// order, A/B bank, mix and window; Add FX from the scanned effects; the FX undo and redo.
fn fx_bar(ui: &mut egui::Ui, app: &mut Application, mixer: &mut Mixer) {
    let p = &crate::theme::palette();
    let Some((key, label)) = mixer.fx_strip.clone() else { return };
    let Some(fx) = mixer.fx.clone() else { return };
    let slots = fx.strips.get(&key).cloned().unwrap_or_default();
    let mut result: Option<Result<MixerFxSnapshot, String>> = None;
    ui.vertical(|ui| {
        ui.set_width(316.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{label} FX")).strong());
            let strip_latency: u32 = slots.iter().map(|s| s.latency_samples).sum();
            ui.label(RichText::new(format!("PDC {} · Strip {}", latency_label(f64::from(fx.total_pdc_samples), f64::from(fx.sample_rate)), latency_label(f64::from(strip_latency), f64::from(fx.sample_rate)))).small().color(p.muted));
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(fx.can_undo, egui::Button::new("Undo").small()).clicked() {
                result = Some(app.mixer_fx_undo());
            }
            if ui.add_enabled(fx.can_redo, egui::Button::new("Redo").small()).clicked() {
                result = Some(app.mixer_fx_redo());
            }
            if ui.small_button("×").on_hover_text("Close FX panel").clicked() {
                mixer.fx_strip = None;
            }
        });
        if let Some(error) = &mixer.fx_error {
            ui.label(RichText::new(error).small().color(p.error));
        }
        egui::ScrollArea::vertical().id_salt("fx-slots").max_height((ui.available_height() - 30.0).max(40.0)).show(ui, |ui| {
            if slots.is_empty() {
                ui.label(RichText::new("No VST3 insert effects on this strip yet.").weak());
            }
            for (index, slot) in slots.iter().enumerate() {
                let id = slot.slot_id.clone();
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::selectable(!slot.bypassed, if slot.bypassed { "Off" } else { "On" }).small()).on_hover_text(format!("Soft bypass {}", slot.name)).clicked() {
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
                egui::ComboBox::from_id_salt("fx-effect").selected_text(&picked.name).width(200.0).show_ui(ui, |ui| {
                    for (i, effect) in fx.available_effects.iter().enumerate() {
                        let label = if effect.vendor.is_empty() { effect.name.clone() } else { format!("{} — {}", effect.name, effect.vendor) };
                        ui.selectable_value(&mut mixer.effect, i, label);
                    }
                });
                if ui.add_enabled(slots.len() < 8, egui::Button::new("Add FX")).clicked() {
                    result = Some(app.mixer_fx_add_insert(&key, picked.path.to_string_lossy().into_owned(), picked.uid.clone(), Some(picked.name.clone())));
                }
            }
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
            assert_eq!([colour.as_str(), fill.as_str(), selected.as_str(), edge.as_str()], [x[1]["colour"].as_str().unwrap(), x[1]["fill"].as_str().unwrap(), x[1]["selected"].as_str().unwrap(), x[1]["edge"].as_str().unwrap()], "{x}");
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
    fn lane_meter_estimates_decay_from_nearby_hits() {
        let hits = [1000.0, 2000.0];
        let gains = [80, 100];
        assert_eq!(estimate_lane_peak(&hits, &gains, 999.0, 1.0, 1.0), 0.0);
        assert!((estimate_lane_peak(&hits, &gains, 1000.0, 1.0, 1.0) - 0.8).abs() < 1e-6);
        let mid = estimate_lane_peak(&hits, &gains, 1085.0, 1.0, 1.0);
        assert!(mid > 0.25 && mid < 0.35, "expected ~0.294 decay, got {mid}");
        assert_eq!(estimate_lane_peak(&hits, &gains, 1250.0, 1.0, 1.0), 0.0);
    }
}
