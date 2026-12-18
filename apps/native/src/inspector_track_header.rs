//! Compact pinned top Track Header strip inside the Left Inspector (Wave 2, `W2-Q2`).
//!
//! Pinned above the Inspector's vertical `ScrollArea` so active-lane / active-track M/S/Aud,
//! gain or MIDI velocity slider, and quick Track Presets stay visible while scrolling.

use crate::inspector_chrome::{InspectorMode, compact_toggle_chip, cyan_slider_f32, cyan_slider_u8};
use crate::roll::{self, Roll};
use crate::theme;
use crate::timeline::Lanes;
use dawsu_application::{Application, view::SceneSnapshot, vst3::Vst3PickFor};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, vec2};
use serde_json::json;

/// Requests that the Track Header strip forwards up to `main.rs` so it stays decoupled from modals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrackHeaderAsk {
    PlaceSoundSet,
    SaveSoundSet,
    OpenDrumMap,
    /// Reset lane color on the lanes with these color keys; on a Drums view lane of a drum row it
    /// clears the instrument's color ([`crate::color_popover::set_lanes_color`]).
    ResetLaneColor(Vec<String>),
}

/// Active Hitsounds/Drums lane metadata resolved from either visible timeline rows or `SceneSnapshot`.
struct ActiveLaneInfo {
    scene_row: usize,
    title: String,
    set: String,
    colour: Option<String>,
    member_colour_keys: Vec<String>,
    muted: bool,
    solo: bool,
    keys: Vec<String>,
    gain: f32,
    can_replace: bool,
}

fn resolve_active_lane(app: &Application, scene: Option<&SceneSnapshot>, lanes: &Lanes) -> Option<ActiveLaneInfo> {
    let active = app.active_lane();
    let scene_lane = scene.and_then(|s| s.lanes.get(active));
    if let Some(row) = lanes.rows.iter().find(|r| r.members.contains(&active)) {
        let set_short = row.set.split(" · ").next().unwrap_or(&row.set);
        let gain = scene.and_then(|s| s.lanes.get(row.scene_row)).or(scene_lane).map_or(1.0, |l| l.gain as f32);
        return Some(ActiveLaneInfo {
            scene_row: row.scene_row,
            title: row.name.clone(),
            set: set_short.to_owned(),
            colour: row.colour.clone(),
            member_colour_keys: row.member_colour_keys.clone(),
            muted: row.muted,
            solo: row.solo,
            keys: row.keys.clone(),
            gain,
            can_replace: row.can_replace,
        });
    }
    let lane = scene_lane?;
    let colour = app.document().and_then(|d| d.lane_layout()).and_then(|l| l.lane_colours.get(&lane.colour_key)).cloned();
    Some(ActiveLaneInfo {
        scene_row: active,
        title: lane.name.clone(),
        set: String::new(),
        colour,
        member_colour_keys: vec![lane.colour_key.clone()],
        muted: lane.muted,
        solo: lane.solo,
        keys: vec![lane.key.clone()],
        gain: lane.gain as f32,
        can_replace: lane.can_replace,
    })
}

/// Renders the pinned top Track Header card and returns any modal request for `main.rs`.
pub fn show(
    ui: &mut egui::Ui,
    app: &mut Application,
    scene: Option<&SceneSnapshot>,
    lanes: &Lanes,
    roll: &mut Roll,
    mode: InspectorMode,
) -> Option<TrackHeaderAsk> {
    let p = theme::palette();
    let mut ask = None;

    egui::Frame::new().fill(p.chrome).corner_radius(crate::theme::CONTROL).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
        ui.set_width((ui.available_width()).max(120.0));
        ui.spacing_mut().item_spacing.y = if ui.ctx().content_rect().height() < 740. {
            2.
        } else if mode == InspectorMode::Hitsounds && crate::inspector_chrome::roomy(ui) {
            10.
        } else {
            5.
        };
        match mode {
            InspectorMode::Keysounds => show_keysounds_header(ui, app, roll),
            InspectorMode::Hitsounds => {
                ask = show_hitsounds_header(ui, app, scene, lanes, false);
            }
            InspectorMode::Drums => {
                ask = show_hitsounds_header(ui, app, scene, lanes, true);
            }
        }
    });
    if ui.ctx().content_rect().height() >= 740. {
        ui.add_space(6.0);
    }
    ask
}

