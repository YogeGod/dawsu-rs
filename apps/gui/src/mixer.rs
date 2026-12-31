//! The Mixer (the bottom panel's Mixer tab): the Song and Hitsounds buses, a strip per lane with
//! hits and the master output, with their faders, meters, mute and solo, and the VST3 insert effects
//! of a strip (the `mixer_fx_*` calls).

mod controls;
mod fader;
mod fx_menu;
mod inspection;
mod look;
mod strip_icon;
mod volume;
mod write_window;

use crate::timeline::Lanes;
use controls::{header, master, strip};
use dawsu_application::{Application, FxSlotView, MixerFxSnapshot, view::SceneSnapshot};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Stroke};
use look::Look;
use strip_icon::{StripIcon, draw_strip_icon};

const FADER_STOPS: [(f64, f64); 8] = [(6.0, 0.0), (0.0, 0.14), (-5.0, 0.27), (-10.0, 0.4), (-20.0, 0.6), (-30.0, 0.75), (-40.0, 0.85), (-60.0, 1.0)];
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

/// Computes a Q-Linked peer lane's gain from its drag-start snapshot so hitting `0.0` or `2.0`
/// mid-drag never collapses relative fader offsets.
pub(crate) fn q_link_scaled_gain(anchor_start: f64, anchor_now: f64, other_start: f64) -> f64 {
    if anchor_start > 1e-4 { (other_start * (anchor_now / anchor_start)).clamp(0.0, 2.0) } else { (other_start + (anchor_now - anchor_start)).clamp(0.0, 2.0) }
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

    /// Whether the "Write into sounds…" window waits for an answer.
    pub fn modal(&self) -> bool {
        self.write.is_open()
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

/// The Mixer's state between frames: whether it shows and the FX state (each strip's FX menu
/// keeps its own open state in egui's popup memory).
#[derive(Default)]
pub struct Mixer {
    pub(crate) inspection: inspection::Inspection,
    pub open: bool,
    pub(crate) expanded: bool,
    pub(crate) compact: bool,
    pub(crate) compact_expanded: bool,
    pub(crate) keysounds: bool,
    /// The width of the lane names' column, which its tabs share with the Volume lane's.
    pub(crate) names_w: f32,
    /// When enabled (or while holding Shift+Alt), dragging one selected lane's fader scales all
    /// selected lanes together (Cubase-style Q-Link).
    pub(crate) q_link: bool,
    /// Drag-start snapshot `(anchor_row, anchor_start_gain, other_start_gains)` so Q-Link relative
    /// offsets survive hitting `0.0` or `2.0` mid-drag.
    q_link_drag: Option<(usize, f64, std::collections::BTreeMap<usize, f64>)>,
    last_active_lane: Option<usize>,
    selection_token: Option<dawsu_application::ViewStateToken>,
    selected_rows: std::collections::BTreeSet<usize>,
    /// The spectrum panel beside the master strip.
    pub spectrum: crate::spectrum::Spectrum,
    /// The FX state, read again when the mixer opens, for another map and when an effect changed.
    pub(crate) fx: Option<MixerFxSnapshot>,
    fx_for: Option<std::path::PathBuf>,
    fx_error: Option<String>,
    write: write_window::WriteWindow,
    /// "Write into sounds…" was clicked in the header.
    write_asked: bool,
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

/// Whether any lane has solo, also one that the lane filter hides.
fn any_lane_solo(scene: Option<&SceneSnapshot>) -> bool {
    scene.is_some_and(|s| s.lanes.iter().any(|lane| lane.solo))
}

const METER_GREEN: Color32 = Color32::from_rgb(0x34, 0xc7, 0x59);
const METER_HOT: Color32 = Color32::from_rgb(0xff, 0xd6, 0x0a);
const METER_CLIP: Color32 = Color32::from_rgb(0xff, 0x45, 0x3a);

fn meter_colour(peak: f64) -> Color32 {
    if peak >= 0.98 {
        METER_CLIP
    } else if peak >= 0.5 {
        METER_HOT
    } else {
        METER_GREEN
    }
}

/// What a strip asked for.
enum StripAsk {
    Gain(f64),
    CommitGain,
    Mute,
    Solo,
    /// The FX button, to hang the strip's FX menu under.
    Fx(egui::Response),
    /// The "e" button on lane strips to open the Sample Editor for that lane.
    EditSample,
    Select,
    /// An insert button above the fader: show its window, or turn it on or off. The window's own X
    /// only hides it without telling, so the button never closes it.
    OpenInsert {
        slot_id: String,
    },
    BypassInsert {
        slot_id: String,
        bypassed: bool,
    },
    /// An insert dragged here from another strip.
    CopyInsert(controls::FxDrag),
}

/// The ink of a plain lane you don't hear.
#[cfg(test)]
pub(crate) fn silent_lane_ink() -> Color32 {
    look::Look::now().dim_lane
}

/// The controller owns the outer bounds. Only the channel bank scrolls horizontally.
pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, lanes: &Lanes, mixer: &mut Mixer) {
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
    }
    if mixer.fx.as_ref().is_none_or(|fx| fx.revision != app.mixer_fx_revision()) {
        mixer.fx = Some(app.mixer_fx_snapshot());
    }
    fn inserts<'a>(mixer: &'a Mixer, key: &str) -> &'a [FxSlotView] {
        mixer.fx.as_ref().and_then(|f| f.strips.get(key)).map_or(&[], Vec::as_slice)
    }

    if std::mem::take(&mut mixer.write_asked) {
        mixer.write.open(app);
    }
    mixer.write.show(ui.ctx(), app, lanes);
    mixer.inspection.show(ui.ctx(), app);

    let full = ui.available_rect_before_wrap();
    ui.shrink_clip_rect(full);
    ui.painter().rect_filled(full, 0, crate::theme::palette().panel);
    let shallow = full.height() < 160.;
    let wide = full.width() >= 900. && full.height() >= 280.;
    let compact = !wide && !shallow;
    let active = (!mixer.keysounds).then(|| lanes.rows.iter().find(|row| row.members.contains(&app.active_lane())).map(|r| r.name.as_str())).flatten();
    // Rebuild only when the scene changes, never scan every hit on a playback frame.
    let token = app.view_state_token().without_transport();
    if mixer.selection_token != Some(token) {
        mixer.selected_rows = lanes.rows.iter().filter(|row| row.selected.contains(&true)).map(|r| r.scene_row).collect();
        mixer.selection_token = Some(token);
    }
    if full.height() < 90. {
        controls::mini_mixer(ui, full, mixer, app, scene, lanes, [master_l, master_r]);
        return;
    }
    let count = if mixer.keysounds { 0 } else { scene.and_then(|s| s.selection.as_ref()).map_or(0, |sel| sel.count) };
    let mut selection = String::new();
    if count > 0 {
        selection = format!("{count} {}", if count == 1 { "hit" } else { "hits" });
        if mixer.selected_rows.len() == 1 {
            if let Some(row) = lanes.rows.iter().find(|r| mixer.selected_rows.contains(&r.scene_row)) {
                selection.push_str(" on ");
                selection.push_str(&row.name);
            }
        } else if mixer.selected_rows.len() > 1 {
            selection.push_str(&format!(" on {} lanes", mixer.selected_rows.len()));
        }
    }
    let head =
        if shallow { Rect::from_min_size(full.min, egui::vec2(96., full.height())) } else { Rect::from_min_size(full.min, egui::vec2(full.width(), 39.)) };
    header(ui, head, mixer, active, &selection, shallow);
    let left = if shallow { head.right() + 4. } else { full.left() + 8. };
    let top = if shallow { full.top() } else { head.bottom() + 1. };
    let master_w = if wide {
        178.
    } else if shallow {
        126.
    } else {
        108.
    };
    let master_rect = Rect::from_min_max(egui::pos2(full.right() - master_w, top), egui::pos2(full.right(), if shallow { top + 94. } else { full.bottom() }));
    let mut right = master_rect.left() - 8.;
    if mixer.spectrum.open {
        let w = (right - left).clamp(0., 328.);
        let spec = Rect::from_min_max(egui::pos2(right - w, top), egui::pos2(right, full.bottom())).shrink(3.);
        right -= w + 6.;
        if spec.width() >= 40. {
            ui.scope_builder(egui::UiBuilder::new().max_rect(spec).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
                ui.shrink_clip_rect(spec);
                egui::ScrollArea::vertical().id_salt("mixer-spectrum-scroll").auto_shrink([false, false]).show(ui, |ui| mixer.spectrum.show(ui, app));
            });
        }
    }
    let strips = Rect::from_min_max(egui::pos2(left, top + if shallow { 0. } else { 5. }), egui::pos2(right, full.bottom()));
    let pitch = if shallow {
        120.
    } else if wide {
        99.
    } else {
        80.
    };
    let visible = (strips.width() / pitch).floor().max(1.);
    let strip_size =
        egui::vec2(((strips.width() + 4.) / visible - 4.).min(pitch + 6.), if shallow { 94. } else { strips.height() - if compact { 8. } else { 4. } });
    if strips.width() >= 76. {
        ui.scope_builder(egui::UiBuilder::new().max_rect(strips).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
            ui.shrink_clip_rect(strips);
            let mut scroll = egui::style::ScrollStyle::solid();
            scroll.bar_width = if compact { 7. } else { 4. };
            scroll.bar_inner_margin = 0.;
            scroll.bar_outer_margin = 0.;
            ui.spacing_mut().scroll = scroll;
            egui::ScrollArea::horizontal().id_salt("mixer-strips").max_width(strips.width()).max_height(strips.height()).auto_shrink([false, false]).show(
                ui,
                |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        for ask in strip(
                            ui,
                            "song",
                            strip_size,
                            "Song",
                            None,
                            ("", ""),
                            StripIcon::Song,
                            None,
                            (prefs.song_muted, app.song_solo(), false, prefs.song_muted || (app.hitsounds_solo() && !app.song_solo()), false),
                            f64::from(prefs.song_gain),
                            (0.0, 1.0),
                            f64::from(song_peak),
                            Some(inserts(mixer, "song")),
                            None,
                        ) {
                            match ask {
                                StripAsk::Gain(g) => app.set_bus_gain(|p| p.song_gain = g.clamp(0.0, 1.0) as f32),
                                StripAsk::CommitGain => app.save_preferences(),
                                StripAsk::Mute => {
                                    app.update_preferences(|p| p.song_muted = !p.song_muted);
                                    app.gains_changed();
                                    app.save_preferences();
                                }
                                StripAsk::Solo => app.set_song_solo(!app.song_solo()),
                                StripAsk::Fx(button) => fx_menu::show(&button, app, mixer, "song", "Song"),
                                StripAsk::EditSample | StripAsk::Select => {}
                                ask => fx_menu::insert_ask(app, mixer, "song", ask),
                            }
                        }
                        for ask in strip(
                            ui,
                            "hitsounds",
                            strip_size,
                            "Hitsounds",
                            None,
                            ("", ""),
                            StripIcon::Hitsounds,
                            None,
                            (prefs.hitsounds_muted, app.hitsounds_solo(), false, prefs.hitsounds_muted || (app.song_solo() && !app.hitsounds_solo()), false),
                            f64::from(prefs.hitsound_gain),
                            (0.0, 2.0),
                            f64::from(hitsound_peak),
                            Some(inserts(mixer, "hitsounds")),
                            None,
                        ) {
                            match ask {
                                StripAsk::Gain(g) => app.set_bus_gain(|p| p.hitsound_gain = g.clamp(0.0, 2.0) as f32),
                                StripAsk::CommitGain => app.save_preferences(),
                                StripAsk::Mute => {
                                    app.update_preferences(|p| p.hitsounds_muted = !p.hitsounds_muted);
                                    app.gains_changed();
                                    app.save_preferences();
                                }
                                StripAsk::Solo => app.set_hitsounds_solo(!app.hitsounds_solo()),
                                StripAsk::Fx(button) => fx_menu::show(&button, app, mixer, "hitsounds", "Hitsounds"),
                                StripAsk::EditSample | StripAsk::Select => {}
                                ask => fx_menu::insert_ask(app, mixer, "hitsounds", ask),
                            }
                        }
                        let any_solo = any_lane_solo(scene);
                        let playhead_ms = app.visual_position_ms();
                        let bus_gain = f64::from(app.heard_hitsound_gain());
                        // One lane fits beside the two buses on the shallow shelf. Lead with the
                        // selected hits' lane while keeping the other lanes reachable by scrolling.
                        let rows = lanes
                            .header
                            .iter()
                            .filter_map(|header| match header {
                                crate::lanes::HeaderRow::Lane(index) => Some(&lanes.rows[*index]),
                                _ => None,
                            })
                            .enumerate();
                        let first =
                            if shallow { rows.clone().find(|(_, row)| !row.hits_ms.is_empty() && mixer.selected_rows.contains(&row.scene_row)) } else { None };
                        let active_lane = app.active_lane();
                        let active_changed = mixer.last_active_lane != Some(active_lane);
                        mixer.last_active_lane = Some(active_lane);
                        let q_link_active = mixer.q_link || ui.input(|i| i.modifiers.shift && i.modifiers.alt);
                        if !ui.input(|i| i.pointer.any_down()) {
                            mixer.q_link_drag = None;
                        }
                        for (index, row) in first.into_iter().chain(rows.filter(|(i, _)| Some(*i) != first.map(|(n, _)| n))) {
                            let number = index + 1;
                            if row.hits_ms.is_empty() {
                                continue;
                            }
                            let lane = scene.and_then(|s| s.lanes.get(row.scene_row));
                            let gain = lane.map_or(1.0, |l| l.gain);
                            let key = lane.and_then(|l| strip_fx_key(&l.fx_key, &l.colour_key, &l.source_key));
                            let quiet = row.muted || (any_solo && !row.solo);
                            let peak = if playing && !quiet { estimate_lane_peak(&row.hits_ms, &row.gains, playhead_ms, gain, bus_gain) } else { 0.0 };
                            let selected = row.members.contains(&active_lane);
                            let icon = StripIcon::Lane(row.icon);
                            let editing_sample = app
                                .sample_editor_target_lane()
                                .is_some_and(|target| app.document().is_some_and(|doc| row.members.iter().any(|&m| doc.composer.lanes.get(m) == Some(target))));
                            let strip_top_left = ui.next_widget_position();
                            for ask in strip(
                                ui,
                                row.scene_row,
                                strip_size,
                                &row.name,
                                row.caption.as_deref(),
                                (&row.set, &number.to_string()),
                                icon,
                                row.colour.as_deref(),
                                (row.muted, row.solo, selected, quiet, mixer.selected_rows.contains(&row.scene_row)),
                                gain,
                                (0.0, 2.0),
                                peak,
                                key.as_deref().map(|k| inserts(mixer, k)),
                                Some(editing_sample),
                            ) {
                                match ask {
                                    StripAsk::Gain(g) => {
                                        dawsu_application::presentation::set_row_gain(app, row.scene_row, g as f32);
                                        if q_link_active && mixer.selected_rows.len() > 1 && mixer.selected_rows.contains(&row.scene_row) {
                                            if mixer.q_link_drag.as_ref().is_none_or(|(anchor, _, _)| *anchor != row.scene_row) {
                                                let mut starts = std::collections::BTreeMap::new();
                                                for &other_row in &mixer.selected_rows {
                                                    if other_row != row.scene_row {
                                                        let other_gain = scene.and_then(|s| s.lanes.get(other_row)).map_or(1.0, |l| l.gain);
                                                        starts.insert(other_row, other_gain);
                                                    }
                                                }
                                                mixer.q_link_drag = Some((row.scene_row, gain, starts));
                                            }
                                            if let Some((_, anchor_start, starts)) = mixer.q_link_drag.as_ref() {
                                                for (&other_row, &other_start) in starts {
                                                    let scaled = q_link_scaled_gain(*anchor_start, g, other_start);
                                                    dawsu_application::presentation::set_row_gain(app, other_row, scaled as f32);
                                                }
                                            }
                                        }
                                    }
                                    StripAsk::CommitGain => {
                                        mixer.q_link_drag = None;
                                    }
                                    StripAsk::Mute | StripAsk::Solo => {
                                        dawsu_application::presentation::mix_rows(
                                            app,
                                            &row.members,
                                            if matches!(ask, StripAsk::Mute) { "mute" } else { "solo" },
                                        );
                                    }
                                    StripAsk::Fx(button) => {
                                        if let Some(k) = &key {
                                            fx_menu::show(&button, app, mixer, k, &row.name);
                                        }
                                    }
                                    StripAsk::EditSample => {
                                        if let Err(err) = app.open_sample_editor_for_lane(row.scene_row) {
                                            app.set_error(Some(err));
                                        }
                                    }
                                    StripAsk::Select => app.set_active_lane(row.scene_row),
                                    ask => {
                                        if let Some(k) = &key {
                                            fx_menu::insert_ask(app, mixer, k, ask);
                                        }
                                    }
                                }
                            }
                            if selected && active_changed {
                                ui.scroll_to_rect(Rect::from_min_size(strip_top_left, strip_size), Some(egui::Align::Center));
                            }
                        }
                    });
                },
            );
        });
    }
    master(ui, master_rect, app, mixer, [master_l, master_r], f64::from(master_peak), phase_corr);
}
#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/mixer.rs"]
mod tests;
