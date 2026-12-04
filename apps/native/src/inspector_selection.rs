//! Decluttered Selection Inspector split into 2 Cubase collapsible sub-sections (Wave 2, `W2-Q3`):
//! 1. **`Selection · N hits`** (`id: "selection-core"`, open by default) — core hit metadata,
//!    Start + Move, Volume + inline Audition + `−5`/`+5` + osu! gradient slider, Soft/Normal/Drum
//!    and W/F/C pills, action row (`Quantize… | Repeat… | Dup | Delete`), and conditional Slider
//!    body sounds editor (`"Apply body"`).
//! 2. **`Batch Volume & Scale`** (`id: "selection-batch-volume"`, collapsed by default) — shown
//!    only when hits are selected or a range is marked (P2-02); supports `Set all`, `Scale %` (`TimelineEdit::Scale`), and `Relative`.
//!
//! Drops toolbar duplicates (`Insert volume` and `Audition`).

use crate::dock::{Dock, Section};
use crate::inspector::{button, field_row, osu_volume_to_midi_velocity, sample_set_pills, summary, velocity_tier, volume_slider_value};
use crate::inspector_chrome::{SectionHeaderSpec, cubase_section, volume_gradient_slider};
use crate::theme;
use crate::timeline::Lanes;
use crate::transport::clock;
use dawsu_application::{
    Application, SelectionVolumeScope, TimelineEdit,
    selection::SliderBodySelection,
    view::SceneSnapshot,
};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet};
use eframe::egui::{self, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, vec2};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// How the Selection's "Batch Volume & Scale" block applies its amount.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VolumeChangeMode {
    #[default]
    Absolute,
    Scale,
    Relative,
}

impl VolumeChangeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Absolute => "Set all",
            Self::Scale => "Scale %",
            Self::Relative => "Relative",
        }
    }

    /// Set all & Scale % start at 100%, Relative starts at 0%.
    pub fn starting_amount(self) -> i32 {
        match self {
            Self::Absolute | Self::Scale => 100,
            Self::Relative => 0,
        }
    }

    pub fn amount_label(self) -> &'static str {
        match self {
            Self::Absolute => "Set to",
            Self::Scale => "Scale by",
            Self::Relative => "Change by",
        }
    }

    pub fn range(self) -> std::ops::RangeInclusive<i32> {
        match self {
            Self::Absolute => 0..=100,
            Self::Scale => 0..=400,
            Self::Relative => -100..=100,
        }
    }

    pub fn clamp_amount(self, value: i32) -> i32 {
        let range = self.range();
        value.clamp(*range.start(), *range.end())
    }
}

/// Which hits/lanes the Selection's volume controls apply to (`SelectionVolumeScope`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VolumeScopeMode {
    #[default]
    SelectedHits,
    AllLanes,
    SelectedLanes,
}

impl VolumeScopeMode {
    pub const ALL: [Self; 3] = [Self::SelectedHits, Self::AllLanes, Self::SelectedLanes];

    pub fn from_backend(raw: &str) -> Self {
        match raw {
            "all" => Self::AllLanes,
            "selected" => Self::SelectedLanes,
            _ => Self::SelectedHits,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SelectedHits => "Selected hits",
            Self::AllLanes => "All lanes",
            Self::SelectedLanes => "Selected lanes",
        }
    }

    pub fn hint(self, has_selected_lanes: bool) -> &'static str {
        match self {
            Self::SelectedHits => "Changes only the selected hits.",
            Self::AllLanes => "Changes all sounds at the selected times.",
            Self::SelectedLanes if has_selected_lanes => "Changes selected lanes at the selected times.",
            Self::SelectedLanes => "Select lanes to change their volume.",
        }
    }
}

/// State for the Selection's "Batch Volume & Scale" block.
pub struct ChangeVolumeState {
    pub mode: VolumeChangeMode,
    pub amount: i32,
}

impl Default for ChangeVolumeState {
    fn default() -> Self {
        Self { mode: VolumeChangeMode::Absolute, amount: VolumeChangeMode::Absolute.starting_amount() }
    }
}