fn show_hitsounds_header(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, lanes: &Lanes, drums_mode: bool) -> Option<TrackHeaderAsk> {
    let p = theme::palette();
    let busy = app.is_busy() || app.is_stroke_open();
    let info = resolve_active_lane(app, scene, lanes);
    let has_lane = info.is_some();
    let selection_count = scene.and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count);
    let mut ask = None;

    // The pinned lane is the assignment target, even when other lanes have selected hits.
    ui.horizontal(|ui| {
        let ink = p.accent_text_on(p.chrome);
        let (r, _) = ui.allocate_exact_size(vec2(15., 15.), egui::Sense::hover());
        if let Some(icon) = crate::chrome::icon(ui.ctx(), "Crosshair") {
            ui.painter().image(icon.id(), r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)), ink);
        }
        ui.label(RichText::new("Active lane").font(theme::semibold(12.5)).color(ink));
        if let Some(i) = &info
            && !i.set.is_empty()
        {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(&i.set).size(11.).color(p.muted)).truncate());
            });
        }
    });
    let dot_col = info.as_ref().and_then(|i| i.colour.as_deref()).map_or(p.accent, |hex| crate::colour::colour32(hex, 255));
    let title = info.as_ref().map_or("No active lane", |i| i.title.as_str());
    let presets_btn = header_title_row(ui, dot_col, title, "Track presets", 17.0);
    egui::Popup::menu(&presets_btn).show(|ui| {
        crate::theme::menu(ui);
        ui.set_min_width(188.0);
        ui.label(RichText::new("Gain presets").small().strong());
        for (label, gain) in [("Unity (100%)", 1.0f32), ("Boost (+3 dB)", 1.41f32), ("Soft (70%)", 0.70f32), ("Subtle (40%)", 0.40f32)] {
            if ui.add_enabled(!busy && has_lane, egui::Button::new(label)).clicked()
                && let Some(ref i) = info
            {
                dawsu_application::presentation::set_row_gain(app, i.scene_row, gain);
                ui.close();
            }
        }
        ui.separator();
        if ui.add_enabled(!busy, egui::Button::new("Place sound set…")).clicked() {
            ask = Some(TrackHeaderAsk::PlaceSoundSet);
            ui.close();
        }
        if ui
            .add_enabled(!busy && selection_count > 0, egui::Button::new("Save selection as sound set…"))
            .on_disabled_hover_text("Select hits on the timeline first")
            .clicked()
        {
            ask = Some(TrackHeaderAsk::SaveSoundSet);
            ui.close();
        }
        let active_lane = app.document().and_then(|d| d.composer.lanes.get(app.active_lane()).cloned());
        if ui
            .add_enabled(!busy && active_lane.is_some(), egui::Button::new("Edit sample…"))
            .on_disabled_hover_text("Select a lane to edit its sample")
            .clicked()
        {
            if let Err(err) = app.open_sample_editor_for_lane(app.active_lane()) {
                app.set_error(Some(err));
            }
            ui.close();
        }
        let can_replace = info.as_ref().is_some_and(|i| i.can_replace) && active_lane.is_some();
        if ui.add_enabled(!busy && can_replace, egui::Button::new("Replace sample…")).on_disabled_hover_text("This lane's sample cannot be replaced").clicked()
        {
            if let (Some(lane), Some(map)) = (active_lane, app.document().map(|d| d.path.clone())) {
                let files = pick_sample_files();
                if !files.is_empty() {
                    apply_picked_sample_files(app, &map, Some(&lane), &files);
                }
            }
            ui.close();
        }
        let has_colour = info.as_ref().is_some_and(|i| i.colour.is_some());
        if ui.add_enabled(!busy && has_colour, egui::Button::new("Reset lane color")).clicked() {
            if let Some(ref i) = info {
                ask = Some(TrackHeaderAsk::ResetLaneColor(i.member_colour_keys.clone()));
            }
            ui.close();
        }
        if drums_mode {
            ui.separator();
            if ui.add_enabled(!busy, egui::Button::new("Open Drum Map…")).clicked() {
                ask = Some(TrackHeaderAsk::OpenDrumMap);
                ui.close();
            }
        }
    });

    // Row 2: M / S / Aud + cyan gain slider (0..=200%) + tabular readout.
    let (muted, solo, gain) = info.as_ref().map_or((false, false, 1.0), |i| (i.muted, i.solo, i.gain));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if compact_toggle_chip(ui, !busy && has_lane, muted, p.accent, "M", vec2(22.0, 20.0), "Track mute", "Mute active lane").clicked()
            && let Some(ref i) = info
        {
            mix_track_keys(app, &i.keys, "mute");
        }
        if compact_toggle_chip(ui, !busy && has_lane, solo, p.warning, "S", vec2(22.0, 20.0), "Track solo", "Solo active lane").clicked()
            && let Some(ref i) = info
        {
            mix_track_keys(app, &i.keys, "solo");
        }
        if ui.available_width() >= 134.
            && compact_toggle_chip(ui, !busy && has_lane, false, p.accent, "Aud", vec2(28.0, 20.0), "Audition active lane", "Audition active lane sample")
                .clicked()
            && let Some(ref i) = info
            && let Some(lane) = app.document().and_then(|d| d.composer.lanes.get(i.scene_row).cloned())
        {
            app.audition(&lane);
        }

        let readout_w = 36.0;
        let slider_w = (ui.available_width() - readout_w - 4.0).max(28.0);
        let ev = ui.allocate_ui(vec2(slider_w, 20.0), |ui| cyan_slider_f32(ui, "track-gain-slider", !busy && has_lane, gain, 0.0..=2.0, "Track gain")).inner;
        if let Some(ref i) = info
            && (ev.dragging || ev.committed)
            && (ev.value - gain).abs() > 0.002
        {
            dawsu_application::presentation::set_row_gain(app, i.scene_row, ev.value);
        }
        let pct = (ev.value * 100.0).round() as i32;
        ui.add_sized(
            vec2(readout_w, 20.0),
            egui::Label::new(RichText::new(format!("{pct}%")).font(FontId::monospace(11.0)).color(p.secondary)).wrap_mode(egui::TextWrapMode::Extend),
        );
    });

    ask
}

