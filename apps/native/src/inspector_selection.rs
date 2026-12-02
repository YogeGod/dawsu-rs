//! Decluttered 3-sub-section Selection Inspector (Wave 2 `W2-Q3`):
//! 1. `Selection` (open): summary, Start/Move, Vol readout + `▶`/`−5`/`+5`, gradient slider,
//!    sample-set & addition pills, action bar, conditional slider body.
//! 2. `Batch Volume & Scale` (collapsed): Set all / selection-scoped Scale % / Add delta + scope + `Scale by volume…`.
//! 3. `Rhythm Gallery` (collapsed): preset rhythm stamps + `Custom…`.

use crate::inspector::{Inspector, active_bar_ms, button, field_row, rhythm_presets, selected_sounds, selected_volume_range};
use crate::timeline::Lanes;
use crate::timeline_ux::blend;
use crate::transport::clock;
use dawsu_application::{Application, SelectionVolumeScope, TimelineEdit, selection::SliderBodySelection, view::SceneSnapshot};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet};
use eframe::egui::{self, Align2, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2, pos2, vec2};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// How the Selection's "Batch Volume & Scale" block applies its amount.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VolumeChangeMode {
    #[default]
    Absolute,
    ScalePercent,
    Relative,
}

impl VolumeChangeMode {
    pub const ALL: [Self; 3] = [Self::Absolute, Self::ScalePercent, Self::Relative];
    pub fn label(self) -> &'static str { match self { Self::Absolute => "Set all", Self::ScalePercent => "Scale %", Self::Relative => "Add delta" } }
    pub fn starting_amount(self) -> i32 { match self { Self::Absolute | Self::ScalePercent => 100, Self::Relative => 0 } }
    pub fn amount_label(self) -> &'static str { match self { Self::Absolute => "Set to", Self::ScalePercent => "Scale by", Self::Relative => "Change by" } }
    pub fn range(self) -> std::ops::RangeInclusive<i32> { match self { Self::Absolute => 5..=100, Self::ScalePercent => 0..=300, Self::Relative => -100..=100 } }
    pub fn clamp_amount(self, value: i32) -> i32 { let r = self.range(); value.clamp(*r.start(), *r.end()) }
}

/// Which hits/lanes the Selection's volume controls apply to (`SelectionVolumeScope`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VolumeScopeMode { #[default] SelectedHits, AllLanes, SelectedLanes }

impl VolumeScopeMode {
    pub const ALL: [Self; 3] = [Self::SelectedHits, Self::AllLanes, Self::SelectedLanes];
    pub fn from_backend(raw: &str) -> Self { match raw { "all" => Self::AllLanes, "selected" => Self::SelectedLanes, _ => Self::SelectedHits } }
    pub fn label(self) -> &'static str { match self { Self::SelectedHits => "Selected hits", Self::AllLanes => "All lanes", Self::SelectedLanes => "Selected lanes" } }
    pub fn hint(self, has_selected_lanes: bool) -> &'static str {
        match self {
            Self::SelectedHits => "Changes only the selected hits.",
            Self::AllLanes => "Changes all sounds at the selected times.",
            Self::SelectedLanes if has_selected_lanes => "Changes selected lanes at the selected times.",
            Self::SelectedLanes => "Select lanes to change their volume.",
        }
    }
}

