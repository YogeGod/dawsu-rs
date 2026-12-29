//! Compact Cubase-style Top Info Line above the timeline (`Time | Lane | Hit volume | Set | Sample`).
//!
//! Renders a single 24 px strip whenever 1+ hits are selected in Hitsounds/Drums mode so mappers
//! can read and tweak hit volume without opening or scrolling the Left Inspector. It is about the
//! selected hits, never about another sound at the same time; without a selection, about the active
//! lane.

use crate::inspector_selection::VolumeScopeMode;
use crate::lanes::lane_sound;
use dawsu_application::Application;
use dawsu_application::presentation::original_name_unknown;
use dawsu_application::selection::SelectionSummary;
use dawsu_application::view::{SceneLane, SceneSnapshot};
use eframe::egui::{self, RichText, Stroke};
use std::cell::Cell;

/// What the volume of a hit means when dawsu! made its file.
pub(crate) const RENDERED_TIP: &str = "dawsu! made this file during Save or Export. It can hold several sounds, each with its own volume.\n100% plays the file at its saved level. To adjust the individual sounds, return to the source difficulty.";

fn format_clock(ms: f64) -> String {
    let clamped = ms.max(0.0).round() as u64;
    let mins = clamped / 60_000;
    let secs = (clamped % 60_000) / 1_000;
    let frac = clamped % 1_000;
    format!("{mins:02}:{secs:02}.{frac:03}")
}

/// Renders the compact Info Line strip at a constant height so selecting/deselecting hits never
/// shifts the timeline vertically under the pointer.
pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, drums_mode: bool) {
    let Some(scene) = scene else { return };
    let sel = scene.selection.as_ref().filter(|s| s.count > 0);
    let p = crate::theme::palette();
    let busy = app.is_busy() || app.is_stroke_open();

    let active = [app.active_lane()];
    let rows = sel.map_or(&active[..], |s| &s.rows[..]);
    let shown = Shown::of(scene, rows, drums_mode);

    egui::Frame::new().fill(p.chrome).stroke(Stroke::new(1.0, p.border)).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
        ui.set_min_height(20.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(RichText::new("Time").size(10.5).color(p.muted));
            let time_text = match sel {
                Some(s) if s.count == 1 => format_clock(s.start),
                Some(s) => format!("{} ({} hits)", format_clock(s.start), s.count),
                None => "—".to_owned(),
            };
            ui.label(RichText::new(time_text).size(11.0).monospace().color(if sel.is_some() { p.text } else { p.muted }));
            ui.separator();

            ui.label(RichText::new("Lane").size(10.5).color(p.muted));
            ui.label(RichText::new(&shown.lane).size(11.0).strong().color(p.text));
            ui.separator();

            // Painted: the field itself has this name for a screen reader.
            let file = sel.is_some_and(|s| s.rendered && s.rows.len() == 1);
            let label = if file { "File playback" } else { "Hit volume" };
            let title = ui.painter().layout_no_wrap(label.into(), egui::FontId::proportional(10.5), p.muted);
            let (at, _) = ui.allocate_exact_size(title.size(), egui::Sense::hover());
            ui.painter().galley(at.min, title, p.muted);
            match sel {
                Some(sel) => volume_field(ui, app, sel, busy, label),
                None => {
                    ui.label(RichText::new("—").size(11.0).color(p.muted));
                }
            }
            if file {
                ui.label(RichText::new("Source volumes are already mixed in").size(10.5).color(p.secondary)).on_hover_text(RENDERED_TIP);
            }
            ui.separator();

            ui.label(RichText::new("Set").size(10.5).color(p.muted));
            ui.label(RichText::new(&shown.set).size(11.0).color(p.secondary));
            ui.separator();

            ui.label(RichText::new("Sample").size(10.5).color(p.muted));
            let sample = ui.add(egui::Label::new(RichText::new(&shown.sample).size(11.0).monospace().color(p.secondary)).truncate());
            if !shown.tip.is_empty() {
                sample.on_hover_text(&shown.tip);
            }
        });
    });
}

/// The volume of the selected hits. A drag or Enter gives them all one volume, in one Undo step;
/// anything else drops what was typed.
fn volume_field(ui: &mut egui::Ui, app: &mut Application, sel: &SelectionSummary, busy: bool, label: &'static str) {
    let (lo, hi) = sel.volumes;
    // Another selection gets another field, so nothing typed for the old one reaches it.
    ui.push_id(("info-line-volume", sel.id), |ui| {
        let draft_id = ui.make_persistent_id("draft");
        let draft = ui.data(|d| d.get_temp::<i32>(draft_id));
        let mut volume = draft.unwrap_or(sel.first_volume);
        let valid = Cell::new(false);
        let field = egui::DragValue::new(&mut volume)
            .range(0..=100)
            .speed(0.5)
            // Parse the final text only. Clearing a digit must not keep that digit as a draft.
            .update_while_editing(false)
            .custom_formatter(|value, _| if draft.is_none() && lo != hi { "Mixed".into() } else { format!("{value:.0}%") })
            .custom_parser(|text| {
                let text = text.trim();
                let value = text.strip_suffix('%').unwrap_or(text).trim_end().parse::<f64>().ok().filter(|v| v.is_finite());
                valid.set(value.is_some());
                value
            });
        let field = crate::controls::add_enabled(ui, !busy, field).on_hover_text(volume_tip(app, sel));
        ui.ctx().accesskit_node_builder(field.id, |node| node.set_label(label));
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let changed = draft.is_some() || field.changed();
        if (entered && valid.get()) || (field.drag_stopped() && changed) {
            app.set_selected_hits_volume(volume);
        }
        if changed && field.dragged() {
            ui.data_mut(|d| d.insert_temp(draft_id, volume));
        } else if draft.is_some() {
            ui.data_mut(|d| d.remove::<i32>(draft_id));
        }
    });
    if sel.shares_volume {
        ui.label(RichText::new("+ other skin sounds").size(10.5).color(crate::theme::palette().secondary))
            .on_hover_text("osu!'s own sounds at one time share one volume here, so the ones you did not select change too.");
    }
}