fn show_keysounds_header(ui: &mut egui::Ui, app: &mut Application, roll: &mut Roll) {
    let p = theme::palette();
    let snapshot = roll.summary.clone();
    let track = snapshot.as_ref().and_then(|s| s.active());
    let has_track = track.is_some();
    let dot_col = if has_track { p.accent } else { p.muted };
    let title = track.as_ref().map_or("No tracks", |t| t.name.as_str());
    let mut asks: Vec<roll::Ask> = Vec::new();
    let pick_id = egui::Id::unique("ks-track-vst3-pick");
    let mut pick: KsPick = ui.ctx().data(|d| d.get_temp(pick_id)).unwrap_or_default();
    pick.poll(ui.ctx(), app, roll);

    let presets_btn = header_title_row(ui, dot_col, title, "Track presets", 12.0);
    if let Some(status) = pick.status() {
        ui.label(RichText::new(status).size(11.0).color(p.secondary));
    }
    // A track without an instrument offers the last used VST3 (with its patch); it never loads by itself.
    if pick.idle()
        && let Some(t) = &track
        && let Some(name) = app.last_vst3_instrument_offer(t.id).map(str::to_string)
        && ui
            .button(format!("Load last instrument: {name}"))
            .on_hover_text(format!("Loads {name} on this track with the sound you last picked in it. Only this plug-in is read, no VST3 scan."))
            .clicked()
    {
        match app.spawn_keysounds_load_last_vst3(t.id) {
            Ok(name) => pick.loading = Some(name),
            Err(error) => app.set_error(Some(error)),
        }
    }
    egui::Popup::menu(&presets_btn).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        crate::theme::menu(ui);
        ui.set_min_width(188.0);
        if let Some(t) = track
            && t.is_soundfont
            && t.soundfont_presets.len() > 1
        {
            ui.label(RichText::new("SoundFont presets").small().strong());
            let query = if t.soundfont_presets.len() > 6 {
                crate::list_filter::bar(ui, "track-hdr-sf-presets-filter", "Type to filter presets…")
            } else {
                String::new()
            };
            let matches = crate::list_filter::filter_indices(&t.soundfont_presets, &query, Clone::clone);
            egui::ScrollArea::vertical().id_salt("track-hdr-sf-presets").max_height(180.0).show(ui, |ui| {
                if matches.is_empty() {
                    crate::list_filter::empty_notice(ui, &query);
                }
                for i in matches {
                    let preset = &t.soundfont_presets[i];
                    if ui.selectable_label(i == t.soundfont_preset, preset).clicked() && i != t.soundfont_preset {
                        asks.push(roll::Ask::Send(json!({ "kind": "set_soundfont_preset", "trackId": t.id, "presetIndex": i })));
                        ui.close();
                    }
                }
            });
            ui.separator();
        }
        if ui.add_enabled(has_track, egui::Button::new("Load SFZ / SF2…")).clicked() {
            if let (Some(t), Some(path)) =
                (&track, rfd::FileDialog::new().set_title("Choose SoundFont or SFZ instrument").add_filter("SoundFont / SFZ", &["sf2", "sfz"]).pick_file())
            {
                asks.push(roll::Ask::Send(json!({
                    "kind": "load_soundfont",
                    "trackId": t.id,
                    "path": path.to_string_lossy(),
                    "presetIndex": 0
                })));
            }
            ui.close();
        }
        // Reads only the chosen plug-in; "Scan VST3" (the whole library) is not needed first.
        if ui.add_enabled(has_track && pick.idle(), egui::Button::new("Load VST3 file…")).clicked() {
            if let (Some(t), Some(path)) = (&track, crate::drum_setup::pick_vst3_file()) {
                match app.spawn_vst3_pick(&path, Vst3PickFor::KeysoundTrack(t.id)) {
                    Ok(()) => pick.reading = Some((t.id, crate::drum_setup::vst3_display_name(&path))),
                    Err(error) => app.set_error(Some(error)),
                }
            }
            ui.close();
        }
        if ui.add_enabled(!roll.scanning, egui::Button::new(if roll.scanning { "Scanning…" } else { "Scan VST3" })).clicked() {
            app.spawn_vst3_scan(false);
            roll.scanning = true;
            ui.close();
        }
        ui.separator();
        if ui.button("New track").clicked() {
            asks.push(roll::Ask::AddTrack);
            ui.close();
        }
    });

    let (muted, solo) = track.as_ref().map_or((false, false), |t| (t.muted, t.solo));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if compact_toggle_chip(ui, has_track, muted, p.accent, "M", vec2(22.0, 20.0), "Track mute", "Mute active track").clicked()
            && let Some(t) = track
        {
            asks.push(roll::Ask::Send(json!({ "kind": "toggle_mute", "trackId": t.id })));
        }
        if compact_toggle_chip(ui, has_track, solo, p.warning, "S", vec2(22.0, 20.0), "Track solo", "Solo active track").clicked()
            && let Some(t) = track
        {
            asks.push(roll::Ask::Send(json!({ "kind": "toggle_solo", "trackId": t.id })));
        }
        if compact_toggle_chip(ui, has_track, false, p.accent, "Aud", vec2(28.0, 20.0), "Audition active lane", "Preview active track (C4)").clicked() {
            asks.push(roll::Ask::Preview(60, roll.typing.velocity));
        }

        let readout_w = 48.0;
        let slider_w = (ui.available_width() - readout_w - 4.0).max(48.0);
        let ev =
            ui.allocate_ui(vec2(slider_w, 20.0), |ui| cyan_slider_u8(ui, "track-vel-slider", has_track, roll.typing.velocity, 1..=127, "Track velocity")).inner;
        if ev.dragging || ev.committed {
            roll.typing.velocity = ev.value;
        }
        ui.add_sized(
            vec2(readout_w, 20.0),
            egui::Label::new(RichText::new(format!("Vel {}", roll.typing.velocity)).font(FontId::monospace(10.5)).color(p.secondary))
                .wrap_mode(egui::TextWrapMode::Extend),
        );
    });

    ui.ctx().data_mut(|d| d.insert_temp(pick_id, pick));
    for ask in asks {
        roll.run(app, ask);
    }
}