pub(crate) struct ChangeVolumeState { pub(crate) mode: VolumeChangeMode, pub(crate) amount: i32 }
impl Default for ChangeVolumeState {
    fn default() -> Self { Self { mode: VolumeChangeMode::Absolute, amount: VolumeChangeMode::Absolute.starting_amount() } }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct SliderKey { pub(crate) count: usize, pub(crate) start_bits: u64, pub(crate) range: (i32, i32) }

/// Draft fields for the Slider body sounds form, re-seeded only when the difficulty or body changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SliderBodyDraft { pub set: Option<SampleSet>, pub whistle: bool, pub whistle_set: Option<SampleSet>, pub volume: i32 }
impl SliderBodyDraft {
    pub fn from_selection(body: &SliderBodySelection) -> Self {
        Self { set: body.set.and_then(sample_set_from_str), whistle: body.whistle, whistle_set: sample_set_from_str(body.whistle_set), volume: body.volume }
    }
}

pub fn sample_set_from_str(name: &str) -> Option<SampleSet> { match name { "normal" => Some(SampleSet::Normal), "soft" => Some(SampleSet::Soft), "drum" => Some(SampleSet::Drum), _ => None } }
pub fn sample_set_label(set: Option<SampleSet>) -> &'static str { match set { Some(SampleSet::Normal) => "Normal", Some(SampleSet::Soft) => "Soft", Some(SampleSet::Drum) => "Drum", None => "Current sample" } }
pub fn whistle_set_label(set: Option<SampleSet>) -> &'static str { match set { Some(SampleSet::Normal) => "Normal", Some(SampleSet::Soft) => "Soft", Some(SampleSet::Drum) => "Drum", None => "Auto" } }

/// Tauri `parseClock`: reads an osu! editor timestamp (`01:45.263` or `01:45:263`) or plain milliseconds.
pub fn parse_clock(text: &str) -> Option<f64> {
    let value = text.trim();
    if value.is_empty() { return None; }
    let head = value.split(char::is_whitespace).next().unwrap_or("");
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let Some((minutes, rest)) = head.split_once(':') {
        let (seconds, mark, part) = match rest.find(['.', ':']) {
            Some(at) => (&rest[..at], Some(rest.as_bytes()[at]), Some(&rest[at + 1..])),
            None => (rest, None, None),
        };
        if !digits(minutes) || !digits(seconds) || seconds.len() > 2 || !part.is_none_or(|m| digits(m) && m.len() <= 3) {
            return None;
        }
        let (m, s): (f64, f64) = (minutes.parse().ok()?, seconds.parse().ok()?);
        let millis = match (mark, part) {
            (Some(b'.'), Some(p)) => format!("{p:0<3}").parse::<f64>().ok()?,
            (Some(b':'), Some(p)) => p.parse::<f64>().ok()?,
            _ => 0.0,
        };
        let ms = m * 60_000.0 + s * 1_000.0 + millis;
        return ms.is_finite().then_some(ms);
    }
    let (whole, fraction) = value.split_once('.').map_or((value, None), |(w, f)| (w, Some(f)));
    if !digits(whole) || fraction.is_some_and(|f| !digits(f)) { return None; }
    value.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Tauri `moveStart`: returns `Some(ms)` only when `typed` parses and differs from the shown clock.
pub fn parse_move_start(typed: &str, current_start_ms: f64) -> Option<f64> {
    if typed.trim() == clock(current_start_ms) { return None; }
    parse_clock(typed)
}

pub fn osu_volume_to_midi_velocity(volume: i32) -> u8 {
    dawsu_application::drum_vst::gain_to_midi_velocity(volume as f32 / 100.0)
}

pub fn velocity_tier(velocity: u8) -> &'static str {
    match velocity { ..=71 => "ghost", 72..=104 => "mid", _ => "hard" }
}

pub fn volume_slider_value(lo: i32, hi: i32) -> i32 {
    if lo == hi { lo.clamp(5, 100) } else { (f64::from(lo + hi) / 2.0 + 0.5).floor() as i32 }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SetPill {
    pub label: &'static str,
    pub active: bool,
    pub mixed: bool,
    pub disabled: bool,
    pub title: String,
}

pub fn sample_set_pills(set: Option<&str>, has_custom_file: bool) -> Vec<SetPill> {
    let custom_only = has_custom_file && set.is_none();
    [("soft", "Soft"), ("normal", "Normal"), ("drum", "Drum")]
        .into_iter()
        .map(|(id, label)| SetPill {
            label,
            active: set == Some(id),
            mixed: set == Some("mixed"),
            disabled: custom_only,
            title: if custom_only { "Custom sample files keep their own filenames".into() } else { format!("Set sample set to {label}") },
        })
        .collect()
}

pub(crate) fn selected_lane_identities(app: &Application, lanes: &Lanes) -> BTreeSet<SampleIdentity> {
    let Some(doc) = app.document() else { return BTreeSet::new() };
    let hits = doc.composer.hitsounds();
    crate::timeline::volume_rows(lanes, app.active_lane())
        .into_iter()
        .filter_map(|row| doc.composer.lanes.get(row))
        .map(|lane| hits.lane_slot(lane).unwrap_or(lane).clone())
        .collect()
}

pub(crate) fn apply_volume_scope(app: &mut Application, lanes: &Lanes, mode: VolumeScopeMode) {
    let scope = match mode {
        VolumeScopeMode::SelectedHits => SelectionVolumeScope::SelectedHits,
        VolumeScopeMode::AllLanes => SelectionVolumeScope::AllLanes,
        VolumeScopeMode::SelectedLanes => SelectionVolumeScope::SelectedLanes(selected_lane_identities(app, lanes)),
    };
    if let Err(error) = app.set_selection_volume_scope(scope) {
        app.set_error(Some(error));
    }
}

fn apply_scoped_volume(app: &mut Application, lanes: &Lanes, scope: VolumeScopeMode, value: i32, relative: bool) {
    if scope == VolumeScopeMode::SelectedLanes { apply_volume_scope(app, lanes, scope); }
    app.selection_volume(value, relative);
}

pub(crate) fn commit_volume_slider(app: &mut Application, lanes: &Lanes, scope: VolumeScopeMode, lo: i32, hi: i32, target: i32) {
    if lo != hi {
        let delta = target - volume_slider_value(lo, hi);
        if delta != 0 { apply_scoped_volume(app, lanes, scope, delta, true); }
    } else {
        apply_scoped_volume(app, lanes, scope, target, false);
    }
}

fn mini_btn(ui: &mut egui::Ui, enabled: bool, text: &str, min_size: Vec2, font: f32, pad: Vec2) -> egui::Response {
    let p = crate::theme::palette();
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = pad;
        ui.add_enabled(enabled, egui::Button::new(RichText::new(text).size(font)).fill(p.control).stroke(Stroke::new(1.0, p.border)).corner_radius(4).min_size(min_size))
    }).inner
}