/// Draft fields for the Slider body sounds form, re-seeded only when the difficulty or body changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SliderBodyDraft {
    pub set: Option<SampleSet>,
    pub whistle: bool,
    pub whistle_set: Option<SampleSet>,
    pub volume: i32,
}

impl SliderBodyDraft {
    pub fn from_selection(body: &SliderBodySelection) -> Self {
        Self {
            set: body.set.and_then(sample_set_from_str),
            whistle: body.whistle,
            whistle_set: sample_set_from_str(body.whistle_set),
            volume: body.volume,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct SliderKey {
    pub count: usize,
    pub start_bits: u64,
    pub range: (i32, i32),
}

/// Draft state kept across frames for the Selection Inspector.
#[derive(Default)]
pub struct SelectionState {
    pub(crate) start: Option<String>,
    pub(crate) start_key: Option<(Option<PathBuf>, u64)>,
    pub(crate) slider_draft: Option<i32>,
    pub(crate) slider_key: Option<SliderKey>,
    /// The Volume field's text while it is being typed, and the selection it belongs to.
    pub(crate) vol_text: Option<String>,
    pub(crate) vol_key: Option<SliderKey>,
    pub(crate) change_volume: ChangeVolumeState,
    pub(crate) slider_body_key: Option<(Option<PathBuf>, SliderBodySelection)>,
    pub(crate) slider_body: Option<SliderBodyDraft>,
}

/// Parses `"normal"`, `"soft"`, `"drum"` to `SampleSet` (returns `None` for `"auto"` or empty).
pub fn sample_set_from_str(name: &str) -> Option<SampleSet> {
    match name {
        "normal" => Some(SampleSet::Normal),
        "soft" => Some(SampleSet::Soft),
        "drum" => Some(SampleSet::Drum),
        _ => None,
    }
}

pub fn sample_set_label(set: Option<SampleSet>) -> &'static str {
    match set {
        Some(SampleSet::Normal) => "Normal",
        Some(SampleSet::Soft) => "Soft",
        Some(SampleSet::Drum) => "Drum",
        None => "Current sample",
    }
}

pub fn whistle_set_label(set: Option<SampleSet>) -> &'static str {
    match set {
        Some(SampleSet::Normal) => "Normal",
        Some(SampleSet::Soft) => "Soft",
        Some(SampleSet::Drum) => "Drum",
        None => "Auto",
    }
}

/// Tauri `parseClock`: reads an osu! editor timestamp (`01:45.263` or `01:45:263`) or plain milliseconds.
pub fn parse_clock(text: &str) -> Option<f64> {
    let value = text.trim();
    if value.is_empty() {
        return None;
    }
    let head = value.split(char::is_whitespace).next().unwrap_or("");
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let Some((minutes, rest)) = head.split_once(':') {
        let (seconds, mark, part) = match rest.find(['.', ':']) {
            Some(at) => (&rest[..at], Some(rest.as_bytes()[at]), Some(&rest[at + 1..])),
            None => (rest, None, None),
        };
        let ok_part = part.is_none_or(|m| digits(m) && m.len() <= 3);
        if !digits(minutes) || !digits(seconds) || seconds.len() > 2 || !ok_part {
            return None;
        }
        let minutes: f64 = minutes.parse().ok()?;
        let seconds: f64 = seconds.parse().ok()?;
        let millis = match (mark, part) {
            (Some(b'.'), Some(p)) => format!("{p:0<3}").parse::<f64>().ok()?,
            (Some(b':'), Some(p)) => p.parse::<f64>().ok()?,
            _ => 0.0,
        };
        let ms = minutes * 60_000.0 + seconds * 1_000.0 + millis;
        return ms.is_finite().then_some(ms);
    }
    let (whole, fraction) = value.split_once('.').map_or((value, None), |(w, f)| (w, Some(f)));
    if !digits(whole) || fraction.is_some_and(|f| !digits(f)) {
        return None;
    }
    value.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Tauri `moveStart`: returns `Some(ms)` only when `typed` parses and differs from the shown clock.
pub fn parse_move_start(typed: &str, current_start_ms: f64) -> Option<f64> {
    if typed.trim() == clock(current_start_ms) {
        return None;
    }
    parse_clock(typed)
}

/// The earliest selected hit's volume (header order breaks ties): what the Volume field shows.
pub fn earliest_selected_volume(lanes: &Lanes) -> Option<i32> {
    lanes.rows.iter()
        .flat_map(|row| row.hits_ms.iter().zip(&row.volumes).zip(&row.selected).filter(|(_, s)| **s).filter_map(|((t, v), _)| v.map(|v| (*t, v))))
        .fold(None, |best: Option<(f64, i32)>, (t, v)| if best.is_none_or(|(bt, _)| t < bt) { Some((t, v)) } else { best })
        .map(|(_, v)| v)
}

/// The Volume field (P2-04 S3): Enter shifts every selected hit by the change from the shown
/// (earliest) volume, Ctrl/Cmd+Enter sets them all to the typed value.
#[expect(clippy::too_many_arguments, reason = "one Inspector row's inputs")]
fn volume_entry(ui: &mut egui::Ui, app: &mut Application, lanes: &Lanes, scope_mode: VolumeScopeMode, state: &mut SelectionState, key: SliderKey, busy: bool, label: egui::Id) {
    let Some(shown) = earliest_selected_volume(lanes) else { return };
    if state.vol_key != Some(key) {
        state.vol_key = Some(key);
        state.vol_text = None;
    }
    let text = state.vol_text.get_or_insert_with(|| shown.to_string());
    let edit = ui.add_enabled(!busy, egui::TextEdit::singleline(text).desired_width(34.0).font(egui::TextStyle::Monospace))
        .labelled_by(label)
        .on_hover_text("Volume of the first selected hit.\nEnter: shift all · Ctrl+Enter: set all");
    let ctrl_enter = !busy && edit.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
    let enter = !busy && edit.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    if ctrl_enter {
        edit.surrender_focus();
    }
    if !(enter || ctrl_enter) {
        if edit.lost_focus() {
            state.vol_text = None;
        }
        return;
    }
    let typed = text.trim().parse::<i32>().ok().filter(|v| (0..=100).contains(v));
    state.vol_text = None;
    let Some(typed) = typed else { return };
    if scope_mode == VolumeScopeMode::SelectedLanes {
        apply_volume_scope(app, lanes, scope_mode);
    }
    match crate::inspector_entry::entry_edit(f64::from(shown), f64::from(typed), ctrl_enter) {
        crate::inspector_entry::EntryEdit::Shift(d) => app.selection_volume(d as i32, true),
        crate::inspector_entry::EntryEdit::Set(v) => app.selection_volume(v as i32, false),
        crate::inspector_entry::EntryEdit::Nothing => {}
    }
}

/// The volume range of the selected hits ("60–80%", or "80%" when they agree), from the lanes.
pub fn selected_volume_range(lanes: &Lanes) -> Option<(i32, i32)> {
    let volumes = lanes
        .rows
        .iter()
        .flat_map(|row| row.volumes.iter().zip(&row.selected).filter(|(_, s)| **s).filter_map(|(v, _)| *v));
    volumes.fold(None, |range, v| Some(range.map_or((v, v), |(lo, hi): (i32, i32)| (lo.min(v), hi.max(v)))))
}

/// The selected lanes' names ("Clap (Soft)", "Normal (Soft) +1"), as the Tauri summary shows them.
pub fn selected_sounds(lanes: &Lanes) -> String {
    let names: Vec<String> = lanes
        .rows
        .iter()
        .filter(|row| row.selected.iter().any(|s| *s))
        .map(|row| match row.set.split(" · ").next().unwrap_or(&row.set) {
            "" => row.name.clone(),
            set => format!("{} ({set})", row.name),
        })
        .collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first, rest @ ..] => format!("{first} +{}", rest.len()),
    }
}