/// "Load VST3 file…" for the active Keysounds track: the plug-in being read, then the
/// instrument being loaded into its track (both on workers).
#[derive(Clone, Default)]
struct KsPick {
    /// The track and plug-in name while only that plug-in is scanned.
    reading: Option<(u64, String)>,
    /// The plug-in name while its instrument loads into the track.
    loading: Option<String>,
}

impl KsPick {
    fn idle(&self) -> bool {
        self.reading.is_none() && self.loading.is_none()
    }

    fn status(&self) -> Option<String> {
        match (&self.reading, &self.loading) {
            (Some((_, name)), _) => Some(format!("Reading {name}…")),
            (None, Some(name)) => Some(format!("Loading {name}…")),
            (None, None) => None,
        }
    }

    fn poll(&mut self, ctx: &egui::Context, app: &mut Application, roll: &mut Roll) {
        if let Some((track_id, name)) = self.reading.clone()
            && let Some(done) = app.poll_vst3_pick(Vst3PickFor::KeysoundTrack(track_id))
        {
            self.reading = None;
            roll.refresh(app);
            let loaded = done.first_instrument().and_then(|c| app.spawn_keysounds_load_vst3(track_id, c.path.clone(), Some(c.uid.clone()), c.name.clone()));
            match loaded {
                Ok(()) => self.loading = Some(name),
                Err(error) => app.set_error(Some(format!("Load VST3 {name}: {error}"))),
            }
        }
        // The answer went to another picker's newer read: stop showing "Reading…".
        if let Some((track_id, _)) = &self.reading
            && app.vst3_pick_running(Vst3PickFor::KeysoundTrack(*track_id)).is_none()
        {
            self.reading = None;
        }
        if self.loading.is_some()
            && let Some(result) = app.poll_keysounds_vst3_load()
        {
            let name = self.loading.take().unwrap_or_default();
            match result {
                Ok(answer) => roll.take_answer(answer),
                Err(error) => app.set_error(Some(format!("Load VST3 {name}: {error}"))),
            }
        }
        if !self.idle() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}

fn header_title_row(ui: &mut egui::Ui, dot_col: Color32, title: &str, presets_tip: &str, size: f32) -> egui::Response {
    let p = theme::palette();
    let avail = ui.available_width().max(100.0);
    let (row_rect, _) = ui.allocate_exact_size(vec2(avail, 22.0), Sense::hover());

    ui.painter().circle_filled(Pos2::new(row_rect.left() + 5.0, row_rect.center().y), 4.0, dot_col);

    let btn_w = 24.0;
    let btn_rect = Rect::from_center_size(Pos2::new(row_rect.right() - btn_w * 0.5, row_rect.center().y), vec2(btn_w, 20.0));
    let btn_resp = ui.interact(btn_rect, ui.scope_id().with("track-presets-btn"), Sense::click());
    if btn_resp.hovered() {
        ui.painter().rect_filled(btn_rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.hover);
    }
    if let Some(tex) = crate::chrome::icon(ui.ctx(), "Sliders") {
        let icon_r = Rect::from_center_size(btn_rect.center(), vec2(15.0, 15.0));
        ui.painter().image(tex.id(), icon_r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), if btn_resp.hovered() { p.text } else { p.secondary });
    }
    btn_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, presets_tip));

    let text_left = row_rect.left() + 14.0;
    let text_budget = (btn_rect.left() - text_left - 4.0).max(24.0);
    let name = ui.interact(
        Rect::from_min_size(Pos2::new(text_left, row_rect.top()), vec2(text_budget, row_rect.height())),
        ui.scope_id().with("active-track-name"),
        Sense::hover(),
    );
    name.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
    name.on_hover_text(title);
    let mut job = egui::text::LayoutJob::simple_singleline(title.to_string(), theme::semibold(size), p.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(text_budget);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(Pos2::new(text_left, row_rect.center().y - galley.size().y * 0.5), galley, p.text);

    btn_resp.on_hover_text(presets_tip)
}