fn compact_btn(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response { mini_btn(ui, enabled, text, vec2(0.0, 24.0), 11.5, vec2(5.0, 2.0)) }
fn step_btn(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response { mini_btn(ui, enabled, text, vec2(24.0, 22.0), 11.0, vec2(4.0, 1.0)) }

fn choice_pill(ui: &mut egui::Ui, enabled: bool, active: bool, text: &str) -> egui::Response {
    let p = crate::theme::palette();
    let (fill, ink, stroke) = if active && enabled { (p.accent, p.accent_ink, Stroke::NONE) } else { (p.control, if enabled { p.text } else { p.disabled }, Stroke::new(1.0, p.border)) };
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 2.0);
        ui.add_enabled(enabled, egui::Button::selectable(active, RichText::new(text).size(11.5).color(ink)).fill(fill).stroke(stroke).corner_radius(4).min_size(vec2(0.0, 22.0)))
    }).inner
}

fn trash_button(ui: &mut egui::Ui, enabled: bool) -> egui::Response {
    let p = crate::theme::palette();
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if !enabled { p.panel } else if resp.hovered() { blend(p.control, p.error, 0.28) } else { blend(p.control, p.error, 0.14) };
    let border = if !enabled { p.border } else { blend(p.border, p.error, 0.45) };
    let tint = if enabled { p.error } else { p.disabled };
    ui.painter().rect(rect, CornerRadius::same(4), fill, Stroke::new(1.0, border), egui::StrokeKind::Inside);
    if let Some(tex) = crate::chrome::icon(ui.ctx(), "Trash2") {
        ui.painter().image(tex.id(), Rect::from_center_size(rect.center(), Vec2::splat(13.0)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), tint);
    } else {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, "×", FontId::proportional(13.0), tint);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, "Delete"));
    resp.on_hover_text("Delete").on_disabled_hover_text("Delete")
}

/// Renders the 3 collapsible Cubase Selection sub-sections inside the Left Inspector.
pub(crate) fn show(ui: &mut egui::Ui, app: &mut Application, scene: &SceneSnapshot, lanes: &Lanes, state: &mut Inspector, path: &Option<PathBuf>) {
    show_sections(ui, app, scene.selection.as_ref(), scene.range.is_some(), scene.pattern_stamp_step, lanes, state, path);
}

#[expect(clippy::too_many_arguments, reason = "decouples Selection sub-sections from full SceneSnapshot for unit testing")]
fn show_sections(ui: &mut egui::Ui, app: &mut Application, raw_selection: Option<&dawsu_application::selection::SelectionSummary>, has_range: bool, pattern_stamp_step: Option<f64>, lanes: &Lanes, state: &mut Inspector, path: &Option<PathBuf>) {
    let busy = app.is_busy() || app.is_stroke_open();
    let selection = raw_selection.filter(|s| s.count > 0);
    let scope_mode = VolumeScopeMode::from_backend(app.selection_volume_scope_str());
    let sel_title = match selection {
        Some(s) => format!("Selection · {} {}", s.count, if s.count == 1 { "hit" } else { "hits" }),
        None => "Selection".into(),
    };
    crate::inspector_chrome::section_header(ui, "selection", &sel_title, Some("Selection"), true, Some("Sliders"), None, |ui| {
        show_selection_core(ui, app, has_range, lanes, state, path, selection, scope_mode, busy);
    });
    crate::inspector_chrome::section_header(ui, "batch-volume", "Batch Volume & Scale", Some("Batch Volume & Scale"), false, Some("Volume2"), None, |ui| {
        show_batch_volume(ui, app, lanes, state, selection.is_some(), scope_mode, busy);
    });
    crate::inspector_chrome::section_header(ui, "rhythm-gallery", "Rhythm Gallery", Some("Rhythm Gallery"), false, Some("Music"), None, |ui| {
        show_rhythm_gallery(ui, app, pattern_stamp_step, selection.is_some(), busy);
    });
}