fn selected_lane_identities(app: &Application, lanes: &Lanes) -> BTreeSet<SampleIdentity> {
    // Lanes picked on the headers (P2-04) win; otherwise the lanes holding selected hits.
    let picked = app.selected_lane_slots();
    if !picked.is_empty() {
        return picked;
    }
    let Some(doc) = app.document() else { return BTreeSet::new() };
    let hits = doc.composer.hitsounds();
    let rows = crate::timeline::volume_rows(lanes, app.active_lane());
    rows.into_iter()
        .filter_map(|row| doc.composer.lanes.get(row))
        .map(|lane| hits.lane_slot(lane).unwrap_or(lane).clone())
        .collect()
}

fn apply_volume_scope(app: &mut Application, lanes: &Lanes, mode: VolumeScopeMode) {
    let scope = match mode {
        VolumeScopeMode::SelectedHits => SelectionVolumeScope::SelectedHits,
        VolumeScopeMode::AllLanes => SelectionVolumeScope::AllLanes,
        VolumeScopeMode::SelectedLanes => SelectionVolumeScope::SelectedLanes(selected_lane_identities(app, lanes)),
    };
    if let Err(error) = app.set_selection_volume_scope(scope) {
        app.set_error(Some(error));
    }
}

fn commit_volume_slider(app: &mut Application, lanes: &Lanes, scope: VolumeScopeMode, lo: i32, hi: i32, target: i32) {
    if scope == VolumeScopeMode::SelectedLanes {
        apply_volume_scope(app, lanes, scope);
    }
    if lo != hi {
        let delta = target - volume_slider_value(lo, hi);
        if delta != 0 {
            app.selection_volume(delta, true);
        }
    } else {
        app.selection_volume(target, false);
    }
}

