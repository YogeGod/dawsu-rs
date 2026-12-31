//! Inline Sample-Set Merge Visibility (`C4`, `m1`–`m4`).
//!
//! Caches per-`ViewStateToken` merge timestamps and tooltips keyed by `SceneLane::colour_key`
//! (`member_colour_keys` for Drum View and folded family rows) and draws the amber lane-header
//! count pill and hit underlines.

use crate::timeline::{Action, Row};
use dawsu_application::Application;
use dawsu_application::set_merges::{SetMergeGroup, SetMergeInfo};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet, Sound};
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense};
use std::collections::{HashMap, HashSet};

pub const MERGE_AMBER: Color32 = Color32::from_rgb(0xF0, 0xA0, 0x30);
const STEP_EPSILON_MS: f64 = 0.5;

fn set_label(set: SampleSet) -> &'static str {
    match set {
        SampleSet::Normal => "Normal",
        SampleSet::Soft => "Soft",
        SampleSet::Drum => "Drum",
    }
}

fn sound_label(sound: Sound) -> &'static str {
    match sound {
        Sound::Hit(Hitsound::Normal) => "Normal",
        Sound::Hit(Hitsound::Whistle) => "Whistle",
        Sound::Hit(Hitsound::Finish) => "Finish",
        Sound::Hit(Hitsound::Clap) => "Clap",
        Sound::Slider(_) => "Slider",
    }
}

fn lane_label(lane: &SampleIdentity) -> String {
    match lane {
        SampleIdentity::Standard { set, sound, .. } => format!("{} {}", set_label(*set), sound_label(*sound)),
        SampleIdentity::File(name) => name.clone(),
    }
}

fn group_label(group: SetMergeGroup) -> &'static str {
    match group {
        SetMergeGroup::Normal => "normals",
        SetMergeGroup::Additions => "additions",
    }
}

pub fn format_merge_note(info: &SetMergeInfo) -> String {
    let parts: Vec<String> = info.lanes.iter().map(lane_label).collect();
    format!("Merged into {} {} ({})", set_label(info.winning_set), group_label(info.group), parts.join(" + "))
}

pub fn format_merge_row(info: &SetMergeInfo) -> String {
    let parts: Vec<String> = info.lanes.iter().map(lane_label).collect();
    format!("{} {} ({})", set_label(info.winning_set), group_label(info.group), parts.join(" + "))
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowMerges {
    pub times: Vec<f64>,
    pub rounded_times: HashSet<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetMergeOverlay {
    by_colour_key: HashMap<String, Vec<f64>>,
    notes: HashMap<(String, i64), String>,
}

fn row_colour_keys(row: &Row) -> impl Iterator<Item = &str> {
    let has_members = !row.member_colour_keys.is_empty();
    let fallback = (!has_members && !row.colour_key.is_empty()).then_some(row.colour_key.as_str());
    row.member_colour_keys.iter().map(String::as_str).chain(fallback)
}

impl SetMergeOverlay {
    pub fn build(app: &Application) -> Self {
        if !app.preferences().show_set_merges {
            return Self::default();
        }
        Self::from_merges(&app.set_merges())
    }

    pub fn from_merges(merges: &[SetMergeInfo]) -> Self {
        let mut by_colour_key: HashMap<String, Vec<f64>> = HashMap::new();
        let mut notes: HashMap<(String, i64), String> = HashMap::new();
        for merge in merges {
            let note = format_merge_note(merge);
            let rounded = merge.time_ms.round() as i64;
            for lane in &merge.lanes {
                let key = dawsu_application::lane_layout_key(lane);
                by_colour_key.entry(key.clone()).or_default().push(merge.time_ms);
                notes.entry((key, rounded)).or_insert_with(|| note.clone());
            }
        }
        for times in by_colour_key.values_mut() {
            times.sort_by(f64::total_cmp);
            times.dedup_by(|a, b| a.round() as i64 == b.round() as i64);
        }
        Self { by_colour_key, notes }
    }

    pub fn row_merges(&self, row: &Row) -> Option<RowMerges> {
        if self.by_colour_key.is_empty() {
            return None;
        }
        let mut times = Vec::new();
        let mut rounded_times = HashSet::new();
        for key in row_colour_keys(row) {
            if let Some(list) = self.by_colour_key.get(key) {
                for &t in list {
                    if rounded_times.insert(t.round() as i64) {
                        times.push(t);
                    }
                }
            }
        }
        if times.is_empty() {
            return None;
        }
        times.sort_by(f64::total_cmp);
        Some(RowMerges { times, rounded_times })
    }

    pub fn count_for_row(&self, row: &Row) -> usize {
        if self.by_colour_key.is_empty() {
            return 0;
        }
        let mut seen = HashSet::new();
        for key in row_colour_keys(row) {
            if let Some(list) = self.by_colour_key.get(key) {
                for &t in list {
                    seen.insert(t.round() as i64);
                }
            }
        }
        seen.len()
    }

    pub fn note_for_row(&self, row: &Row, time_ms: f64) -> Option<String> {
        if self.notes.is_empty() {
            return None;
        }
        let rounded = time_ms.round() as i64;
        for key in row_colour_keys(row) {
            if let Some(note) = self.notes.get(&(key.to_owned(), rounded)) {
                return Some(note.clone());
            }
        }
        None
    }

    pub fn header_badge_span(&self, left: f32, time_left: f32, row: &Row) -> Option<(f32, f32)> {
        let count = self.count_for_row(row);
        if count == 0 {
            return None;
        }
        crate::timeline::header_layout::header_slots_with_merge(left, time_left, row, count).merge_badge
    }

    pub fn next_merge_time(times: &[f64], playhead_ms: f64) -> Option<f64> {
        times.iter().copied().find(|&t| t > playhead_ms + STEP_EPSILON_MS).or_else(|| times.first().copied())
    }
}

#[expect(clippy::too_many_arguments, reason = "plain paint inputs from timeline row")]
pub fn paint_header_badge(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    span: (f32, f32),
    mid: f32,
    row: &Row,
    merges: &RowMerges,
    playhead_ms: f64,
    actions: &mut Vec<Action>,
) {
    let pill = Rect::from_min_max(Pos2::new(span.0, mid - 8.5), Pos2::new(span.1, mid + 8.5));
    let count = merges.times.len();
    let resp = ui.interact(pill, ui.scope_id().with(("merge-pill", row.scene_row)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{count} sample-set merges on {}", row.name)));
    let fill = if resp.hovered() { Color32::from_rgb(0xFF, 0xB8, 0x4D) } else { MERGE_AMBER };
    painter.rect_filled(pill, crate::theme::RADIUS_SMALL, fill);
    painter.text(pill.center(), Align2::CENTER_CENTER, count.to_string(), crate::theme::semibold(10.5), Color32::BLACK);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let tip = format!("{count} sample-set merge{}. Click to jump to next.", if count == 1 { "" } else { "s" });
    if resp.on_hover_text(tip).clicked()
        && let Some(next) = SetMergeOverlay::next_merge_time(&merges.times, playhead_ms)
    {
        actions.push(Action::Seek(next));
    }
}

pub fn paint_hit_underlines(painter: &egui::Painter, underlines: &[(f32, f32, f32, f32)]) {
    for &(x, half_w, y0, y1) in underlines {
        painter.rect_filled(Rect::from_min_max(Pos2::new(x - half_w, y0), Pos2::new(x + half_w, y1)), crate::theme::RADIUS_MARK, MERGE_AMBER);
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/timeline_merges.rs"]
mod tests;