#[expect(clippy::too_many_arguments, reason = "Selection core sub-section renders live editor state without owning it")]
fn show_selection_core(ui: &mut egui::Ui, app: &mut Application, has_range: bool, lanes: &Lanes, state: &mut Inspector, path: &Option<PathBuf>, selection: Option<&dawsu_application::selection::SelectionSummary>, scope_mode: VolumeScopeMode, busy: bool) {
    let p = crate::theme::palette();
    let Some(selection) = selection else {
        state.start = None; state.start_key = None; state.slider_draft = None; state.slider_key = None; state.slider_body_key = None; state.slider_body = None;
        ui.label(RichText::new("Nothing selected").size(12.0).color(p.secondary));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            if compact_btn(ui, !busy && has_range, "Edit range…").on_disabled_hover_text("Mark a range with the Range tool first").clicked() { app.command("editRange"); }
            if compact_btn(ui, !busy, "Scale by volume…").clicked() { app.command("scaleByVolume"); }
        });
        return;
    };

    let sounds = selected_sounds(lanes);
    let plural = if selection.count == 1 { "" } else { "s" };
    let summary_text = if sounds.is_empty() { format!("{} hit{plural} selected", selection.count) } else { format!("{} hit{plural} selected · {sounds}", selection.count) };
    ui.label(RichText::new(summary_text).size(11.5).color(p.text));
    ui.add_space(3.0);

    let start_key = (path.clone(), selection.start.to_bits());
    if state.start_key.as_ref() != Some(&start_key) { state.start_key = Some(start_key); state.start = Some(clock(selection.start)); }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let start_lbl = ui.label(RichText::new("Start").size(12.0).color(p.secondary));
        let text = state.start.get_or_insert_with(|| clock(selection.start));
        let edit = ui.add_enabled(!busy, egui::TextEdit::singleline(text).desired_width(84.0).font(egui::TextStyle::Monospace).hint_text("00:00.000"))
            .labelled_by(start_lbl.id).on_hover_text("Start, as 01:45.263 or in milliseconds");
        let enter = !busy && edit.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let escape = edit.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if enter || compact_btn(ui, !busy, "Move").clicked() {
            if let (Some(ms), Some(doc_path)) = (parse_move_start(text, selection.start), path.clone()) { app.apply_timeline_edit(&doc_path, TimelineEdit::MoveSelectionStart(ms)); }
            state.start = Some(clock(selection.start));
            state.start_key = None;
        } else if escape {
            state.start = Some(clock(selection.start));
        }
    });

    if let Some((lo, hi)) = selected_volume_range(lanes) {
        let key = SliderKey { count: selection.count, start_bits: selection.start.to_bits(), range: (lo, hi) };
        if state.slider_key != Some(key) { state.slider_key = Some(key); state.slider_draft = None; }
        let slider_val = state.slider_draft.unwrap_or_else(|| volume_slider_value(lo, hi));
        let shown = if let Some(draft) = state.slider_draft { format!("{draft}%") } else if lo == hi { format!("{lo}%") } else { format!("{lo}–{hi}%") };
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("Vol").size(12.0).color(p.secondary));
            ui.label(RichText::new(&shown).monospace().size(11.5).color(p.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                if step_btn(ui, !busy, "+5").clicked() { apply_scoped_volume(app, lanes, scope_mode, 5, true); }
                if step_btn(ui, !busy, "−5").clicked() { apply_scoped_volume(app, lanes, scope_mode, -5, true); }
                if step_btn(ui, !busy, "▶").on_hover_text("Audition selected hits").clicked() { app.audition_selection(); }
            });
        });
        if state.drums {
            let vel = osu_volume_to_midi_velocity(slider_val);
            ui.label(RichText::new(format!("Vel {vel} ({})", velocity_tier(vel))).monospace().size(11.0).color(p.muted));
        }
        let mut volume = slider_val;
        let slider = crate::inspector_chrome::gradient_volume_slider(ui, "sel-vol-slider", &mut volume, !busy);
        let dragging = slider.dragged() || slider.is_pointer_button_down_on();
        if dragging { state.slider_draft = Some(volume); }
        if slider.drag_stopped() || (slider.clicked() && state.slider_draft.is_some()) {
            let target = state.slider_draft.take().unwrap_or(volume);
            commit_volume_slider(app, lanes, scope_mode, lo, hi, target);
        } else if slider.changed() && !dragging {
            state.slider_draft = None;
            commit_volume_slider(app, lanes, scope_mode, lo, hi, volume);
        } else if !dragging {
            state.slider_draft = None;
        }
    } else {
        state.slider_draft = None; state.slider_key = None;
    }

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (pill, set) in sample_set_pills(selection.sample_set, selection.has_custom_file).into_iter().zip([SampleSet::Soft, SampleSet::Normal, SampleSet::Drum]) {
            let text = if pill.mixed { format!("{}*", pill.label) } else { pill.label.to_string() };
            if choice_pill(ui, !busy && !pill.disabled, pill.active, &text).on_hover_text(&pill.title).on_disabled_hover_text(&pill.title).clicked() { app.set_selection_sample_set(set); }
        }
    });
    if let Some(additions) = &selection.additions {
        ui.add_space(3.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (label, title, state_str, sound) in [("W", "Whistle", additions.whistle, Hitsound::Whistle), ("F", "Finish", additions.finish, Hitsound::Finish), ("C", "Clap", additions.clap, Hitsound::Clap)] {
                let text = if state_str == "mixed" { format!("{label}*") } else { label.to_string() };
                if choice_pill(ui, !busy, state_str == "on", &text).on_hover_text(title).clicked() { app.toggle_selection_addition(sound); }
            }
        });
    }

    ui.add_space(4.0);
    ui.label(RichText::new(format!("On object: {}", selection.object)).size(11.5).color(p.muted));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        if compact_btn(ui, !busy, "Quantize…").clicked() { app.command("quantizeDialog"); }
        if compact_btn(ui, !busy, "Repeat…").clicked() { app.command("repeat"); }
        if compact_btn(ui, !busy, "Dup").on_hover_text("Duplicate").clicked() { app.command("duplicate"); }
        if trash_button(ui, !busy).clicked() { app.command("delete"); }
    });

    if let Some(body) = selection.slider_body.as_ref() {
        show_slider_body(ui, app, state, path, body, busy);
    } else {
        state.slider_body_key = None; state.slider_body = None;
    }
}