/// Renders the 3 Cubase collapsible Selection sub-sections.
#[expect(clippy::too_many_arguments, reason = "explicit borrowed selection inspector view state")]
pub fn show(
    ui: &mut egui::Ui,
    app: &mut Application,
    scene: &SceneSnapshot,
    lanes: &Lanes,
    state: &mut SelectionState,
    drums: bool,
    path: &Option<PathBuf>,
    mut dock: Option<&mut Dock>,
) {
    let p = theme::palette();
    let busy = app.is_busy() || app.is_stroke_open();
    let selection = scene.selection.as_ref().filter(|s| s.count > 0);
    let scope_mode = VolumeScopeMode::from_backend(app.selection_volume_scope_str());

    let core_title = match selection {
        Some(sel) if sel.count == 1 => "Selection · 1 hit".to_string(),
        Some(sel) => format!("Selection · {} hits", sel.count),
        None => "Selection".to_string(),
    };

    // 1. Core Selection section (open by default, dockable as Section::Selection).
    cubase_section(
        ui,
        SectionHeaderSpec {
            id: "selection-core",
            title: &core_title,
            a11y_label: None,
            icon: Some("Sliders"),
            default_open: true,
            dock: dock.is_some().then_some(Section::Selection),
        },
        dock.as_deref_mut(),
        |ui| {
            let Some(selection) = selection else {
                state.start = None;
                state.start_key = None;
                state.slider_draft = None;
                state.slider_key = None;
                state.slider_body_key = None;
                state.slider_body = None;
                ui.label(RichText::new("Nothing selected").size(12.0).color(p.secondary));
                return;
            };

            let sounds = selected_sounds(lanes);
            let meta = if sounds.is_empty() {
                format!("On object: {}", selection.object)
            } else {
                format!("{sounds} · {}", selection.object)
            };
            ui.add(egui::Label::new(RichText::new(&meta).size(11.5).color(p.secondary)).truncate())
                .on_hover_text(meta);

            // Start timestamp + Move.
            let start_key = (path.clone(), selection.start.to_bits());
            if state.start_key.as_ref() != Some(&start_key) {
                state.start_key = Some(start_key);
                state.start = Some(clock(selection.start));
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let start_lbl = ui.label(RichText::new("Start").size(12.0).color(p.secondary));
                let text = state.start.get_or_insert_with(|| clock(selection.start));
                let edit = ui
                    .add_enabled(!busy, egui::TextEdit::singleline(text).desired_width(88.0).font(egui::TextStyle::Monospace).hint_text("00:00.000"))
                    .labelled_by(start_lbl.id)
                    .on_hover_text("Start, as 01:45.263 or in milliseconds.\nEnter: shift all · Ctrl+Enter: set all");
                let enter = !busy && edit.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                let escape = edit.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                let move_clicked = button(ui, !busy, "Move").clicked();
                // A single-line field ends only on plain Enter, so Ctrl/Cmd+Enter is read here (P2-04).
                if !busy && edit.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) {
                    edit.surrender_focus();
                    if let (Some(ms), Some(doc_path)) = (parse_clock(text), path.clone())
                        && let crate::inspector_entry::EntryEdit::Set(at) = crate::inspector_entry::entry_edit(selection.start, ms, true)
                    {
                        app.apply_timeline_edit(&doc_path, TimelineEdit::SetSelectionStart(at));
                    }
                    state.start = Some(clock(selection.start));
                    state.start_key = None;
                } else if enter || move_clicked {
                    if let (Some(ms), Some(doc_path)) = (parse_move_start(text, selection.start), path.clone()) {
                        app.apply_timeline_edit(&doc_path, TimelineEdit::MoveSelectionStart(ms));
                    }
                    state.start = Some(clock(selection.start));
                    state.start_key = None;
                } else if escape {
                    state.start = Some(clock(selection.start));
                }
            });

            // Volume row: readout (+ MIDI velocity in Drums), inline Audition, −5 / +5, and gradient slider.
            if let Some((lo, hi)) = selected_volume_range(lanes) {
                let key = SliderKey { count: selection.count, start_bits: selection.start.to_bits(), range: (lo, hi) };
                if state.slider_key != Some(key) {
                    state.slider_key = Some(key);
                    state.slider_draft = None;
                }
                let slider_val = state.slider_draft.unwrap_or_else(|| volume_slider_value(lo, hi));
                let shown = format_volume_readout(lo, hi, state.slider_draft);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let vol_lbl = ui.label(RichText::new("Vol").size(12.0).color(p.secondary));
                    volume_entry(ui, app, lanes, scope_mode, state, key, busy, vol_lbl.id);
                    if drums {
                        let velocity = osu_volume_to_midi_velocity(slider_val);
                        ui.monospace(format!("{shown} · V{velocity}")).on_hover_text(format!("MIDI velocity {velocity} ({})", velocity_tier(velocity)));
                    } else {
                        ui.monospace(&shown);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        if compact_text_btn(ui, !busy, "+5", "Increase volume by 5%").clicked() {
                            if scope_mode == VolumeScopeMode::SelectedLanes {
                                apply_volume_scope(app, lanes, scope_mode);
                            }
                            app.selection_volume(5, true);
                        }
                        if compact_text_btn(ui, !busy, "−5", "Decrease volume by 5%").clicked() {
                            if scope_mode == VolumeScopeMode::SelectedLanes {
                                apply_volume_scope(app, lanes, scope_mode);
                            }
                            app.selection_volume(-5, true);
                        }
                        if compact_icon_btn(ui, !busy, "Play", "Audition selected hits").clicked() {
                            app.audition_selection();
                        }
                    });
                });
                let ev = volume_gradient_slider(ui, "sel-vol-gradient", !busy, slider_val, "Selection volume");
                if ev.dragging {
                    state.slider_draft = Some(ev.value);
                }
                if ev.committed {
                    state.slider_draft = None;
                    commit_volume_slider(app, lanes, scope_mode, lo, hi, ev.value);
                }
            }

            // Sample set pills (Soft / Normal / Drum) + Additions (W / F / C), wrapped safely inside 264 px.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                for (pill, set) in sample_set_pills(selection.sample_set, selection.has_custom_file)
                    .into_iter()
                    .zip([SampleSet::Soft, SampleSet::Normal, SampleSet::Drum])
                {
                    let text = if pill.mixed { format!("{}*", pill.label) } else { pill.label.to_string() };
                    let btn = ui
                        .add_enabled(!busy && !pill.disabled, egui::Button::selectable(pill.active, RichText::new(text).size(11.5)))
                        .on_hover_text(&pill.title)
                        .on_disabled_hover_text(&pill.title);
                    if btn.clicked() {
                        app.set_selection_sample_set(set);
                    }
                }
                if let Some(additions) = &selection.additions {
                    for (label, title, state_str, sound) in [
                        ("W", "Whistle", additions.whistle, Hitsound::Whistle),
                        ("F", "Finish", additions.finish, Hitsound::Finish),
                        ("C", "Clap", additions.clap, Hitsound::Clap),
                    ] {
                        let text = if state_str == "mixed" { format!("{label}*") } else { label.to_string() };
                        if ui
                            .add_enabled(!busy, egui::Button::selectable(state_str == "on", RichText::new(text).size(11.5)))
                            .on_hover_text(title)
                            .clicked()
                        {
                            app.toggle_selection_addition(sound);
                        }
                    }
                }
            });

            // Subtle divider + core selection actions: Quantize… | Repeat… | Dup | Delete.
            let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(sep, CornerRadius::ZERO, p.border);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                if button(ui, !busy, "Quantize…").clicked() {
                    app.command("quantizeDialog");
                }
                if button(ui, !busy, "Repeat…").clicked() {
                    app.command("repeat");
                }
                let dup_btn = button(ui, !busy, "Dup");
                dup_btn.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !busy, "Duplicate"));
                if dup_btn.on_hover_text("Duplicate selected hits (Ctrl+D)").clicked() {
                    app.command("duplicate");
                }
                if compact_icon_btn(ui, !busy, "Trash2", "Delete").clicked() {
                    app.command("delete");
                }
            });

            // Conditional Slider body sounds editor.
            if let Some(body) = selection.slider_body.as_ref() {
                let body_key = (path.clone(), body.clone());
                if state.slider_body_key.as_ref() != Some(&body_key) {
                    state.slider_body_key = Some(body_key);
                    state.slider_body = Some(SliderBodyDraft::from_selection(body));
                }
                if let Some(draft) = state.slider_body.as_mut() {
                    ui.add_space(2.0);
                    summary(ui, RichText::new("Slider body sounds").size(12.0).family(theme::semi_family()).color(p.secondary));
                    field_row(ui, "Slide & tick set", 28.0, |ui| {
                        ui.add_enabled_ui(!busy && body.set.is_some(), |ui| {
                            egui::ComboBox::from_id_salt("insp-body-set").width(96.0).selected_text(sample_set_label(draft.set)).show_ui(ui, |ui| {
                                for set in [SampleSet::Normal, SampleSet::Soft, SampleSet::Drum] {
                                    ui.selectable_value(&mut draft.set, Some(set), sample_set_label(Some(set)));
                                }
                            });
                        });
                    });
                    let mut whistle_clicked = false;
                    field_row(ui, "Whistle on slide", 28.0, |ui| {
                        ui.add_enabled_ui(!busy, |ui| {
                            whistle_clicked = crate::chrome::switch(ui, draft.whistle).clicked();
                        });
                    });
                    if whistle_clicked {
                        draft.whistle = !draft.whistle;
                    }
                    field_row(ui, "Whistle set", 28.0, |ui| {
                        ui.add_enabled_ui(!busy, |ui| {
                            egui::ComboBox::from_id_salt("insp-body-whistle-set").width(96.0).selected_text(whistle_set_label(draft.whistle_set)).show_ui(ui, |ui| {
                                for choice in [None, Some(SampleSet::Normal), Some(SampleSet::Soft), Some(SampleSet::Drum)] {
                                    ui.selectable_value(&mut draft.whistle_set, choice, whistle_set_label(choice));
                                }
                            });
                        });
                    });
                    field_row(ui, "Body volume", 28.0, |ui| {
                        ui.label(RichText::new("%").size(11.0));
                        ui.add_enabled(!busy, egui::DragValue::new(&mut draft.volume).range(5..=100));
                    });
                    if button(ui, !busy, "Apply body").clicked()
                        && let Err(error) = app.edit_slider_body(body.index, draft.set, Some(draft.whistle_set), draft.whistle, draft.volume)
                    {
                        app.set_error(Some(error));
                    }
                }
            } else {
                state.slider_body_key = None;
                state.slider_body = None;
            }
        },
    );

    // 2. Batch Volume & Scale: shown only when hits are selected or a range is marked (P2-02, owner
    //    decision 2026-12-03). Edit range… and Scale by volume… stay in the Edit menu either way.
    if selection.is_some() || scene.range.is_some() {
        cubase_section(
            ui,
            SectionHeaderSpec {
                id: "selection-batch-volume",
                title: "Batch Volume & Scale",
                a11y_label: None,
                icon: Some("Volume2"),
                default_open: false,
                dock: None,
            },
            None,
            |ui| {
                let has_sel = selection.is_some();
                let can_batch = !busy && has_sel;
                let mut mode = state.change_volume.mode;
                field_row(ui, "Change", 28.0, |ui| {
                    ui.add_enabled_ui(can_batch, |ui| {
                        egui::ComboBox::from_id_salt("insp-volume-mode").width(102.0).selected_text(mode.label()).show_ui(ui, |ui| {
                            ui.selectable_value(&mut mode, VolumeChangeMode::Absolute, VolumeChangeMode::Absolute.label());
                            ui.selectable_value(&mut mode, VolumeChangeMode::Scale, VolumeChangeMode::Scale.label());
                            ui.selectable_value(&mut mode, VolumeChangeMode::Relative, VolumeChangeMode::Relative.label());
                        });
                    });
                });
                if mode != state.change_volume.mode {
                    state.change_volume.mode = mode;
                    state.change_volume.amount = mode.starting_amount();
                }
                let amount_range = state.change_volume.mode.range();
                let mut amount = state.change_volume.amount;
                field_row(ui, state.change_volume.mode.amount_label(), 28.0, |ui| {
                    ui.label(RichText::new("%").size(11.0));
                    if ui.add_enabled(can_batch, egui::DragValue::new(&mut amount).range(amount_range)).changed() {
                        state.change_volume.amount = state.change_volume.mode.clamp_amount(amount);
                    }
                });
                let mut picked_scope = scope_mode;
                field_row(ui, "Applies to", 28.0, |ui| {
                    ui.add_enabled_ui(can_batch, |ui| {
                        egui::ComboBox::from_id_salt("insp-volume-scope").width(108.0).selected_text(picked_scope.label()).show_ui(ui, |ui| {
                            for choice in VolumeScopeMode::ALL {
                                ui.selectable_value(&mut picked_scope, choice, choice.label());
                            }
                        });
                    });
                });
                if picked_scope != scope_mode {
                    apply_volume_scope(app, lanes, picked_scope);
                }
                let active_scope = VolumeScopeMode::from_backend(app.selection_volume_scope_str());
                let has_selected_lanes = !selected_lane_identities(app, lanes).is_empty();
                if button(ui, can_batch, "Apply").clicked() {
                    if active_scope == VolumeScopeMode::SelectedLanes {
                        apply_volume_scope(app, lanes, active_scope);
                    }
                    let val = state.change_volume.mode.clamp_amount(state.change_volume.amount);
                    match state.change_volume.mode {
                        VolumeChangeMode::Absolute => app.selection_volume(val, false),
                        VolumeChangeMode::Relative => app.selection_volume(val, true),
                        VolumeChangeMode::Scale => app.scale_selection_volume(f64::from(val)),
                    }
                }
                ui.label(RichText::new(active_scope.hint(has_selected_lanes)).size(11.0).color(p.muted));

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    if button(ui, !busy && scene.range.is_some(), "Edit range…")
                        .on_disabled_hover_text("Mark a range with the Range tool first")
                        .clicked()
                    {
                        app.command("editRange");
                    }
                    if button(ui, !busy, "Scale by volume…").clicked() {
                        app.command("scaleByVolume");
                    }
                });
            },
        );
    }
    if let Some(dock_ref) = dock {
        dock_ref.extend_section_span(Section::Selection, ui.cursor().top());
    }
}

