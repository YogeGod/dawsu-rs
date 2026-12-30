//! Decluttered Selection Inspector split into 2 Cubase collapsible sub-sections (Wave 2, `W2-Q3`):
//! 1. **`Selection · N hits`** (`id: "selection-core"`, open by default) — core hit metadata,
//!    Start + Move, Volume + inline Audition + `−5`/`+5` + osu! volume slider, Soft/Normal/Drum
//!    and W/F/C pills, action row (`Quantize… | Repeat… | Dup | Delete`), and conditional Slider
//!    body sounds editor (`"Apply body"`).
//! 2. **`Batch Volume & Scale`** (`id: "selection-batch-volume"`, collapsed by default) — shown
//!    only when hits are selected or a range is marked (P2-02); supports `Set all`, `Scale %` (`TimelineEdit::Scale`), and `Relative`.

use crate::controls::{Choice, Pick};
use crate::dock::{Dock, Section};
use crate::inspector::{button, field_row, osu_volume_to_midi_velocity, sample_set_pills, summary, velocity_tier, volume_slider_value};
use crate::inspector_chrome::{SectionHeaderSpec, cubase_section, hit_volume_slider};
use crate::theme;
use crate::timeline::Lanes;
use crate::transport::clock;
use dawsu_application::{Application, SelectionVolumeScope, TimelineEdit, view::SceneSnapshot};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet};
use eframe::egui::{self, CornerRadius, RichText, Sense, Stroke, vec2};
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct SliderKey {
    pub count: usize,
    pub start_bits: u64,
    /// Which selection it is: other hits can have the same count, start and volumes.
    pub selection: (u64, u64),
    pub scope: VolumeScopeMode,
    pub range: (i32, i32),
    pub first: i32,
}

/// Draft state kept across frames for the Selection Inspector.
#[derive(Default)]
pub struct SelectionState {
    pub(crate) performance: crate::fill_accents::Panel,
    pub(crate) start: Option<String>,
    pub(crate) start_key: Option<(Option<PathBuf>, u64, (u64, u64))>,
    pub(crate) slider_draft: Option<i32>,
    pub(crate) slider_key: Option<SliderKey>,
    /// The Volume field's text while it is being typed, and the selection it belongs to.
    pub(crate) vol_text: Option<String>,
    pub(crate) vol_key: Option<SliderKey>,
    pub(crate) change_volume: ChangeVolumeState,
    pub(crate) slider_body_vol_draft: Option<(usize, i32)>,
    pub(crate) slider_multi_vol_draft: Option<i32>,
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
    lanes
        .rows
        .iter()
        .flat_map(|row| row.hits_ms.iter().zip(&row.volumes).zip(&row.selected).filter(|(_, s)| **s).filter_map(|((t, v), _)| v.map(|v| (*t, v))))
        .fold(None, |best: Option<(f64, i32)>, (t, v)| if best.is_none_or(|(bt, _)| t < bt) { Some((t, v)) } else { best })
        .map(|(_, v)| v)
}