fn mix_track_keys(app: &mut Application, keys: &[String], which: &str) {
    let lanes: Vec<_> = keys.iter().filter_map(|k| dawsu_application::presentation::lane_by_key(app, k).ok()).collect();
    let clicked = lanes.first().cloned();
    dawsu_application::presentation::mix_lanes(app, lanes, which, clicked);
}

/// Picks one or more hitsound samples via the native multi-file dialog, or the test hook in `#[cfg(test)]`.
pub(crate) fn pick_sample_files() -> Vec<std::path::PathBuf> {
    #[cfg(test)]
    {
        if let Some(files) = SAMPLE_PICKS_FOR_TEST.with(|p| p.borrow_mut().take()) {
            return files;
        }
        if let Some(file) = SAMPLE_PICK_FOR_TEST.with(|p| p.borrow_mut().take()) {
            return vec![file];
        }
        Vec::new()
    }
    #[cfg(not(test))]
    rfd::FileDialog::new().add_filter("Sample", &["wav", "ogg", "mp3"]).pick_files().unwrap_or_default()
}

#[cfg(test)]
thread_local! {
    /// The single file `pick_sample_files` answers in a test.
    pub(crate) static SAMPLE_PICK_FOR_TEST: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
    /// Multiple files `pick_sample_files` answers in a test.
    pub(crate) static SAMPLE_PICKS_FOR_TEST: std::cell::RefCell<Option<Vec<std::path::PathBuf>>> = const { std::cell::RefCell::new(None) };
}

