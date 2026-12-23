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
mod tests {
    use super::*;
    use crate::lanes::LaneIcon;
    use dawsu_foundation::CustomIndex;
    use dawsu_hitsounding::MomentId;

    fn sample_row(colour_key: &str, members: &[&str]) -> Row {
        Row {
            scene_row: 0,
            key: colour_key.into(),
            members: vec![0],
            keys: vec![colour_key.into()],
            colour_key: colour_key.into(),
            member_colour_keys: members.iter().map(|s| (*s).to_owned()).collect(),
            colour: None,
            name: "Lane".into(),
            caption: None,
            set: "Soft".into(),
            icon: LaneIcon::Whistle,
            group: Some("soft"),
            muted: false,
            solo: false,
            family: None,
            family_head: false,
            layer: false,
            can_add_layer: false,
            remove: None,
            can_replace: true,
            default_name: "Lane".into(),
            hit_count: 0,
            source_key: colour_key.into(),
            vst: None,
            hits_ms: Vec::new(),
            volumes: Vec::new(),
            gains: Vec::new(),
            on_object: Vec::new(),
            selected: Vec::new(),
            hit_colors: Vec::new(),
            piece: None,
        }
    }

    #[test]
    fn overlay_aggregates_drum_and_folded_family_rows_by_member_colour_keys() {
        let soft_whistle = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(0) };
        let drum_clap = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
        let soft_whistle_2 = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(2) };
        let drum_finish = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Finish), index: CustomIndex::new(0) };

        let merges = vec![
            SetMergeInfo {
                moment: MomentId(0),
                time_ms: 1000.0,
                group: SetMergeGroup::Additions,
                winning_set: SampleSet::Soft,
                lanes: vec![soft_whistle.clone(), drum_clap.clone()],
            },
            SetMergeInfo {
                moment: MomentId(1),
                time_ms: 2000.0,
                group: SetMergeGroup::Additions,
                winning_set: SampleSet::Soft,
                lanes: vec![soft_whistle_2.clone(), drum_finish.clone()],
            },
        ];
        let overlay = SetMergeOverlay::from_merges(&merges);

        // Single lane sees only its own merge.
        let single = sample_row(&dawsu_application::lane_layout_key(&soft_whistle), &[&dawsu_application::lane_layout_key(&soft_whistle)]);
        assert_eq!(overlay.count_for_row(&single), 1);
        assert_eq!(overlay.note_for_row(&single, 1000.0).as_deref(), Some("Merged into Soft additions (Soft Whistle + Drum Clap)"));

        // Folded family or Drum View row aggregates across all member_colour_keys.
        let folded = sample_row(
            &dawsu_application::lane_layout_key(&soft_whistle),
            &[&dawsu_application::lane_layout_key(&soft_whistle), &dawsu_application::lane_layout_key(&soft_whistle_2)],
        );
        let row_merges = overlay.row_merges(&folded).unwrap();
        assert_eq!(row_merges.times, vec![1000.0, 2000.0]);
        assert_eq!(SetMergeOverlay::next_merge_time(&row_merges.times, 0.0), Some(1000.0));
        assert_eq!(SetMergeOverlay::next_merge_time(&row_merges.times, 1000.0), Some(2000.0));
        assert_eq!(SetMergeOverlay::next_merge_time(&row_merges.times, 2000.0), Some(1000.0));
    }

    #[test]
    fn kittest_set_merges_toggle_badge_seek_and_coverage_filter() {
        use egui_kittest::kittest::Queryable;

        let scratch = dawsu_test_support::Scratch::new("kittest-set-merges");
        let mapset = scratch.path("mapset");
        std::fs::create_dir_all(&mapset).expect("create temp mapset dir");
        let source = mapset.join("dawsu! - Journey (Tests) [Hitsounds].osu");
        std::fs::write(
            &source,
            "\
osu file format v14

[General]
AudioFilename: audio.mp3
AudioLeadIn: 0
PreviewTime: -1
SampleSet: Soft
Mode: 0

[Metadata]
Title:Journey
Artist:dawsu!
Creator:Tests
Version:Hitsounds
BeatmapID:0
BeatmapSetID:-1

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:5
ApproachRate:9
SliderMultiplier:1.4
SliderTickRate:1

[TimingPoints]
0,500,4,2,0,70,1,0

[HitObjects]
256,192,1000,1,8,2:2:0:70:
256,192,2000,1,4,2:3:0:80:
",
        )
        .expect("write .osu fixture");

        let mut harness = crate::smoke_tests::build_harness(&scratch);
        crate::smoke_tests::open_copied_map(&mut harness, source);
        harness.state_mut().app.reset_fresh_open_for_tests();
        harness.run_steps(3);

        // Toggle hits across different addition sample sets at 1000 ms and 2000 ms:
        // [Hitsounds].osu has Soft Clap at 1000 ms and Drum Finish at 2000 ms (single timing point, custom index 0).
        let soft_clap_row = harness
            .state()
            .lanes
            .rows
            .iter()
            .find(|r| r.colour_key == "Skin|soft-hitclap")
            .unwrap_or_else(|| {
                panic!(
                    "Soft Clap row missing; rows = {:?}",
                    harness.state().lanes.rows.iter().map(|r| (&r.name, &r.set, &r.colour_key, &r.members)).collect::<Vec<_>>()
                )
            })
            .members[0];
        let drum_finish_row = harness
            .state()
            .lanes
            .rows
            .iter()
            .find(|r| r.colour_key == "Skin|drum-hitfinish")
            .unwrap_or_else(|| {
                panic!(
                    "Drum Finish row missing; rows = {:?}",
                    harness.state().lanes.rows.iter().map(|r| (&r.name, &r.set, &r.colour_key, &r.members)).collect::<Vec<_>>()
                )
            })
            .members[0];
        assert!(harness.state_mut().app.toggle_step_hit(drum_finish_row, 1000.0));
        assert!(harness.state_mut().app.toggle_step_hit(soft_clap_row, 2000.0));
        harness.run_steps(2);
        assert_eq!(harness.state().app.set_merges().len(), 2);

        // Default off: merge badge must NOT render while show_set_merges is false.
        assert!(!harness.state().app.preferences().show_set_merges);
        assert!(harness.query_by_label("2 sample-set merges on Clap").is_none());

        // Toggle ON via View > Show sample set merges.
        crate::smoke_tests::click_menu_item(&mut harness, "View", "Show sample set merges");
        harness.run_steps(3);
        assert!(harness.state().app.preferences().show_set_merges);

        // Amber merge pill renders on Clap and Finish; clicking jumps playhead across 1000 -> 2000 -> 1000.
        harness.state_mut().app.seek(0.0);
        harness.run_steps(2);
        harness.get_by_role_and_label(egui::accesskit::Role::Button, "2 sample-set merges on Clap").click();
        harness.run_steps(2);
        assert!((harness.state().app.position_ms() - 1000.0).abs() < 1.0);

        harness.get_by_role_and_label(egui::accesskit::Role::Button, "2 sample-set merges on Clap").click();
        harness.run_steps(2);
        assert!((harness.state().app.position_ms() - 2000.0).abs() < 1.0);

        harness.get_by_role_and_label(egui::accesskit::Role::Button, "2 sample-set merges on Clap").click();
        harness.run_steps(2);
        assert!((harness.state().app.position_ms() - 1000.0).abs() < 1.0);

        // Open Side Panel -> Difficulty -> Coverage -> "Sets merged (2)" and click Next to step to 2000 ms.
        harness.get_by_role_and_label(egui::accesskit::Role::Button, "Side Panel").click();
        harness.run_steps(3);
        harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Difficulty").click();
        harness.run_steps(2);
        // The ranking checks run in the background. Their list pushes Coverage down when it arrives.
        let start = std::time::Instant::now();
        while harness.query_by_label("Checking Ranking Criteria…").is_some() {
            assert!(start.elapsed().as_secs() < 10, "the ranking checks never finished");
            std::thread::sleep(std::time::Duration::from_millis(5));
            harness.step();
        }
        let cov_rect = harness.get_by_label("Coverage").rect();
        let cov_toggle = Pos2::new(cov_rect.left() - 10.0, cov_rect.center().y);
        harness.input_mut().events.push(egui::Event::PointerMoved(cov_toggle));
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: cov_toggle,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: cov_toggle,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        // Let the Coverage disclosure finish opening before clicking its
        // second row. AccessKit exposes the label while it is still clipped.
        harness.run_steps(15);
        harness.get_by_label("Sets merged (2)").click();
        harness.run_steps(2);
        assert_eq!(harness.state().inspector.coverage_filter, crate::coverage::Filter::SetsMerged);
        // Press N (Coverage step_playhead) to step from 1000 ms -> 2000 ms, and click the 1000 ms merge row to seek back.
        harness.key_press(egui::Key::N);
        harness.run_steps(2);
        assert!((harness.state().app.position_ms() - 2000.0).abs() < 1.0);

        harness.get_by_label("Soft additions (Soft Clap + Drum Finish)    00:01.000").click();
        harness.run_steps(2);
        assert!((harness.state().app.position_ms() - 1000.0).abs() < 1.0);

        // Toggle OFF via View > Show sample set merges -> pill hides and Coverage filter resets to All.
        crate::smoke_tests::click_menu_item(&mut harness, "View", "Show sample set merges");
        harness.run_steps(3);
        assert!(!harness.state().app.preferences().show_set_merges);
        assert!(harness.query_by_label("2 sample-set merges on Clap").is_none());
        assert_eq!(harness.state().inspector.coverage_filter, crate::coverage::Filter::All);
    }
}