/// The Volume field (P2-04 S3): Enter shifts every selected hit by the change from the shown
/// (earliest) volume, Ctrl/Cmd+Enter sets them all to the typed value.
#[expect(clippy::too_many_arguments, reason = "one Inspector row's inputs")]
fn volume_entry(
    ui: &mut egui::Ui,
    app: &mut Application,
    lanes: &Lanes,
    scope_mode: VolumeScopeMode,
    state: &mut SelectionState,
    key: SliderKey,
    busy: bool,
    label: egui::Id,
) {
    let shown = earliest_selected_volume(lanes).unwrap_or(key.first);
    if state.vol_key != Some(key) {
        state.vol_key = Some(key);
        state.vol_text = None;
    }
    let text = state.vol_text.get_or_insert_with(|| shown.to_string());
    let edit = crate::controls::add_enabled(ui, !busy, egui::TextEdit::singleline(text).desired_width(34.0).font(egui::TextStyle::Monospace))
        .labelled_by(label)
        .on_hover_text(if scope_mode == VolumeScopeMode::SelectedHits {
            "Volume of the first selected hit.\nEnter shifts the selected hits. Ctrl+Enter sets them all."
        } else {
            "The first selected hit sets the starting value.\nEnter shifts the chosen lanes. Ctrl+Enter sets their volume at the selected times."
        });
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
#[cfg(test)]
pub fn selected_volume_range(lanes: &Lanes) -> Option<(i32, i32)> {
    let volumes = lanes.rows.iter().flat_map(|row| row.volumes.iter().zip(&row.selected).filter(|(_, s)| **s).filter_map(|(v, _)| *v));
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
    rows.into_iter().filter_map(|row| doc.composer.lanes.get(row)).map(|lane| hits.lane_slot(lane).unwrap_or(lane).clone()).collect()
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

/// Batch Volume's choice also governs the Inspector when that section is closed.
fn scope_notice(ui: &mut egui::Ui, app: &Application, lanes: &Lanes, mode: VolumeScopeMode, busy: bool) -> bool {
    let id = ui.make_persistent_id("volume-scope-notice");
    let key = app.view_state_token().without_transport();
    let cached = ui.data(|d| d.get_temp::<(dawsu_application::ViewStateToken, String)>(id));
    let label = cached.filter(|(k, _)| *k == key).map(|(_, label)| label).unwrap_or_else(|| {
        let label = if mode == VolumeScopeMode::AllLanes {
            "Volume on all lanes".to_owned()
        } else {
            match app.selected_lanes().as_slice() {
                [] => "Volume on lanes with selected hits".to_owned(),
                [lane] => {
                    let index = app.document().and_then(|d| d.composer.lanes.iter().position(|l| l == lane));
                    let shown = lanes.rows.iter().find(|row| row.members.len() == 1 && Some(row.scene_row) == index);
                    shown.map_or_else(|| "Volume on one selected lane".to_owned(), |row| format!("Volume on {}", row.name))
                }
                picked => format!("Volume on {} selected lanes", picked.len()),
            }
        };
        ui.data_mut(|d| d.insert_temp(id, (key, label.clone())));
        label
    });
    ui.add(egui::Label::new(RichText::new(&label).size(11.5).color(theme::palette().warning)).truncate())
        .on_hover_text(format!("{label} at the selected times. This also applies to Batch Volume."));
    crate::controls::add_enabled(ui, !busy, egui::Button::new("Use selected hits").small()).clicked()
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
    selected_slider_bodies: &[usize],
    drums: bool,
    path: &Option<PathBuf>,
    mut dock: Option<&mut Dock>,
) {
    let p = theme::palette();
    let busy = app.is_busy() || app.is_stroke_open();
    let selection = scene.selection.as_ref().filter(|s| s.count > 0);
    let mut scope_mode = VolumeScopeMode::from_backend(app.selection_volume_scope_str());

    let core_title = match (selection, selected_slider_bodies.len()) {
        (Some(sel), _) if sel.count == 1 => "Selection · 1 hit".to_string(),
        (Some(sel), _) => format!("Selection · {} hits", sel.count),
        (None, 0) => "Selection".to_string(),
        (None, 1) => "Selection · 1 slider".to_string(),
        (None, n) => format!("Selection · {n} sliders"),
    };

    let count_title = selection.map(|s| if s.count == 1 { "1 hit selected".to_owned() } else { format!("{} hits selected", s.count) });
    // Keep Batch Volume reachable above the fold on short windows.
    let mut deferred_actions = None;
    // 1. Core Selection section (open by default, dockable as Section::Selection).
    cubase_section(
        ui,
        SectionHeaderSpec {
            id: "selection-core",
            title: count_title.as_deref().unwrap_or(&core_title),
            a11y_label: selection.map(|_| core_title.as_str()),
            icon: None,
            default_open: true,
            dock: dock.is_some().then_some(Section::Selection),
        },
        dock.as_deref_mut(),
        |ui| {
            let Some(selection) = selection else {
                crate::hit_tail::rules_button(ui, app, busy);
                state.start = None;
                state.start_key = None;
                state.slider_draft = None;
                state.slider_key = None;
                if selected_slider_bodies.is_empty() {
                    state.slider_body_vol_draft = None;
                    state.slider_multi_vol_draft = None;
                    ui.label(RichText::new("Nothing selected").size(12.0).color(p.secondary));
                } else {
                    show_slider_body_section(ui, app, None, selected_slider_bodies, state, busy);
                }
                return;
            };

            // On short windows leave room for both action rows above the first fold.
            let short = ui.ctx().content_rect().height() < 740.;
            // The dock and narrow overlay both use the compact controls, even when a scrollbar appears.
            let slim = !short
                && (ui.available_width() < 180. || (ui.ctx().content_rect().width() < crate::panel_sizes::MIN_DOCK_WIDTH && ui.available_width() < 216.));
            let spacious = crate::inspector_chrome::roomy(ui);
            if short {
                ui.spacing_mut().item_spacing.y = 1.;
            } else if spacious {
                ui.spacing_mut().item_spacing.y = 9.;
            }
            let sounds = selected_sounds(lanes);
            let meta = if sounds.is_empty() { format!("On object: {}", selection.object) } else { format!("{sounds} · {}", selection.object) };
            let title = if sounds.is_empty() { &meta } else { sounds.strip_suffix(" (Normal)").unwrap_or(&sounds) };
            ui.add(egui::Label::new(RichText::new(title).font(theme::semibold(16.)).color(p.text)).truncate()).on_hover_text(meta);

            if !short {
                ui.add_space(if spacious { 17. } else { 12. });
            }
            // Start timestamp + Move.
            let start_key = (path.clone(), selection.start.to_bits(), selection.id);
            if state.start_key.as_ref() != Some(&start_key) {
                state.start_key = Some(start_key);
                state.start = Some(clock(selection.start));
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let start_lbl = ui.label(RichText::new("Start").size(12.0).color(p.secondary));
                let text = state.start.get_or_insert_with(|| clock(selection.start));
                let field_width = (ui.available_width() - if slim { 10. } else { 64. }).clamp(88., 156.);
                let edit = crate::controls::add_enabled(
                    ui,
                    !busy,
                    egui::TextEdit::singleline(text).desired_width(field_width).font(egui::TextStyle::Monospace).hint_text("00:00.000"),
                )
                .labelled_by(start_lbl.id)
                .on_hover_text("Start, as 01:45.263 or in milliseconds.\nEnter: shift all · Ctrl+Enter: set all");
                let enter = !busy && edit.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                let escape = edit.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                let move_clicked = !slim && button(ui, !busy, "Move").clicked();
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

            if scope_mode != VolumeScopeMode::SelectedHits && scope_notice(ui, app, lanes, scope_mode, busy) {
                scope_mode = VolumeScopeMode::SelectedHits;
                apply_volume_scope(app, lanes, scope_mode);
            }
            let volume_controls = |ui: &mut egui::Ui, app: &mut Application, state: &mut SelectionState, key: SliderKey, label: egui::Id| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    if state.slider_draft.is_some() {
                        ui.monospace(format_volume_readout(key.range.0, key.range.1, state.slider_draft));
                    } else {
                        ui.monospace("%");
                        volume_entry(ui, app, lanes, scope_mode, state, key, busy, label);
                    }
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
            };
            // Volume row: readout (+ MIDI velocity in Drums), inline Audition, −5 / +5, and volume slider.
            let (lo, hi) = selection.volumes;
            let key = SliderKey {
                count: selection.count,
                start_bits: selection.start.to_bits(),
                selection: selection.id,
                scope: scope_mode,
                range: (lo, hi),
                first: selection.first_volume,
            };
            if state.slider_key != Some(key) {
                state.slider_key = Some(key);
                state.slider_draft = None;
            }
            let slider_val = state.slider_draft.unwrap_or_else(|| volume_slider_value(lo, hi));
            let shown = format_volume_readout(lo, hi, state.slider_draft);
            let inline = spacious && !slim && !drums && ui.available_width() >= 208.;
            let label = ui
                .horizontal(|ui| {
                    let title = RichText::new("Hit volume").size(12.0).color(p.secondary);
                    let label = if inline { ui.add_sized(vec2(60., 24.), egui::Label::new(title).halign(egui::Align::Min)) } else { ui.label(title) };
                    if inline {
                        volume_controls(ui, app, state, key, label.id);
                    } else {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if drums {
                                let velocity = osu_volume_to_midi_velocity(slider_val);
                                ui.monospace(format!("{shown} · V{velocity}")).on_hover_text(format!("MIDI velocity {velocity} ({})", velocity_tier(velocity)));
                            } else {
                                ui.label(RichText::new(&shown).font(egui::FontId::monospace(12.)).color(p.text));
                            }
                        });
                    }
                    label.id
                })
                .inner;
            if inline && lo != hi {
                ui.monospace(shown);
            } else if !inline && !slim {
                ui.horizontal(|ui| volume_controls(ui, app, state, key, label));
            }
            let ev = hit_volume_slider(ui, "sel-vol-gradient", !busy, slider_val, "Selection volume");
            if ev.dragging {
                state.slider_draft = Some(ev.value);
            }
            if ev.committed {
                state.slider_draft = None;
                commit_volume_slider(app, lanes, scope_mode, lo, hi, ev.value);
            }

            // Separate, aligned rows for the sample set and the three additions.
            let slot = vec2((ui.available_width() - 6.) / 3., if short { 20. } else { 30. });
            let pills = sample_set_pills(selection.sample_set, selection.has_custom_file);
            let names: Vec<String> = pills.iter().map(|pill| if pill.mixed { format!("{}*", pill.label) } else { pill.label.to_string() }).collect();
            let sets: Vec<_> = pills
                .iter()
                .zip(&names)
                .zip([SampleSet::Soft, SampleSet::Normal, SampleSet::Drum])
                .map(|((pill, name), set)| Choice::new(set, name, pill.active).tip(&pill.title).enabled(!busy && !pill.disabled))
                .collect();
            if let Some(set) = Pick::SMALL.width(ui.available_width()).height(if short { 16. } else { 22. }).show(ui, &sets) {
                app.set_selection_sample_set(set);
            }
            if let Some(additions) = &selection.additions {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.;
                    for (label, title, state_str, sound) in [
                        ("W", "Whistle", additions.whistle, Hitsound::Whistle),
                        ("F", "Finish", additions.finish, Hitsound::Finish),
                        ("C", "Clap", additions.clap, Hitsound::Clap),
                    ] {
                        let text = if state_str == "mixed" { format!("{label}*") } else { label.to_string() };
                        let on = state_str == "on";
                        let ink = if on { p.hit_selection_text(p.selected) } else { p.secondary };
                        let mut button = egui::Button::selectable(on, RichText::new(text).size(11.5).color(ink)).min_size(slot);
                        button = match (on, busy) {
                            (true, _) => button.fill(p.control.lerp_to_gamma(ink, 0.12)),
                            (false, false) => button.fill(p.control),
                            (false, true) => button.frame_when_inactive(true),
                        };
                        if crate::controls::add_enabled(ui, !busy, button).on_hover_text(title).clicked() {
                            app.toggle_selection_addition(sound);
                        }
                    }
                });
            }

            if let Some(playback) = selection.playback_summary.as_ref() {
                crate::inspector_playback_summary::show_playback_summary(ui, playback);
            }
            if selection.rendered {
                ui.label(RichText::new("100% plays the saved mix as it is. Edit individual sounds in the source difficulty.").size(10.5).color(p.secondary))
                    .on_hover_text(crate::timeline_info_line::RENDERED_TIP);
            }

            // Subtle divider + core selection actions: Quantize… | Repeat… | Dup | Delete.
            let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(sep, CornerRadius::ZERO, p.border);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = if short { vec2(3., 2.) } else { vec2(4., 4.) };
                if button(ui, !busy, "Quantize…").clicked() {
                    app.command("quantizeDialog");
                }
                if button(ui, !busy, "Repeat…").clicked() {
                    app.command("repeat");
                }
                if slim {
                    let more = button(ui, !busy, "…");
                    more.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !busy, "More selection actions"));
                    egui::Popup::menu(&more.on_hover_text("Volume, audition, duplicate or delete"))
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            ui.set_width(178.);
                            if let Some(key) = state.slider_key {
                                let label = ui.label("Hit volume").id;
                                ui.horizontal(|ui| volume_controls(ui, app, state, key, label));
                            }
                            ui.horizontal(|ui| selection_commands(ui, app, busy));
                        });
                } else {
                    selection_commands(ui, app, busy);
                }
            });

            if short {
                deferred_actions = Some(selection.count == 1);
            } else {
                state.performance.actions(ui, app, busy, drums, selection.count == 1);
            }

            // Conditional Slider body sounds editor (single or multi-slider group controls).
            show_slider_body_section(ui, app, selection.slider_body, selected_slider_bodies, state, busy);
        },
    );

    // 2. Batch Volume & Scale. Edit range… and Scale by volume… stay in the Edit menu when it is hidden.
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
                    crate::controls::enabled_ui(ui, can_batch, |ui| {
                        let w = ui.available_width().clamp(64.0, 102.0);
                        crate::controls::combo("insp-volume-mode").width(w).selected_text(mode.label()).show_ui(ui, |ui| {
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
                    if crate::controls::add_enabled(ui, can_batch, egui::DragValue::new(&mut amount).range(amount_range)).changed() {
                        state.change_volume.amount = state.change_volume.mode.clamp_amount(amount);
                    }
                });
                let mut picked_scope = scope_mode;
                field_row(ui, "Applies to", 28.0, |ui| {
                    crate::controls::enabled_ui(ui, can_batch, |ui| {
                        let w = ui.available_width().clamp(64.0, 108.0);
                        crate::controls::combo("insp-volume-scope").width(w).selected_text(picked_scope.label()).show_ui(ui, |ui| {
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
                if scene.range.is_none() {
                    ui.label(RichText::new("To edit a range, mark it with the Range tool first.").size(11.0).color(p.secondary));
                }

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    if button(ui, !busy && scene.range.is_some(), "Edit range…").on_disabled_hover_text("Mark a range with the Range tool first").clicked() {
                        app.command("editRange");
                    }
                    if button(ui, !busy, "Scale by volume…").clicked() {
                        app.command("scaleByVolume");
                    }
                });
            },
        );
    }
    if let Some(single) = deferred_actions {
        state.performance.actions(ui, app, busy, drums, single);
    }
    if let Some(dock_ref) = dock {
        dock_ref.extend_section_span(Section::Selection, ui.cursor().top());
    }
}

/// Renders single- or multi-slider body sound controls inside the Selection section.
fn show_slider_body_section(
    ui: &mut egui::Ui,
    app: &mut Application,
    selection_body: Option<usize>,
    selected_slider_bodies: &[usize],
    state: &mut SelectionState,
    busy: bool,
) {
    let p = theme::palette();
    if selected_slider_bodies.len() > 1 {
        state.slider_body_vol_draft = None;
        ui.add_space(2.0);
        summary(
            ui,
            RichText::new(format!("Slider body sounds ({} sliders)", selected_slider_bodies.len())).size(12.0).family(theme::semi_family()).color(p.secondary),
        );
        crate::slider_popover::show_multi_controls(ui, app, selected_slider_bodies, &mut state.slider_multi_vol_draft, busy);
    } else if let Some(idx) = selected_slider_bodies.first().copied().or(selection_body)
        && let Some(info) = app.slider_body_info(idx)
    {
        state.slider_multi_vol_draft = None;
        ui.add_space(2.0);
        summary(ui, RichText::new("Slider body sounds").size(12.0).family(theme::semi_family()).color(p.secondary));
        crate::slider_popover::show_controls(ui, app, &info, &mut state.slider_body_vol_draft, busy);
    } else {
        state.slider_body_vol_draft = None;
        state.slider_multi_vol_draft = None;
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
    crate::controls::add_enabled(
        ui,
        enabled,
        egui::Button::new(RichText::new(text).size(11.5)).corner_radius(crate::theme::RADIUS_SMALL).min_size(vec2(26.0, 22.0)),
    )
    .on_hover_text(tip)
}

fn selection_commands(ui: &mut egui::Ui, app: &mut Application, busy: bool) {
    let dup_btn = if egui::containers::menu::is_in_menu(ui) { button(ui, !busy, "Duplicate") } else { compact_icon_btn(ui, !busy, "Duplicate", "Duplicate") };
    if dup_btn.on_hover_text("Duplicate selected hits (Ctrl+D)").clicked() {
        app.command("duplicate");
    }
    if compact_icon_btn(ui, !busy, "Trash2", "Delete").clicked() {
        app.command("delete");
    }
}

fn compact_icon_btn(ui: &mut egui::Ui, enabled: bool, icon_name: &str, label: &str) -> egui::Response {
    let p = theme::palette();
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), sense);
    let fill = if !enabled {
        egui::Color32::TRANSPARENT
    } else if resp.hovered() {
        p.hover
    } else {
        p.control
    };
    ui.painter().rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let tint = if !enabled {
        p.disabled
    } else if resp.hovered() {
        p.text
    } else {
        p.secondary
    };
    crate::chrome::draw(ui, icon_name, rect.center(), 14., tint);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp.on_hover_text(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_change_mode_supports_absolute_scale_and_relative() {
        assert_eq!(VolumeChangeMode::Absolute.starting_amount(), 100);
        assert_eq!(VolumeChangeMode::Absolute.clamp_amount(150), 100);

        assert_eq!(VolumeChangeMode::Scale.starting_amount(), 100);
        assert_eq!(VolumeChangeMode::Scale.clamp_amount(-10), 0);
        assert_eq!(VolumeChangeMode::Scale.clamp_amount(500), 400);

        assert_eq!(VolumeChangeMode::Relative.starting_amount(), 0);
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