fn show_slider_body(ui: &mut egui::Ui, app: &mut Application, state: &mut Inspector, path: &Option<PathBuf>, body: &SliderBodySelection, busy: bool) {
    let p = crate::theme::palette();
    let body_key = (path.clone(), body.clone());
    if state.slider_body_key.as_ref() != Some(&body_key) { state.slider_body_key = Some(body_key); state.slider_body = Some(SliderBodyDraft::from_selection(body)); }
    let Some(draft) = state.slider_body.as_mut() else { return };
    ui.add_space(6.0);
    ui.label(RichText::new("Slider body sounds").size(12.0).family(crate::theme::semi_family()).color(p.secondary));
    field_row(ui, "Slide & tick set", 28.0, |ui| {
        ui.add_enabled_ui(!busy && body.set.is_some(), |ui| {
            egui::ComboBox::from_id_salt("insp-body-set").width(76.0).selected_text(sample_set_label(draft.set)).show_ui(ui, |ui| {
                for set in [SampleSet::Normal, SampleSet::Soft, SampleSet::Drum] { ui.selectable_value(&mut draft.set, Some(set), sample_set_label(Some(set))); }
            });
        });
    });
    let mut whistle_clicked = false;
    field_row(ui, "Whistle on slide", 28.0, |ui| ui.add_enabled_ui(!busy, |ui| { whistle_clicked = crate::chrome::switch(ui, draft.whistle).clicked(); }).inner);
    if whistle_clicked { draft.whistle = !draft.whistle; }
    field_row(ui, "Whistle set", 28.0, |ui| {
        ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_salt("insp-body-whistle-set").width(76.0).selected_text(whistle_set_label(draft.whistle_set)).show_ui(ui, |ui| {
                for choice in [None, Some(SampleSet::Normal), Some(SampleSet::Soft), Some(SampleSet::Drum)] { ui.selectable_value(&mut draft.whistle_set, choice, whistle_set_label(choice)); }
            });
        });
    });
    field_row(ui, "Body volume", 28.0, |ui| {
        ui.label(RichText::new("%").size(11.0));
        ui.add_enabled(!busy, egui::DragValue::new(&mut draft.volume).range(5..=100));
    });
    ui.add_space(2.0);
    if button(ui, !busy, "Apply").clicked() && let Err(error) = app.edit_slider_body(body.index, draft.set, Some(draft.whistle_set), draft.whistle, draft.volume) {
        app.set_error(Some(error));
    }
}

fn show_batch_volume(ui: &mut egui::Ui, app: &mut Application, lanes: &Lanes, state: &mut Inspector, has_selection: bool, scope_mode: VolumeScopeMode, busy: bool) {
    let p = crate::theme::palette();
    let mut mode = state.change_volume.mode;
    field_row(ui, "Mode", 28.0, |ui| {
        ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_salt("insp-volume-mode").width(96.0).selected_text(mode.label()).show_ui(ui, |ui| {
                for choice in VolumeChangeMode::ALL { ui.selectable_value(&mut mode, choice, choice.label()); }
            });
        });
    });
    if mode != state.change_volume.mode { state.change_volume.mode = mode; state.change_volume.amount = mode.starting_amount(); }

    let amount_range = state.change_volume.mode.range();
    let mut amount = state.change_volume.amount;
    field_row(ui, state.change_volume.mode.amount_label(), 28.0, |ui| {
        ui.label(RichText::new("%").size(11.0));
        if ui.add_enabled(!busy, egui::DragValue::new(&mut amount).range(amount_range)).changed() {
            state.change_volume.amount = state.change_volume.mode.clamp_amount(amount);
        }
    });

    let mut picked_scope = scope_mode;
    field_row(ui, "Scope", 28.0, |ui| {
        ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_salt("insp-volume-scope").width(104.0).selected_text(picked_scope.label()).show_ui(ui, |ui| {
                for choice in VolumeScopeMode::ALL { ui.selectable_value(&mut picked_scope, choice, choice.label()); }
            });
        });
    });
    if picked_scope != scope_mode { apply_volume_scope(app, lanes, picked_scope); }

    let active_scope = VolumeScopeMode::from_backend(app.selection_volume_scope_str());
    let has_selected_lanes = !selected_lane_identities(app, lanes).is_empty();
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        if compact_btn(ui, !busy && has_selection, "Apply").clicked() {
            let val = state.change_volume.mode.clamp_amount(state.change_volume.amount);
            match state.change_volume.mode {
                VolumeChangeMode::Absolute => apply_scoped_volume(app, lanes, active_scope, val, false),
                VolumeChangeMode::ScalePercent => {
                    apply_volume_scope(app, lanes, active_scope);
                    let _ = app.scale_selection_volume(f64::from(val));
                }
                VolumeChangeMode::Relative => apply_scoped_volume(app, lanes, active_scope, val, true),
            }
        }
        // Rendered here ONLY when hits are selected (0-hit Selection renders it when unselected).
        if has_selection && compact_btn(ui, !busy, "Scale by volume…").clicked() { app.command("scaleByVolume"); }
    });
    ui.add_space(2.0);
    ui.label(RichText::new(active_scope.hint(has_selected_lanes)).size(11.0).color(p.muted));
}

