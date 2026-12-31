use crate::{Application, Document, lane_name};
use dawsu_editor::tempo::SnapMode;
use dawsu_foundation::{SampleIdentity, SampleSet, SongTime};
use dawsu_hitsounding::playfield::catch::{CatchKind, CatchObject, catch_field};
use dawsu_hitsounding::{LaneSource, Place};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GameplayOverlay {
    pub points: Vec<(&'static str, f64, usize)>,
    pub spans: Vec<(&'static str, f64, f64, usize)>,
}

pub fn gameplay_overlay(document: &Document) -> GameplayOverlay {
    let model = document.composer.hitsounds();
    let objects = document.file.hit_objects_shared();
    let index_by_line: HashMap<_, _> = objects.iter().enumerate().map(|(index, object)| (object.line(), index)).collect();
    let mut points = Vec::new();
    let mut spans: Vec<_> = model
        .bodies()
        .iter()
        .filter_map(|body| {
            let &index = index_by_line.get(&body.object().line())?;
            Some(("slider", body.start().ms(), body.end().ms(), index))
        })
        .collect();
    for moment in model.moments() {
        let time = moment.time().ms();
        match moment.place() {
            Place::Circle(object) | Place::SliderNode { object, .. } => {
                if let Some(&index) = index_by_line.get(&object.line()) {
                    let kind = if matches!(moment.place(), Place::Circle(_)) { "circle" } else { "slider" };
                    points.push((kind, time, index));
                }
            }
            Place::SpinnerEnd(object) => {
                if let Some(&index) = index_by_line.get(&object.line()) {
                    let raw = &objects[index];
                    let end = raw.spinner_end().or_else(|| raw.hold_end()).unwrap_or(raw.time());
                    // Keep the rendered start aligned with the decoded end.
                    spans.push(("spinner", time - (end - raw.time()).max(0.0), time, index));
                }
            }
            Place::NoObject => {
                // In HS mode (hitsound diff), every drawn hit moment immediately appears as a
                // circle on the Song · objects row so the blueprint is visible before Save.
                if document.hs_mode && moment.hits().next().is_some() {
                    points.push(("circle", time, objects.len() + points.len()));
                }
            }
        }
    }
    points.sort_by(|a, b| a.1.total_cmp(&b.1));
    GameplayOverlay { points, spans }
}

/// Each object's combo number, combo index, and combo index with offsets (osu!lazer's
/// `IHasComboInformation.UpdateComboInformation`), in file order, plus `[Colours]` overrides.
pub fn combo_info(document: &Document) -> (Vec<(u32, usize, usize)>, Vec<String>) {
    combo_info_for_file(&document.file)
}

use dawsu_hitsounding::feedback_targets::combo_info_for_file;

/// A modding timestamp as osu!'s editor copies it: `00:42:123 (1,2) -`, the time as
/// `mm:ss:mmm` and the selected objects' combo numbers in time order. No combo list when
/// `combos` is empty (`00:42:123 -`).
pub fn modding_timestamp(ms: f64, combos: &[u32]) -> String {
    let whole = ms.max(0.0).floor() as u64;
    let time = format!("{:02}:{:02}:{:03}", whole / 60000, whole / 1000 % 60, whole % 1000);
    if combos.is_empty() {
        return format!("{time} -");
    }
    let numbers: Vec<String> = combos.iter().map(u32::to_string).collect();
    format!("{time} ({}) -", numbers.join(","))
}

/// The open difficulty's selection as a modding timestamp: its earliest time and the combo
/// numbers ([`combo_info`]) of the hit objects the selected hits sit on, each object once, in
/// time order. `None` when nothing is selected.
pub fn selection_timestamp(app: &Application) -> Option<String> {
    let document = app.document()?;
    let model = document.composer.hitsounds();
    let mut start = f64::INFINITY;
    let mut lines = HashSet::new();
    for key in document.composer.selected.items() {
        let Some(moment) = model.moments().get(key.moment).filter(|moment| moment.has_hit(&key.lane)) else {
            continue;
        };
        start = start.min(moment.time().ms());
        match moment.place() {
            Place::Circle(object) | Place::SliderNode { object, .. } | Place::SpinnerEnd(object) => {
                lines.insert(object.line());
            }
            Place::NoObject => {}
        }
    }
    if !start.is_finite() {
        return None;
    }
    let objects = document.file.hit_objects_shared();
    let (combos, _) = combo_info(document);
    let mut picked: Vec<(f64, usize)> =
        objects.iter().enumerate().filter(|(_, object)| lines.contains(&object.line())).map(|(index, object)| (object.time(), index)).collect();
    picked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    // osu! stamps the first object's start, so a selected slider tail or spinner end still finds it.
    if let Some(&(first, _)) = picked.first() {
        start = start.min(first);
    }
    let numbers: Vec<u32> = picked.into_iter().map(|(_, index)| combos[index].0).collect();
    Some(modding_timestamp(start, &numbers))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ComboOverlay {
    pub colours: Vec<String>,
    pub objects: Vec<(u32, usize)>,
}

/// The timeline's combo overlay: `colours`, and `objects` as `[number, colour]` per object.
pub fn combo_overlay(document: &Document) -> ComboOverlay {
    let (combos, map_colours) = combo_info(document);
    let objects: Vec<(u32, usize)> = combos
        .iter()
        .map(|&(number, combo, with_offsets)| (number, if map_colours.is_empty() { combo % 4 } else { with_offsets % map_colours.len() }))
        .collect();
    let colours = if map_colours.is_empty() { ["#ffc000", "#00ca00", "#127cff", "#f21839"].map(String::from).to_vec() } else { map_colours };
    ComboOverlay { colours, objects }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapPreviewObject {
    pub kind: &'static str,
    pub time: f64,
    pub end: f64,
    pub x: f64,
    pub y: f64,
    pub combo: u32,
    pub colour: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lengths: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spans: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticks: Option<Vec<f64>>,
    /// osu!catch: whether the map plays a hitsound when this lands.
    pub sounds: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapPreviewData {
    pub path: PathBuf,
    pub key: u64,
    /// An osu!catch difficulty: `objects` are the fruits, droplets and bananas that fall.
    pub catch: bool,
    pub radius: f32,
    pub preempt: f64,
    pub fade_in: f64,
    pub colours: Vec<String>,
    pub objects: Vec<MapPreviewObject>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum MapPreviewResult {
    Unsupported { path: PathBuf, key: u64, unsupported: bool },
    Supported(MapPreviewData),
}

/// Typed Map Preview payload for the active osu! or osu!catch difficulty (`map`). Zero disk I/O.
pub fn map_preview_data(app: &Application, map: &Path) -> Result<MapPreviewResult, String> {
    let document = app.document().ok_or("Open a difficulty first.")?;
    if document.path != map {
        return Err("The open difficulty changed.".into());
    }
    Ok(map_preview_data_for_osu_file(&document.path, app.document_generation(), &document.file))
}

/// Reads and parses a sibling Guide `.osu` file off the UI thread and builds its [`MapPreviewResult`].
pub fn load_guide_preview_from_disk(guide_path: &Path, key: u64) -> Result<MapPreviewResult, String> {
    let bytes = std::fs::read(guide_path).map_err(|e| format!("Reading guide diff: {e}"))?;
    let parsed = dawsu_osu_format::OsuFile::read(bytes);
    Ok(map_preview_data_for_osu_file(guide_path, key, &parsed.file))
}

fn map_preview_data_for_osu_file(path: &Path, key: u64, preview_file: &dawsu_osu_format::OsuFile) -> MapPreviewResult {
    let (combos, map_colours) = combo_info_for_file(preview_file);
    let colours: Vec<String> = if map_colours.is_empty() {
        ["#f17400", "#00f135", "#0052f1", "#f10000", "#e8eb00", "#5c00f1"].map(String::from).to_vec()
    } else {
        map_colours.clone()
    };
    let colour_of = |(_, combo, with_offsets): (u32, usize, usize)| {
        if map_colours.is_empty() { combo % colours.len() } else { with_offsets % colours.len() }
    };
    let file_index: HashMap<_, _> = preview_file.hit_objects_shared().iter().enumerate().map(|(index, object)| (object.line(), index)).collect();
    let combo_of = |line| file_index.get(&line).and_then(|&index| combos.get(index).copied()).unwrap_or((0, 0, 0));
    let round = |value: f32| (f64::from(value) * 100.0).round() / 100.0;
    if let Some(field) = catch_field(preview_file) {
        let falling = |object: &CatchObject| MapPreviewObject {
            kind: match object.kind {
                CatchKind::Fruit => "fruit",
                CatchKind::Droplet => "droplet",
                CatchKind::TinyDroplet => "tinyDroplet",
                CatchKind::Banana => "banana",
            },
            time: object.time,
            end: object.time,
            x: round(object.x),
            colour: colour_of(combo_of(object.line)),
            sounds: object.sounds,
            ..Default::default()
        };
        return MapPreviewResult::Supported(MapPreviewData {
            path: path.to_path_buf(),
            key,
            catch: true,
            radius: field.radius,
            preempt: field.preempt,
            fade_in: 0.0,
            objects: field.objects.iter().map(falling).collect(),
            colours,
        });
    }
    let Some(field) = dawsu_hitsounding::playfield::playfield(preview_file) else {
        return MapPreviewResult::Unsupported { path: path.to_path_buf(), key, unsupported: true };
    };
    let objects = field
        .objects
        .iter()
        .map(|object| {
            let offset = object.stack_offset(field.scale);
            let at = object.position + offset;
            let combo = combo_of(object.line);
            let kind = match object.kind {
                dawsu_hitsounding::rules::Kind::Circle => "circle",
                dawsu_hitsounding::rules::Kind::Slider => "slider",
                dawsu_hitsounding::rules::Kind::Spinner => "spinner",
            };
            let (path, lengths, spans, ticks) = if let Some(path) = &object.path {
                let points: Vec<f64> = path.points.iter().flat_map(|point| [round(at.x + point.x), round(at.y + point.y)]).collect();
                let lens: Vec<f64> = path.cumulative.iter().map(|length| (length * 100.0).round() / 100.0).collect();
                (Some(points), Some(lens), Some(object.span_count), Some(object.ticks.clone()))
            } else {
                (None, None, None, None)
            };
            MapPreviewObject {
                kind,
                time: object.start_time,
                end: object.end_time,
                x: round(at.x),
                y: round(at.y),
                combo: combo.0,
                colour: colour_of(combo),
                path,
                lengths,
                spans,
                ticks,
                sounds: true,
            }
        })
        .collect();
    MapPreviewResult::Supported(MapPreviewData {
        path: path.to_path_buf(),
        key,
        catch: false,
        radius: field.radius,
        preempt: field.preempt,
        fade_in: field.fade_in,
        colours,
        objects,
    })
}

pub fn musical_position_text(app: &Application, position: f64) -> Option<String> {
    app.document().map(|document| {
        let composer = &document.composer;
        let time = SongTime::from_ms(position);
        let tempo = composer.tempo.section_at(time);
        let (beat, (numerator, denominator)) = document.editor_bar_at(time);
        let tick = (beat.beat_fraction * 480.0 + 1e-9).floor() as u32;
        let snap = if composer.snap_enabled {
            if composer.snap_mode == SnapMode::Objects { "Objects".into() } else { format!("{}/{}", composer.spacing.beats(), composer.spacing.divisions()) }
        } else {
            "Snap off".into()
        };
        format!("{}.{}.{:03} · {:.1} BPM · {numerator}/{denominator} · {snap}", beat.bar, beat.beat, tick.min(479), 60_000.0 / tempo.beat_length_ms,)
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackStart {
    #[default]
    Cursor,
    Left,
    Selection,
    SelectionOrLeft,
}

impl PlaybackStart {
    pub fn position(self, app: &Application) -> Option<f64> {
        let start = || {
            let composer = &app.document()?.composer;
            let moments = composer.hitsounds().moments();
            composer.selected.items().iter().filter_map(|hit| moments.get(hit.moment)).map(|moment| moment.time().ms()).min_by(f64::total_cmp)
        };
        match self {
            Self::Cursor => None,
            Self::Left => Some(app.locator_left()),
            Self::Selection => start(),
            Self::SelectionOrLeft => start().or(Some(app.locator_left())),
        }
    }
}

/// A cycle range shorter than this is dropped: the mixer and instruments reset on every wrap,
/// so a range of a few frames would reset them continuously.
pub const MIN_CYCLE_MS: f64 = 10.0;

/// One press-drag-release on the ruler's cycle strip (P2-03). `from` is the raw press time and
/// `to` the raw release time; both snap like a ruler click unless Ctrl/Cmd bypasses it (FIX-04).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RulerGesture {
    /// Drags the L flag. In a loop it stops at R.
    Left,
    /// Drags the R flag. In a loop it stops at L.
    Right,
    /// L at the press, R at the release, cycle on. Right-to-left gives R before L: a skip range.
    Draw,
    /// Moves both locators by the drag, inside the song.
    Move,
    /// Moves the playhead to the release point.
    Seek,
    /// Turns the cycle on or off.
    Toggle,
}

impl RulerGesture {
    pub fn apply(self, app: &mut Application, from: f64, to: f64, bypass_snap: bool) {
        if app.is_busy() || app.document().is_none() || !from.is_finite() || !to.is_finite() {
            return;
        }
        let duration = app.duration_ms();
        let snap = |ms: f64| app.snap_playhead_ms(ms, bypass_snap);
        let (mut left, mut right, mut enabled) = (app.locator_left(), app.locator_right(), app.cycle_enabled());
        let looping = left <= right;
        match self {
            Self::Left => left = if looping { snap(to).min(right) } else { snap(to) },
            Self::Right => right = if looping { snap(to).max(left) } else { snap(to) },
            Self::Draw => (left, right, enabled) = (snap(from), snap(to), true),
            Self::Move => {
                let requested = snap(left + (to - from)) - left;
                let shift = requested.clamp(-left.min(right), (duration - left.max(right)).max(0.0));
                left += shift;
                right += shift;
            }
            Self::Seek => {
                let at = snap(to);
                app.seek(at);
                return;
            }
            Self::Toggle => enabled = !enabled,
        }
        if self != Self::Toggle && (left - right).abs() < MIN_CYCLE_MS {
            return;
        }
        app.set_locators(left, right, enabled);
    }
}

pub fn map_path(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu") || ext.eq_ignore_ascii_case("osz"))
}

pub fn sample_set_name(set: SampleSet) -> &'static str {
    match set {
        SampleSet::Normal => "normal",
        SampleSet::Soft => "soft",
        SampleSet::Drum => "drum",
    }
}

pub fn scene_lane_key(lane: &SampleIdentity) -> String {
    format!("{lane:?}")
}

pub fn lane_by_key(app: &Application, key: &str) -> Result<SampleIdentity, String> {
    app.document()
        .and_then(|document| {
            let hits = document.composer.hitsounds();
            // Prefer an active backing lane whose logical slot matches `key` (after a sample
            // replacement moved hits onto a numbered backing lane), then fall back to exact key.
            document
                .composer
                .lanes
                .iter()
                .find(|lane| hits.lane_slot(lane).is_some_and(|slot| scene_lane_key(slot) == key))
                .or_else(|| document.composer.lanes.iter().find(|lane| scene_lane_key(lane) == key))
        })
        .cloned()
        .ok_or_else(|| "The lane changed. Choose a lane again.".into())
}

/// Mutes or solos the lanes at scene `rows` (including merged drum-row members) directly by row
/// index so Mixer Mute/Solo always targets the real backing lanes that play audio (#301).
pub fn mix_rows(app: &mut Application, rows: &[usize], operation: &str) {
    let targets: Vec<SampleIdentity> = app
        .document()
        .map(|d| {
            let mut unique = Vec::new();
            for &row in rows {
                let members: Vec<usize> = app.drum_row_groups().and_then(|g| g.members_for_row(row)).map(|s| s.to_vec()).unwrap_or_else(|| vec![row]);
                for r in members {
                    if let Some(lane) = d.composer.lanes.get(r)
                        && !unique.contains(lane)
                    {
                        unique.push(lane.clone());
                    }
                }
            }
            unique
        })
        .unwrap_or_default();
    let clicked = targets.first().cloned();
    mix_lanes(app, targets, operation, clicked);
}

/// Sets the gain of the lane at scene `row` (a drum row's merged lanes together), on the sample each
/// lane plays: the Mixer's lane fader (the Tauri `lane_gain` action).
pub fn set_row_gain(app: &mut Application, row: usize, gain: f32) {
    if app.drum_row_groups().is_some_and(|g| g.is_folded_piece(row)) {
        return set_piece_gain(app, row, gain);
    }
    let targets: Vec<SampleIdentity> = app
        .document()
        .map(|d| {
            let rows: Vec<usize> = app.drum_row_groups().and_then(|g| g.members_for_row(row)).map(|s| s.to_vec()).unwrap_or_else(|| vec![row]);
            let mut unique = Vec::new();
            for r in rows {
                if let Some(lane) = d.composer.lanes.get(r) {
                    let resolved = d.composer.hitsounds().lane(lane).map(|m| m.plays_as()).unwrap_or_else(|| lane.clone());
                    if !unique.contains(&resolved) {
                        unique.push(resolved);
                    }
                }
            }
            unique
        })
        .unwrap_or_default();
    app.set_lane_gains(targets.into_iter().map(|lane| (lane, gain)));
}

/// The fader of a folded kit piece: its main sound gets `gain` and the others move by the same
/// factor, so a ghost note stays as much quieter. The factor starts from -60 dB, so a fader pulled
/// to nothing brings the same balance back, and it stops when the loudest sound is at 200%.
fn set_piece_gain(app: &mut Application, row: usize, gain: f32) {
    const FLOOR: f32 = 0.001;
    const LOUDEST: f32 = 2.0;
    let Some((document, groups)) = app.document().zip(app.drum_row_groups()) else { return };
    let hits = document.composer.hitsounds();
    let mut lanes: Vec<SampleIdentity> = Vec::new();
    for lane in groups.members_for_row(row).unwrap_or(&[]).iter().filter_map(|&r| document.composer.lanes.get(r)) {
        let plays = hits.lane(lane).map_or_else(|| lane.clone(), |l| l.plays_as());
        if !lanes.contains(&plays) {
            lanes.push(plays);
        }
    }
    let Some(main) = lanes.first() else { return };
    let main_now = app.lane_gain(main);
    if gain <= 0.0 && main_now <= 0.0 {
        return; // Q-Link sends the 0 of a fader that is down already.
    }
    let loudest = lanes.iter().map(|lane| app.lane_gain(lane)).fold(FLOOR, f32::max);
    // With only the main sound off there is no balance to it, so it comes up level with the loudest.
    let from = if main_now <= 0.0 && loudest > 20.0 * FLOOR { loudest } else { main_now.max(FLOOR) };
    let (wanted, limit) = (gain.max(FLOOR) / from, LOUDEST / loudest);
    let (gain, factor) = if wanted > limit { (from * limit, limit) } else { (gain, wanted) };
    let gains: Vec<f32> = lanes.iter().enumerate().map(|(i, lane)| if i == 0 { gain } else { app.lane_gain(lane) * factor }).collect();
    app.set_lane_gains(lanes.into_iter().zip(gains));
}

pub fn mix_lanes(app: &mut Application, lanes: Vec<SampleIdentity>, operation: &str, clicked: Option<SampleIdentity>) {
    type LanePredicate = fn(&Application, &SampleIdentity) -> bool;
    type LaneToggle = fn(&mut Application, SampleIdentity);
    let (enabled, toggle): (LanePredicate, LaneToggle) = match operation {
        "mute" => (Application::is_muted, Application::mute),
        "solo" => (Application::is_solo, Application::solo),
        _ => return,
    };
    let on = match &clicked {
        Some(lane) => !enabled(app, lane),
        None => lanes.iter().any(|lane| !enabled(app, lane)),
    };
    for lane in lanes {
        if enabled(app, &lane) != on {
            toggle(app, lane);
        }
    }
}

/// A default skin hit lane (index 0): the lanes default hitsound mode lists first.
pub(crate) fn default_mode_skin_lane(lane: &SampleIdentity) -> bool {
    matches!(lane, SampleIdentity::Standard { sound: dawsu_foundation::Sound::Hit(_), index, .. } if index.get() == 0)
}

/// The rows of `lane_order` that go under the "Other lanes in this map" divider: in default
/// hitsound mode, the shown lanes that are not default skin lanes; none otherwise.
pub fn other_lane_rows(document: &Document, lane_order: &[usize]) -> Vec<usize> {
    let c = &document.composer;
    if !c.default_hitsound_mode {
        return Vec::new();
    }
    lane_order.iter().copied().filter(|&row| c.lanes.get(row).is_some_and(|lane| !default_mode_skin_lane(lane))).collect()
}

/// The difficulty's lane rows (composer lanes) that get a lane header, in order, and the slots
/// that rows stand in for.
pub fn lane_header_rows<'a>(document: &'a Document, used: &dyn Fn(&SampleIdentity) -> bool) -> (Vec<usize>, HashMap<usize, &'a SampleIdentity>) {
    let c = &document.composer;
    let is_slider = crate::sound_groups::is_slider_identity;
    if c.default_hitsound_mode {
        let skin = |row: usize| default_mode_skin_lane(&c.lanes[row]);
        // The 12 skin lanes, then every other hit/file lane with hits ("Other lanes in this map"):
        // a user never sees fewer hits than the map has (build 3 findings 73, 40). Slider-body
        // lanes belong to the dedicated Slider sounds drawer below Song · objects.
        let lane_order = (0..c.lanes.len())
            .filter(|&row| skin(row))
            .chain((0..c.lanes.len()).filter(|&row| !skin(row) && !is_slider(&c.lanes[row]) && used(&c.lanes[row])))
            .collect();
        return (lane_order, HashMap::new());
    }
    let model = c.hitsounds();
    let row_by_lane: HashMap<_, _> = c.lanes.iter().enumerate().map(|(row, lane)| (lane, row)).collect();
    let mut slot_rows = HashMap::new();
    let mut backing_slots = HashMap::new();
    for (source, slot) in model.lane_slots() {
        if !used(slot)
            && let (Some(&from), Some(&to)) = (row_by_lane.get(source), row_by_lane.get(slot))
            && let std::collections::hash_map::Entry::Vacant(entry) = slot_rows.entry(to)
        {
            entry.insert(from);
            backing_slots.insert(from, slot);
        }
    }
    let lane_order = (0..c.lanes.len())
        .filter(|row| !backing_slots.contains_key(row))
        .map(|row| slot_rows.get(&row).copied().unwrap_or(row))
        .filter(|&row| !model.is_lane_hidden(&c.lanes[row]) && !is_slider(&c.lanes[row]) && !backing_slots.get(&row).copied().is_some_and(is_slider))
        .collect();
    (lane_order, backing_slots)
}

/// The name a row gets by itself: its sound, or for a row that is named after a file, the file it
/// plays now. `slot` is what the row stands for and stays the same when another sample goes on it.
pub(crate) fn automatic_lane_name(hits: &dawsu_hitsounding::Hitsounds, lane: &SampleIdentity, slot: &SampleIdentity) -> String {
    match (slot, hits.lane(lane).map(|lane| &lane.source)) {
        (SampleIdentity::File(_), Some(LaneSource::File(file))) if lane != slot => file.clone(),
        _ => lane_name(slot),
    }
}

/// Whether `file` has the name dawsu! gives a sample it has no better name for
/// (`dawsu-sample-<12 hex digits>-<n>.wav`): the name it came from is not kept anywhere.
pub fn original_name_unknown(file: &str) -> bool {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem).to_ascii_lowercase();
    stem.strip_prefix("dawsu-sample-").and_then(|rest| rest.split_once('-')).is_some_and(|(hash, number)| {
        hash.len() == 12 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
    })
}

pub fn assign_sample(app: &mut Application, expected_map: &Path, expected_lane_key: &str, path: PathBuf, mapset: bool) -> Result<(), String> {
    let document = app.document().ok_or("Open a difficulty first.")?;
    let lane = document.composer.lanes.get(app.active_lane()).ok_or("Choose an active lane.")?;
    if document.path != expected_map || scene_lane_key(lane) != expected_lane_key {
        return Err("The active lane changed while choosing a sample.".into());
    }
    let lane = lane.clone();
    let path = if mapset {
        let name = path.to_str().ok_or("Invalid sample filename.")?;
        if !document.composer.hitsounds().lanes().iter().any(|lane| matches!(&lane.source, LaneSource::File(sample) if sample == name)) {
            return Err("The selected mapset sample is unavailable.".into());
        }
        let root = document.path.parent().ok_or("Missing mapset folder.")?;
        let file = root.join(&path).canonicalize().map_err(|e| e.to_string())?;
        if !file.starts_with(root) {
            return Err("The selected sample leaves the map folder.".into());
        }
        file
    } else {
        path
    };
    app.replace_lane_sample(expected_map, &lane, &path)
}

pub fn lane_add_candidate_list(app: &Application, map: &Path) -> Result<Vec<(SampleIdentity, String, String)>, String> {
    let candidates = app.scan_lane_add_candidates(map)?;
    let model = app.document().ok_or("Open a difficulty first.")?.composer.hitsounds();
    Ok(candidates
        .into_iter()
        .map(|lane| {
            let name = automatic_lane_name(model, &lane, model.lane_slot(&lane).unwrap_or(&lane));
            let key = scene_lane_key(&lane);
            (lane, key, name)
        })
        .collect())
}

/// The status line after a paste: "Pasted 1 hit · 1 already there (kept)". `None` when the paste
/// did nothing (an empty clipboard).
pub fn paste_status(report: dawsu_editor_composer::PasteReport) -> Option<String> {
    let hits = |n: usize| if n == 1 { "1 hit".to_owned() } else { format!("{n} hits") };
    match (report.added, report.skipped) {
        (0, 0) => None,
        (added, 0) => Some(format!("Pasted {}", hits(added))),
        (added, skipped) => Some(format!("Pasted {} · {skipped} already there (kept)", hits(added))),
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/presentation_modding_timestamp_tests.rs"]
mod modding_timestamp_tests;

/// T2/T4 (build 3 findings 73, 40): a user never sees fewer hits than the map has.
#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/presentation_hidden_hits_tests.rs"]
mod hidden_hits_tests;