/// Applies one or more picked sample files: a single file with a target lane replaces that lane,
/// while multiple files replace the target lane (if given) with the first and add the rest as new
/// lanes in one undo step, surfacing MP3 Ranking Criteria warnings.
pub(crate) fn apply_picked_sample_files(
    app: &mut Application,
    map: &std::path::Path,
    replace_lane: Option<&dawsu_foundation::SampleIdentity>,
    files: &[std::path::PathBuf],
) {
    if files.is_empty() {
        return;
    }
    if files.len() == 1
        && let Some(lane) = replace_lane
    {
        replace_active_lane_sample(app, map, lane, &files[0]);
        return;
    }
    match app.drop_samples(map, replace_lane.cloned(), files) {
        Ok(()) => {
            let failed_tail = app.status().split_once("Not added:").map(|(_, rest)| rest.to_string()).unwrap_or_default();
            crate::timeline_dnd::warn_mp3_drops(app, files, &failed_tail);
        }
        Err(error) => app.set_error(Some(error)),
    }
}

/// Replaces `lane`'s sample on `map` with `file`, surfacing any error and pushing the osu! Ranking
/// Criteria warning when an `.mp3` hitsound is chosen.
pub(crate) fn replace_active_lane_sample(app: &mut Application, map: &std::path::Path, lane: &dawsu_foundation::SampleIdentity, file: &std::path::Path) {
    match app.replace_lane_sample(map, lane, file) {
        Err(error) => app.set_error(Some(error)),
        // osu! plays an MP3 hitsound, but the Ranking Criteria allow only WAV or OGG.
        Ok(()) if file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mp3")) => {
            let name = file.file_name().map_or_else(|| file.display().to_string(), |n| n.to_string_lossy().into_owned());
            app.push_warning(dawsu_application::SampleHealthIssue::Mp3ActiveHitsound.plain_english(&name));
        }
        Ok(()) => {}
    }
}