fn show_rhythm_gallery(ui: &mut egui::Ui, app: &mut Application, pattern_stamp_step: Option<f64>, has_selection: bool, busy: bool) {
    let ready = !busy && has_selection;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for preset in rhythm_presets(active_bar_ms(pattern_stamp_step, None, None), 4.0) {
            if compact_btn(ui, ready, preset.label).on_hover_text(preset.title).on_disabled_hover_text("Select hits to stamp a rhythm").clicked() {
                app.pattern_stamp(dawsu_application::PatternStampOptions {
                    repeat_count: preset.count, step_ms: preset.step_ms, snap_to_objects: true, quantize_volumes: false, ..Default::default()
                });
            }
        }
        if compact_btn(ui, ready, "Custom…").on_hover_text("Pattern stamp…").on_disabled_hover_text("Select hits to stamp a rhythm").clicked() {
            app.command("patternStamp");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{Lanes, Row};
    use dawsu_application::selection::{SelectionAdditions, SelectionSummary};

    #[test]
    fn volume_change_mode_defaults_labels_and_clamps() {
        assert_eq!(VolumeChangeMode::Absolute.label(), "Set all");
        assert_eq!(VolumeChangeMode::ScalePercent.label(), "Scale %");
        assert_eq!(VolumeChangeMode::Relative.label(), "Add delta");

        assert_eq!(VolumeChangeMode::Absolute.starting_amount(), 100);
        assert_eq!(VolumeChangeMode::ScalePercent.starting_amount(), 100);
        assert_eq!(VolumeChangeMode::Relative.starting_amount(), 0);

        assert_eq!(VolumeChangeMode::Absolute.amount_label(), "Set to");
        assert_eq!(VolumeChangeMode::ScalePercent.amount_label(), "Scale by");
        assert_eq!(VolumeChangeMode::Relative.amount_label(), "Change by");

        assert_eq!(VolumeChangeMode::Absolute.range(), 5..=100);
        assert_eq!(VolumeChangeMode::ScalePercent.range(), 0..=300);
        assert_eq!(VolumeChangeMode::Relative.range(), -100..=100);

        assert_eq!(VolumeChangeMode::Absolute.clamp_amount(-10), 5);
        assert_eq!(VolumeChangeMode::Absolute.clamp_amount(0), 5);
        assert_eq!(VolumeChangeMode::Absolute.clamp_amount(150), 100);
        assert_eq!(VolumeChangeMode::ScalePercent.clamp_amount(-20), 0);
        assert_eq!(VolumeChangeMode::ScalePercent.clamp_amount(400), 300);
        assert_eq!(VolumeChangeMode::Relative.clamp_amount(-150), -100);
        assert_eq!(VolumeChangeMode::Relative.clamp_amount(120), 100);

        let default_state = ChangeVolumeState::default();
        assert_eq!(default_state.mode, VolumeChangeMode::Absolute);
        assert_eq!(default_state.amount, 100);
    }

    #[test]
    fn mixed_volumes_and_sets_read_as_tauri_s() {
        assert_eq!((volume_slider_value(80, 80), volume_slider_value(60, 80), volume_slider_value(61, 80)), (80, 70, 71));
        let standard = sample_set_pills(Some("soft"), false);
        assert!(standard[0].active && standard.iter().all(|p| !p.disabled && !p.mixed));
        let custom = sample_set_pills(None, true);
        assert!(custom.iter().all(|p| p.disabled) && custom[0].title.contains("Custom sample files"));
        assert!(sample_set_pills(Some("mixed"), false).iter().all(|p| p.mixed && !p.active));
    }

    #[test]
    fn the_drum_velocity_reads_as_tauri_s() {
        assert_eq!([0, 50, 80, 100].map(osu_volume_to_midi_velocity), [1, 64, 102, 127]);
        assert_eq!([50, 71, 72, 104, 105].map(velocity_tier), ["ghost", "ghost", "mid", "mid", "hard"]);
    }

    #[test]
    fn volume_scope_mode_maps_backend_strings_and_hints() {
        assert_eq!(VolumeScopeMode::from_backend("hits"), VolumeScopeMode::SelectedHits);
        assert_eq!(VolumeScopeMode::from_backend("all"), VolumeScopeMode::AllLanes);
        assert_eq!(VolumeScopeMode::from_backend("selected"), VolumeScopeMode::SelectedLanes);
        assert_eq!(VolumeScopeMode::from_backend("unknown"), VolumeScopeMode::SelectedHits);
        assert_eq!(VolumeScopeMode::SelectedHits.hint(false), "Changes only the selected hits.");
        assert_eq!(VolumeScopeMode::AllLanes.hint(false), "Changes all sounds at the selected times.");
        assert_eq!(VolumeScopeMode::SelectedLanes.hint(true), "Changes selected lanes at the selected times.");
        assert_eq!(VolumeScopeMode::SelectedLanes.hint(false), "Select lanes to change their volume.");
    }

    #[test]
    fn parse_move_start_skips_unchanged_clock_and_parses_new_time() {
        assert_eq!(parse_move_start("00:01.250", 1250.4), None);
        assert_eq!(parse_move_start("  00:01.250  ", 1250.0), None);
        assert_eq!(parse_move_start("00:02.500", 1250.0), Some(2500.0));
        assert_eq!(parse_move_start("01:45:7 (1,2) -", 1250.0), Some(105_007.0));
        assert_eq!(parse_move_start("01:45.7", 1250.0), Some(105_700.0));
        assert_eq!(parse_move_start("3000", 1250.0), Some(3000.0));
        assert_eq!(parse_move_start("3000.5", 1250.0), Some(3000.5));
        assert_eq!(parse_move_start("not a time", 1250.0), None);
    }

    #[test]
    fn parse_clock_rejects_overflowing_minutes() {
        let huge = format!("{}:00", "9".repeat(400));
        assert_eq!(parse_clock(&huge), None);
        assert_eq!(parse_move_start(&huge, 1000.0), None);
    }

    #[test]
    fn slider_body_draft_maps_sets_and_labels() {
        let body = SliderBodySelection { index: 2, set: Some("soft"), start: 1000.0, volume: 75, whistle: true, whistle_set: "drum" };
        let draft = SliderBodyDraft::from_selection(&body);
        assert_eq!(draft, SliderBodyDraft { set: Some(SampleSet::Soft), whistle: true, whistle_set: Some(SampleSet::Drum), volume: 75 });
        assert_eq!(sample_set_label(None), "Current sample");
        assert_eq!(sample_set_label(Some(SampleSet::Normal)), "Normal");
        assert_eq!(whistle_set_label(None), "Auto");
        assert_eq!(whistle_set_label(Some(SampleSet::Drum)), "Drum");

        let custom_body = SliderBodySelection { index: 0, set: None, start: 0.0, volume: 100, whistle: false, whistle_set: "auto" };
        let custom = SliderBodyDraft::from_selection(&custom_body);
        assert_eq!((custom.set, custom.whistle_set), (None, None));
    }

    fn test_selection_and_lanes(count: usize) -> (Option<SelectionSummary>, Lanes) {
        let selection = (count > 0).then(|| SelectionSummary {
            count,
            start: 12_500.0,
            object: "Slider head".into(),
            sample_set: Some("normal"),
            has_custom_file: false,
            additions: Some(SelectionAdditions { whistle: "off", finish: "on", clap: "mixed" }),
            slider_body: None,
        });
        let lanes = Lanes {
            rows: vec![Row {
                scene_row: 0,
                key: "normal:finish".into(),
                members: vec![0],
                keys: vec!["normal:finish".into()],
                colour_key: String::new(),
                colour: None,
                name: "Finish".into(),
                caption: None,
                set: "Normal".into(),
                icon: crate::lanes::LaneIcon::File,
                group: None,
                muted: false,
                solo: false,
                family: None,
                family_head: false,
                layer: false,
                can_add_layer: false,
                remove: None,
                can_replace: false,
                default_name: String::new(),
                hit_count: count,
                source_key: String::new(),
                vst: None,
                gains: Vec::new(),
                on_object: Vec::new(),
                hits_ms: vec![12_500.0; count.max(1)],
                volumes: if count > 1 { vec![Some(30), Some(67)] } else { vec![Some(80)] },
                selected: if count > 1 { vec![true, true] } else { vec![count > 0] },
            }],
            header: Vec::new(),
            hidden_skin: 0,
            overview: Vec::new(),
        };
        (selection, lanes)
    }

    #[test]
    fn scale_by_volume_button_is_unique_across_selection_and_batch_states() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Application::new();
        let mut state = Inspector::default();
        state.drums = true;

        let run_frame = |ctx: &egui::Context, app: &mut Application, state: &mut Inspector, count: usize, events: Vec<egui::Event>| {
            let (selection, lanes) = test_selection_and_lanes(count);
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                egui::Panel::left("test-left-insp").exact_size(214.0).show(ui, |ui| {
                    show_sections(ui, app, selection.as_ref(), false, None, &lanes, state, &None);
                });
            });
            out.textures_delta.clear();
            out.platform_output.accesskit_update.expect("accesskit").nodes
        };

        // 0 hits selected: Selection has 1 "Scale by volume…"; Batch Volume & Scale is collapsed.
        let nodes0 = run_frame(&ctx, &mut app, &mut state, 0, Vec::new());
        let scale0 = nodes0.iter().filter(|(_, n)| n.label() == Some("Scale by volume…")).count();
        assert_eq!(scale0, 1, "0-hit selection must render exactly one 'Scale by volume…' button");

        // Expand "Batch Volume & Scale" while 0 hits are selected: STILL only 1 "Scale by volume…"!
        let batch_rect = nodes0
            .iter()
            .find(|(_, n)| n.label() == Some("Batch Volume & Scale"))
            .and_then(|(_, n)| n.bounds())
            .expect("Batch Volume & Scale header");
        let pt = pos2(((batch_rect.x0 + batch_rect.x1) * 0.5) as f32, ((batch_rect.y0 + batch_rect.y1) * 0.5) as f32);
        let nodes0_open = run_frame(
            &ctx,
            &mut app,
            &mut state,
            0,
            vec![
                egui::Event::PointerMoved(pt),
                egui::Event::PointerButton { pos: pt, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
                egui::Event::PointerButton { pos: pt, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
            ],
        );
        let scale0_open = nodes0_open.iter().filter(|(_, n)| n.label() == Some("Scale by volume…")).count();
        assert_eq!(scale0_open, 1, "Expanding Batch Volume with 0 hits must keep 'Scale by volume…' unique");

        // Switch to 2 hits selected (Batch Volume still open): Selection drops it, Batch Volume adds it -> STILL 1!
        let nodes2 = run_frame(&ctx, &mut app, &mut state, 2, Vec::new());
        let scale2 = nodes2.iter().filter(|(_, n)| n.label() == Some("Scale by volume…")).count();
        assert_eq!(scale2, 1, "With hits selected and Batch Volume open, 'Scale by volume…' must still be unique");
        let has_label = |role, text| {
            nodes2.iter().any(|(_, n)| n.role() == role && (n.label() == Some(text) || n.value() == Some(text)))
        };
        assert!(has_label(egui::accesskit::Role::Label, "2 hits selected · Finish (Normal)"));
        assert!(has_label(egui::accesskit::Role::Label, "30–67%"));
        assert!(has_label(egui::accesskit::Role::Label, "Vel 62 (ghost)"));
        assert!(has_label(egui::accesskit::Role::Button, "Delete"));
        assert!(has_label(egui::accesskit::Role::Button, "Quantize…"));
        assert!(has_label(egui::accesskit::Role::Button, "Repeat…"));
        assert!(has_label(egui::accesskit::Role::Button, "−5"));
        assert!(has_label(egui::accesskit::Role::Button, "+5"));
        assert!(nodes2.iter().any(|(_, n)| n.role() == egui::accesskit::Role::Slider));

        // Verify narrow card fit: key interactive controls stay within the 214 px left panel,
        // and Drums velocity caption sits on the next line below the Vol row.
        for label in ["Move", "▶", "−5", "+5", "Quantize…", "Repeat…", "Dup", "Delete"] {
            let bounds = nodes2
                .iter()
                .find(|(_, n)| n.label() == Some(label))
                .and_then(|(_, n)| n.bounds())
                .unwrap_or_else(|| panic!("expected control {label:?}"));
            assert!(bounds.x1 <= 214.5, "control {label:?} overflowed left panel: right={}", bounds.x1);
        }
        let minus_y1 = nodes2.iter().find(|(_, n)| n.label() == Some("−5")).and_then(|(_, n)| n.bounds()).unwrap().y1;
        let vel_y0 = nodes2.iter().find(|(_, n)| n.role() == egui::accesskit::Role::Label && n.value() == Some("Vel 62 (ghost)")).and_then(|(_, n)| n.bounds()).unwrap().y0;
        assert!(vel_y0 >= minus_y1 - 2.0, "Drums velocity caption must sit below Vol row: vel_y0={vel_y0}, minus_y1={minus_y1}");

        // Collapsing Selection persists across dynamic selection count changes (2 -> 5 -> 0).
        let sel_rect = nodes2.iter().find(|(_, n)| n.label() == Some("Selection")).and_then(|(_, n)| n.bounds()).unwrap();
        let sel_pt = pos2(((sel_rect.x0 + sel_rect.x1) * 0.5) as f32, ((sel_rect.y0 + sel_rect.y1) * 0.5) as f32);
        let _ = run_frame(
            &ctx,
            &mut app,
            &mut state,
            2,
            vec![
                egui::Event::PointerMoved(sel_pt),
                egui::Event::PointerButton { pos: sel_pt, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
                egui::Event::PointerButton { pos: sel_pt, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
            ],
        );
        let nodes5_closed = run_frame(&ctx, &mut app, &mut state, 5, Vec::new());
        assert!(!nodes5_closed.iter().any(|(_, n)| n.label() == Some("Quantize…")), "Selection must stay collapsed when count changes 2 -> 5");
        let nodes0_closed = run_frame(&ctx, &mut app, &mut state, 0, Vec::new());
        assert!(!nodes0_closed.iter().any(|(_, n)| n.value() == Some("Nothing selected")), "Selection must stay collapsed when count changes 5 -> 0");
    }
}