/// Formats the Selection `Vol` readout, reflecting live slider draft values while dragging.
fn format_volume_readout(lo: i32, hi: i32, draft: Option<i32>) -> String {
    match draft {
        Some(v) if lo == hi => format!("{v}%"),
        Some(v) => {
            let delta = v - volume_slider_value(lo, hi);
            let nlo = (lo + delta).clamp(5, 100);
            let nhi = (hi + delta).clamp(5, 100);
            if nlo == nhi { format!("{nlo}%") } else { format!("{nlo}–{nhi}%") }
        }
        None if lo == hi => format!("{lo}%"),
        None => format!("{lo}–{hi}%"),
    }
}

fn compact_text_btn(ui: &mut egui::Ui, enabled: bool, text: &str, tip: &str) -> egui::Response {
    let p = theme::palette();
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).size(11.5))
            .fill(p.control)
            .corner_radius(4)
            .min_size(vec2(26.0, 22.0)),
    )
    .on_hover_text(tip)
}

fn compact_icon_btn(ui: &mut egui::Ui, enabled: bool, icon_name: &str, label: &str) -> egui::Response {
    let p = theme::palette();
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), sense);
    let fill = if !enabled { p.chrome } else if resp.hovered() { p.hover } else { p.control };
    ui.painter().rect(rect, CornerRadius::same(4), fill, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    if let Some(tex) = crate::chrome::icon(ui.ctx(), icon_name) {
        let icon_r = Rect::from_center_size(rect.center(), vec2(12.0, 12.0));
        let tint = if !enabled { p.disabled } else if resp.hovered() { p.text } else { p.secondary };
        ui.painter().image(tex.id(), icon_r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), tint);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp.on_hover_text(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_change_mode_supports_absolute_scale_and_relative() {
        assert_eq!(VolumeChangeMode::Absolute.label(), "Set all");
        assert_eq!(VolumeChangeMode::Absolute.starting_amount(), 100);
        assert_eq!(VolumeChangeMode::Absolute.amount_label(), "Set to");
        assert_eq!(VolumeChangeMode::Absolute.clamp_amount(150), 100);

        assert_eq!(VolumeChangeMode::Scale.label(), "Scale %");
        assert_eq!(VolumeChangeMode::Scale.starting_amount(), 100);
        assert_eq!(VolumeChangeMode::Scale.amount_label(), "Scale by");
        assert_eq!(VolumeChangeMode::Scale.clamp_amount(-10), 0);
        assert_eq!(VolumeChangeMode::Scale.clamp_amount(500), 400);

        assert_eq!(VolumeChangeMode::Relative.label(), "Relative");
        assert_eq!(VolumeChangeMode::Relative.starting_amount(), 0);
        assert_eq!(VolumeChangeMode::Relative.amount_label(), "Change by");
        assert_eq!(VolumeChangeMode::Relative.clamp_amount(-150), -100);
        assert_eq!(VolumeChangeMode::Relative.clamp_amount(120), 100);
    }

    #[test]
    fn volume_readout_previews_live_slider_draft_for_uniform_and_mixed_ranges() {
        assert_eq!(format_volume_readout(80, 80, None), "80%");
        assert_eq!(format_volume_readout(80, 80, Some(45)), "45%");
        assert_eq!(format_volume_readout(60, 80, None), "60–80%");
        // Midpoint of 60..=80 is 70; dragging draft to 90 shifts by +20 -> 80..=100.
        assert_eq!(format_volume_readout(60, 80, Some(90)), "80–100%");
        // Dragging all the way to 100 clamps both ends to 5..=100.
        assert_eq!(format_volume_readout(60, 80, Some(100)), "90–100%");
    }
}