fn volume_tip(app: &Application, sel: &SelectionSummary) -> String {
    let mut tip = match (sel.count, sel.volumes) {
        (1, _) => "Volume of the selected hit.".to_owned(),
        (n, (lo, hi)) if lo == hi => format!("Volume of the {n} selected hits."),
        (n, (lo, hi)) => format!("The {n} selected hits have volumes from {lo}% to {hi}%."),
    };
    tip.push_str("\nEnter gives every selected hit this volume.");
    let scope = VolumeScopeMode::from_backend(app.selection_volume_scope_str());
    if scope != VolumeScopeMode::SelectedHits {
        tip.push_str(&format!("\nThe Inspector is set to {}. This field changes only the selected hits.", scope.label()));
    }
    if sel.rendered {
        tip.push_str(&format!("\n\n{RENDERED_TIP}"));
    }
    tip
}

/// What the strip says about the lanes of some scene rows.
#[derive(Debug, PartialEq)]
struct Shown {
    lane: String,
    set: String,
    sample: String,
    tip: String,
}

impl Shown {
    fn of(scene: &SceneSnapshot, rows: &[usize], drums: bool) -> Self {
        let lanes: Vec<(usize, &SceneLane)> = rows.iter().filter_map(|&row| Some((row, scene.lanes.get(row)?))).collect();
        let distinct = |texts: Vec<String>| {
            let mut kept: Vec<String> = Vec::new();
            for text in texts {
                if !kept.contains(&text) {
                    kept.push(text);
                }
            }
            kept
        };
        let titles = distinct(lanes.iter().map(|&(row, lane)| lane_title(scene, row, lane, drums)).collect());
        let sets = distinct(lanes.iter().map(|(_, lane)| set_of(lane)).collect());
        let samples = distinct(lanes.iter().map(|(_, lane)| sample_text(lane)).collect());
        let one = |texts: &[String], several: String| match texts {
            [] => "—".to_owned(),
            [one] => one.clone(),
            _ => several,
        };
        Self {
            lane: one(&titles, format!("{} +{}", titles.first().map_or("", String::as_str), titles.len().saturating_sub(1))),
            set: one(&sets, "Mixed".into()),
            sample: one(&samples, format!("{} samples", samples.len())),
            tip: match (&lanes[..], &samples[..]) {
                ([(_, lane)], _) => sample_tip(lane),
                (_, [_, _, ..]) => samples.join("\n"),
                _ => String::new(),
            },
        }
    }
}

/// The row's name as its header shows it: its drum in Drums mode, else the mapper's own name, else
/// its sound.
fn lane_title(scene: &SceneSnapshot, row: usize, lane: &SceneLane, drums: bool) -> String {
    let drum = || scene.drum_rows.iter().flatten().find(|r| r.row == Some(row) || r.rows.contains(&row)).and_then(|r| r.name.clone());
    let own = || scene.lane_layout.as_ref()?.lane_name(&lane.colour_key).map(str::to_owned);
    drums.then(drum).flatten().or_else(own).unwrap_or_else(|| lane_sound(&lane.name, lane.group, lane.index, lane.family.as_deref()).name)
}

fn set_of(lane: &SceneLane) -> String {
    let set = lane_sound(&lane.name, lane.group, lane.index, lane.family.as_deref()).set;
    set.trim_end_matches(" · skin").to_owned()
}

fn sample_text(lane: &SceneLane) -> String {
    match lane.sample.as_deref() {
        Some(file) if original_name_unknown(file) => format!("{file} · original name unknown"),
        Some(file) if lane.rendered => format!("{file} · made by dawsu!"),
        Some(file) => file.to_owned(),
        // The sound itself, so a drum called "Snare" that plays osu!'s normal sound says so.
        None => format!("Skin · {}", lane_sound(&lane.name, lane.group, None, lane.family.as_deref()).name),
    }
}

fn sample_tip(lane: &SceneLane) -> String {
    match lane.sample.as_deref() {
        Some(file) if original_name_unknown(file) => {
            format!("{file}\ndawsu! gave this file its name. The name of the sample it was made from was not kept.")
        }
        Some(file) if lane.rendered => format!("{file}\n{RENDERED_TIP}"),
        // Another file took the place of an osu! sound. osu! decides that file's name.
        Some(file) if lane.group.is_some() && lane.key != lane.source_key => {
            format!(
                "{file}\nThis file plays instead of {}. Its name has to be an osu! hitsound name, so the name of the sample you picked is not kept.",
                lane.name
            )
        }
        Some(file) => file.to_owned(),
        None => String::new(),
    }
}
