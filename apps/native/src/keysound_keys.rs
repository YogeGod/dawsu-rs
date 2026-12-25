//! Keysounds-mode keyboard handling (extracted from `main.rs` — C2, C3, M3).
//!
//! Handles Musical Typing (`Alt+K`), stroke-aware `Escape` cancellation (without deselecting),
//! `Ctrl+A` multi-note select, multi-note `Delete`/`Backspace`, `Ctrl+Z`/`Ctrl+Y` undo/redo,
//! transport keys (`Space`, `Home`, `L`), and the commands of the normal key list that never touch
//! a hitsound (Save, Open, Help, the jumps, bookmarks).

use crate::{keysounds, roll};
use dawsu_application::Application;
use eframe::egui::{self, Key};
use std::collections::BTreeMap;

/// A copied/cut keysound note stored relative to the earliest note in the copied selection.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipboardNote {
    pub offset_ms: f64,
    pub duration_ms: f64,
    pub pitch: u8,
    pub velocity: u8,
    pub color: Option<String>,
}

/// Smooth freehand Keysounds velocity paint stroke (Draw tool or Alt+drag), committing one
/// batched `set_velocities` undo step on release.
#[derive(Clone, Debug)]
pub struct VelPaint {
    last: (f64, u8),
    anchor_ms: Option<f64>,
    reach_ms: f64,
    touched: BTreeMap<usize, u8>,
}

impl VelPaint {
    pub fn start(notes: &[keysounds::Note], ms: f64, vel: u8, reach_ms: f64) -> Self {
        let mut touched = BTreeMap::new();
        let anchor_ms = notes
            .iter()
            .filter(|n| (n.start_ms - ms).abs() <= reach_ms)
            .min_by(|a, b| (a.start_ms - ms).abs().total_cmp(&(b.start_ms - ms).abs()))
            .map(|n| n.start_ms);
        if let Some(t) = anchor_ms {
            for note in notes.iter().filter(|n| (n.start_ms - t).abs() <= 0.5) {
                touched.insert(note.index, vel);
            }
        }
        Self { last: (ms, vel), anchor_ms, reach_ms, touched }
    }

    pub fn apply(&mut self, notes: &[keysounds::Note], ms: f64, vel: u8, stem_ms: f64) {
        let (from, to) = (self.last.0.min(ms), self.last.0.max(ms));
        if let Some(t) = self.anchor_ms
            && ((ms - t).abs() > self.reach_ms || notes.iter().any(|n| (from..=to).contains(&n.start_ms) && (n.start_ms - t).abs() > 0.5))
        {
            self.anchor_ms = None;
        }
        if let Some(t) = self.anchor_ms {
            for note in notes.iter().filter(|n| (n.start_ms - t).abs() <= 0.5) {
                self.touched.insert(note.index, vel);
            }
            self.last = (ms, vel);
            return;
        }
        let span = ms - self.last.0;
        let mut hit_any = false;
        for note in notes {
            if (from..=to).contains(&note.start_ms) {
                let t = if span.abs() < 1e-6 { 1.0 } else { ((note.start_ms - self.last.0) / span).clamp(0.0, 1.0) };
                let v = (f64::from(self.last.1) + (f64::from(vel) - f64::from(self.last.1)) * t).round().clamp(1.0, 127.0) as u8;
                self.touched.insert(note.index, v);
                hit_any = true;
            }
        }
        if !hit_any
            && let Some(t) = notes
                .iter()
                .filter(|n| (n.start_ms - ms).abs() <= stem_ms)
                .min_by(|a, b| (a.start_ms - ms).abs().total_cmp(&(b.start_ms - ms).abs()))
                .map(|n| n.start_ms)
        {
            for note in notes.iter().filter(|n| (n.start_ms - t).abs() <= 0.5) {
                self.touched.insert(note.index, vel);
            }
        }
        self.last = (ms, vel);
    }

    pub fn preview(&self, index: usize) -> Option<u8> {
        self.touched.get(&index).copied()
    }

    pub fn finish_pairs(self, notes: &[keysounds::Note]) -> Vec<[usize; 2]> {
        self.touched
            .into_iter()
            .filter(|&(idx, vel)| notes.iter().any(|n| n.index == idx && n.velocity != vel))
            .map(|(idx, vel)| [idx, usize::from(vel)])
            .collect()
    }
}

impl roll::Roll {
    pub fn is_selected(&self, index: usize) -> bool {
        self.selected == Some(index) || self.selected_notes.contains(&index)
    }

    pub fn sync_single(&mut self) {
        self.selected_notes.clear();
        if let Some(i) = self.selected {
            self.selected_notes.insert(i);
        }
    }

    pub fn set_single_selection(&mut self, index: Option<usize>) {
        self.selected = index;
        self.sync_single();
    }

    pub fn toggle_selection(&mut self, index: usize) {
        if let Some(prev) = self.selected {
            self.selected_notes.insert(prev);
        }
        if !self.selected_notes.remove(&index) {
            self.selected_notes.insert(index);
            self.selected = Some(index);
        } else {
            self.selected = self.selected_notes.iter().next().copied();
        }
    }

    pub fn selected_indices(&self) -> Vec<usize> {
        if !self.selected_notes.is_empty() { self.selected_notes.iter().copied().collect() } else { self.selected.into_iter().collect() }
    }

    pub fn select_all_notes(&mut self) {
        self.selected_notes.clear();
        if let Some(track) = self.summary.as_deref().and_then(keysounds::Summary::active) {
            for note in &track.notes {
                self.selected_notes.insert(note.index);
            }
        }
        self.selected = self.selected_notes.iter().next().copied();
    }

    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.selected_notes.clear();
    }

    pub fn has_active_stroke(&self) -> bool {
        self.drag.is_some() || self.velocity.is_some() || self.vel_paint.is_some() || self.ramp.is_some() || self.vel_handles.is_active()
    }

    /// The keysounds changed without the roll, as a recording does. A drag ends first.
    pub fn is_stale(&self, app: &Application) -> bool {
        !self.has_active_stroke() && self.summary.as_deref().is_some_and(|shown| shown.revision != app.keysounds_revision())
    }

    /// Reads the notes again. New ones can change the numbers of the others, so the selected notes
    /// are found by their time and pitch.
    pub fn read_again(&mut self, app: &mut Application) {
        let (track, picked) = (self.last_track_id, self.selected_indices());
        let notes = self.summary.as_deref().and_then(keysounds::Summary::active).map_or(&[][..], |track| track.notes.as_slice());
        let selected: Vec<(f64, u8)> = notes.iter().filter(|n| picked.contains(&n.index)).map(|n| (n.start_ms, n.pitch)).collect();
        self.refresh(app);
        if !selected.is_empty() && self.last_track_id == track {
            select_matching_notes(self, &selected);
        }
    }

    /// Cancels any active roll/velocity gesture without clearing note selection (C2).
    pub fn cancel_active_stroke(&mut self) -> bool {
        let had = self.has_active_stroke();
        self.drag = None;
        self.velocity = None;
        self.vel_paint = None;
        self.ramp = None;
        self.vel_handles.cancel();
        had
    }

    /// Prunes stale selections and cancels active velocity handle drags when the active track or
    /// note count changes (M4).
    pub(crate) fn sync_after_summary(&mut self, summary: &keysounds::Summary) {
        let prev_notes = self.summary.as_deref().and_then(keysounds::Summary::active).map_or(0, |t| t.notes.len());
        let next_notes = summary.active().map_or(0, |t| t.notes.len());
        if summary.active_track_id != self.last_track_id {
            self.clear_selection();
            self.cancel_active_stroke();
        } else {
            self.selected_notes.retain(|&s| s < next_notes);
            self.selected = self.selected.filter(|s| *s < next_notes).or_else(|| self.selected_notes.iter().next().copied());
            if next_notes != prev_notes {
                self.vel_handles.cancel();
                self.vel_paint = None;
            } else {
                self.vel_handles.validate_ids(next_notes);
            }
        }
        self.last_track_id = summary.active_track_id;
    }
}

fn copy_selected_notes(roll: &mut roll::Roll) -> Vec<usize> {
    let indices = roll.selected_indices();
    if indices.is_empty() {
        return indices;
    }
    let Some(track) = roll.summary.as_deref().and_then(keysounds::Summary::active) else {
        return Vec::new();
    };
    let mut picked: Vec<&keysounds::Note> = track.notes.iter().filter(|n| indices.contains(&n.index)).collect();
    if picked.is_empty() {
        return Vec::new();
    }
    picked.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms).then_with(|| a.pitch.cmp(&b.pitch)));
    let origin = picked[0].start_ms;
    roll.clipboard = picked
        .iter()
        .map(|n| ClipboardNote {
            offset_ms: (n.start_ms - origin).max(0.0),
            duration_ms: (n.end_ms - n.start_ms).max(20.0),
            pitch: n.pitch,
            velocity: n.velocity,
            color: n.color.clone(),
        })
        .collect();
    indices
}

pub(crate) fn select_matching_notes(roll: &mut roll::Roll, placed: &[(f64, u8)]) {
    roll.clear_selection();
    let Some(track) = roll.summary.as_deref().and_then(keysounds::Summary::active) else {
        return;
    };
    let mut used = std::collections::BTreeSet::new();
    for &(start_ms, pitch) in placed {
        if let Some(note) = track.notes.iter().find(|n| !used.contains(&n.index) && n.pitch == pitch && (n.start_ms - start_ms).abs() < 1.0) {
            used.insert(note.index);
            roll.selected_notes.insert(note.index);
        }
    }
    roll.selected = roll.selected_notes.iter().next().copied();
}

fn paste_clipboard_notes(app: &mut Application, roll: &mut roll::Roll) {
    let Some(track) = roll.track_id().filter(|_| !roll.clipboard.is_empty()) else {
        return;
    };
    let anchor = app.position_ms().round().max(0.0);
    let placed: Vec<(f64, u8)> = roll.clipboard.iter().map(|n| ((anchor + n.offset_ms).round().max(0.0), n.pitch)).collect();
    let notes_json: Vec<serde_json::Value> = roll
        .clipboard
        .iter()
        .map(|n| {
            let start = (anchor + n.offset_ms).round().max(0.0);
            serde_json::json!({
                "startMs": start,
                "endMs": (start + n.duration_ms).round(),
                "pitch": n.pitch,
                "velocity": n.velocity,
                "color": n.color
            })
        })
        .collect();
    if roll.send(app, serde_json::json!({ "kind": "add_notes", "trackId": track, "notes": notes_json })) {
        select_matching_notes(roll, &placed);
    }
}

fn duplicate_selected_notes(app: &mut Application, roll: &mut roll::Roll) {
    let indices = roll.selected_indices();
    let Some(track_id) = roll.track_id().filter(|_| !indices.is_empty()) else {
        return;
    };
    let Some(track) = roll.summary.as_deref().and_then(keysounds::Summary::active) else {
        return;
    };
    let picked: Vec<keysounds::Note> = track.notes.iter().filter(|n| indices.contains(&n.index)).cloned().collect();
    if picked.is_empty() {
        return;
    }
    let min_start = picked.iter().map(|n| n.start_ms).fold(f64::INFINITY, f64::min);
    let max_end = picked.iter().map(|n| n.end_ms).fold(f64::NEG_INFINITY, f64::max);
    let delta = (max_end - min_start).max(20.0);
    let placed: Vec<(f64, u8)> = picked.iter().map(|n| ((n.start_ms + delta).round().max(0.0), n.pitch)).collect();
    let notes_json: Vec<serde_json::Value> = picked
        .iter()
        .map(|n| {
            let start = (n.start_ms + delta).round().max(0.0);
            let dur = (n.end_ms - n.start_ms).max(20.0);
            serde_json::json!({
                "startMs": start,
                "endMs": (start + dur).round(),
                "pitch": n.pitch,
                "velocity": n.velocity,
                "color": n.color
            })
        })
        .collect();
    if roll.send(app, serde_json::json!({ "kind": "add_notes", "trackId": track_id, "notes": notes_json })) {
        select_matching_notes(roll, &placed);
    }
}

type TargetNotes = (u64, Vec<usize>, Vec<(f64, u8)>);

fn target_notes_preserving_selection(roll: &roll::Roll, fallback_all: bool) -> Option<TargetNotes> {
    let track_id = roll.track_id()?;
    let track = roll.summary.as_deref().and_then(keysounds::Summary::active)?;
    let selected = roll.selected_indices();
    let indices: Vec<usize> = if !selected.is_empty() {
        selected
    } else if fallback_all {
        track.notes.iter().map(|n| n.index).collect()
    } else {
        Vec::new()
    };
    if indices.is_empty() {
        return None;
    }
    let pairs = track.notes.iter().filter(|n| indices.contains(&n.index)).map(|n| (n.start_ms, n.pitch)).collect();
    Some((track_id, indices, pairs))
}

fn nudge_selected_notes(app: &mut Application, roll: &mut roll::Roll, delta_ms: f64) {
    let Some((track_id, indices, _)) = target_notes_preserving_selection(roll, false) else {
        return;
    };
    let placed: Vec<(f64, u8)> = roll
        .summary
        .as_deref()
        .and_then(keysounds::Summary::active)
        .map(|t| t.notes.iter().filter(|n| indices.contains(&n.index)).map(|n| ((n.start_ms + delta_ms).round().max(0.0), n.pitch)).collect())
        .unwrap_or_default();
    if roll.send(app, serde_json::json!({ "kind": "nudge_notes", "trackId": track_id, "noteIndices": indices, "deltaMs": delta_ms })) {
        select_matching_notes(roll, &placed);
    }
}

fn nudge_selected_edges(app: &mut Application, roll: &mut roll::Roll, delta_start_ms: f64, delta_end_ms: f64) {
    let Some((track_id, indices, _)) = target_notes_preserving_selection(roll, false) else {
        return;
    };
    let placed: Vec<(f64, u8)> = roll
        .summary
        .as_deref()
        .and_then(keysounds::Summary::active)
        .map(|t| {
            t.notes
                .iter()
                .filter(|n| indices.contains(&n.index))
                .map(|n| {
                    let max_start = (n.end_ms - keysounds::NOTE_FLOOR_MS).max(0.0);
                    let start = if delta_start_ms != 0.0 { (n.start_ms + delta_start_ms).round().clamp(0.0, max_start) } else { n.start_ms };
                    (start, n.pitch)
                })
                .collect()
        })
        .unwrap_or_default();
    if roll.send(
        app,
        serde_json::json!({ "kind": "nudge_note_edges", "trackId": track_id, "noteIndices": indices, "deltaStartMs": delta_start_ms, "deltaEndMs": delta_end_ms }),
    ) {
        select_matching_notes(roll, &placed);
    }
}

fn transpose_selected_notes(app: &mut Application, roll: &mut roll::Roll, semitones: i32) {
    let Some((track_id, indices, _)) = target_notes_preserving_selection(roll, false) else {
        return;
    };
    let placed: Vec<(f64, u8)> = roll
        .summary
        .as_deref()
        .and_then(keysounds::Summary::active)
        .map(|t| {
            t.notes
                .iter()
                .filter(|n| indices.contains(&n.index))
                .map(|n| (n.start_ms, (i32::from(n.pitch) + semitones).clamp(i32::from(keysounds::ROLL_LOW), i32::from(keysounds::ROLL_HIGH)) as u8))
                .collect()
        })
        .unwrap_or_default();
    if roll.send(app, serde_json::json!({ "kind": "transpose_notes", "trackId": track_id, "noteIndices": indices, "semitones": semitones })) {
        select_matching_notes(roll, &placed);
        if app.preferences().audition
            && let Some(first) = placed.first()
            && let Some(note) = roll.summary.as_deref().and_then(keysounds::Summary::active).and_then(|t| t.notes.iter().find(|n| roll.is_selected(n.index)))
        {
            roll.preview(app, first.1, note.velocity);
        }
    }
}

fn adjust_selected_velocities(app: &mut Application, roll: &mut roll::Roll, delta: i32) {
    let Some((track_id, indices, pairs)) = target_notes_preserving_selection(roll, false) else {
        return;
    };
    if roll.send(app, serde_json::json!({ "kind": "adjust_velocities", "trackId": track_id, "noteIndices": indices, "delta": delta })) {
        select_matching_notes(roll, &pairs);
    }
}

fn quantize_notes_at_snap(app: &mut Application, roll: &mut roll::Roll, snap: &keysounds::SnapScene) {
    let Some((track_id, indices, _)) = target_notes_preserving_selection(roll, true) else {
        return;
    };
    // Q snaps with Snap off too.
    let snap = keysounds::SnapScene { snap: true, ..snap.clone() };
    let had_selection = !roll.selected_indices().is_empty();
    let placed: Vec<(f64, u8)> = roll
        .summary
        .as_deref()
        .and_then(keysounds::Summary::active)
        .map(|t| t.notes.iter().filter(|n| indices.contains(&n.index)).map(|n| (snap.nearest(n.start_ms), n.pitch)).collect())
        .unwrap_or_default();
    if roll.send(app, serde_json::json!({ "kind": "quantize_notes", "trackId": track_id, "noteIndices": indices })) && had_selection {
        select_matching_notes(roll, &placed);
    }
}

fn split_at_playhead(app: &mut Application, roll: &mut roll::Roll) {
    let Some((track_id, indices, _)) = target_notes_preserving_selection(roll, true) else {
        return;
    };
    let split_ms = app.position_ms().round().max(0.0);
    let had_selection = !roll.selected_indices().is_empty();
    let mut pairs: Vec<(f64, u8)> = Vec::new();
    if let Some(track) = roll.summary.as_deref().and_then(keysounds::Summary::active) {
        for n in &track.notes {
            if indices.contains(&n.index) {
                pairs.push((n.start_ms, n.pitch));
                if split_ms > n.start_ms + keysounds::NOTE_FLOOR_MS - 1e-6 && split_ms < n.end_ms - keysounds::NOTE_FLOOR_MS + 1e-6 {
                    pairs.push((split_ms, n.pitch));
                }
            }
        }
    }
    if roll.send(app, serde_json::json!({ "kind": "split_notes", "trackId": track_id, "noteIndices": indices, "splitMs": split_ms })) && had_selection {
        select_matching_notes(roll, &pairs);
    }
}

fn step_note_selection(app: &mut Application, roll: &mut roll::Roll, dir: isize, extend: bool) {
    let Some(track) = roll.summary.as_deref().and_then(keysounds::Summary::active) else {
        return;
    };
    if track.notes.is_empty() {
        return;
    }
    let mut order: Vec<&keysounds::Note> = track.notes.iter().collect();
    order.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms).then_with(|| a.pitch.cmp(&b.pitch)).then_with(|| a.index.cmp(&b.index)));
    let current = roll.selected.or_else(|| roll.selected_notes.iter().next().copied());
    let next_pos = match current.and_then(|idx| order.iter().position(|n| n.index == idx)) {
        Some(pos) => ((pos as isize + dir).clamp(0, order.len() as isize - 1)) as usize,
        None if dir >= 0 => 0,
        None => order.len() - 1,
    };
    let next_note = order[next_pos];
    let next_idx = next_note.index;
    let (pitch, vel) = (next_note.pitch, next_note.velocity);
    if extend {
        roll.selected_notes.insert(next_idx);
        roll.selected = Some(next_idx);
    } else {
        roll.set_single_selection(Some(next_idx));
    }
    if app.preferences().audition {
        roll.preview(app, pitch, vel);
    }
}

fn toggle_snap_shortcut(app: &mut Application, scene: Option<&dawsu_application::view::SceneSnapshot>) {
    let Some(s) = scene else { return };
    let mode = match s.snap_mode {
        "objects" => dawsu_editor::tempo::SnapMode::Objects,
        "relative" => dawsu_editor::tempo::SnapMode::GridRelative,
        _ => dawsu_editor::tempo::SnapMode::Grid,
    };
    app.set_snap_options(!s.snap, s.beats.max(1), s.divisor, mode);
}

fn cut_selected_notes(app: &mut Application, roll: &mut roll::Roll) {
    let indices = copy_selected_notes(roll);
    if let Some(track) = roll.track_id().filter(|_| !indices.is_empty()) {
        roll.clear_selection();
        roll.send(
            app,
            serde_json::json!({
                "kind": "delete_notes",
                "trackId": track,
                "noteIndices": indices
            }),
        );
    }
}

enum KeysEvent {
    Key { key: Key, physical: Key, pressed: bool, repeat: bool, modifiers: egui::Modifiers },
    Cut,
    Copy,
    Paste,
}

/// Releases held Musical Typing keys and live voices on key-up even when focus or pointer moved over a popup.
pub fn release_key_ups(ctx: &egui::Context, app: &mut Application, roll: &mut roll::Roll) {
    let ups: Vec<Key> = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key { key, physical_key, pressed: false, .. } => Some(physical_key.unwrap_or(*key)),
                _ => None,
            })
            .collect()
    });
    for physical in ups {
        if let Some(code) = keysounds::key_code(physical) {
            keysounds::typing_key_up(&mut roll.held, code);
        }
        roll.release_live_source(app, roll::HoldSource::Typing(physical));
    }
}

/// Commands of the normal key list (Preferences > Shortcuts) that run in Keysounds too, with the
/// key the user gave them. None of them changes a hitsound.
const SHARED: [&str; 14] = [
    "save",
    "open",
    "openFolder",
    "help",
    "stop",
    "first",
    "last",
    "playLocatorRange",
    "addBookmark",
    "removeBookmark",
    "previousBookmark",
    "nextBookmark",
    "jumpToTime",
    "copyOsuTimestamp",
];

/// The [`SHARED`] command a key press runs, if any.
fn shared_command(app: &Application, key: Key, modifiers: egui::Modifiers) -> Option<&'static str> {
    let pressed = crate::input::chord(key, modifiers)?.combination();
    SHARED.into_iter().find(|id| app.keymap().keys_of(id).contains(&pressed))
}

/// Whether this frame has a press of the Save key (holding it saves once).
pub fn save_pressed(ctx: &egui::Context, app: &Application) -> bool {
    ctx.input(|i| {
        i.events.iter().any(
            |e| matches!(e, egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } if shared_command(app, *key, *modifiers) == Some("save")),
        )
    })
}

/// Processes Keysounds keyboard shortcuts for the current frame.
pub fn handle(
    ctx: &egui::Context,
    app: &mut Application,
    roll: &mut roll::Roll,
    snap: &keysounds::SnapScene,
    scene: Option<&dawsu_application::view::SceneSnapshot>,
    browser_keys: bool,
) {
    let events: Vec<KeysEvent> = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key { key, physical_key, pressed, repeat, modifiers } => {
                    Some(KeysEvent::Key { key: *key, physical: physical_key.unwrap_or(*key), pressed: *pressed, repeat: *repeat, modifiers: *modifiers })
                }
                egui::Event::Cut => Some(KeysEvent::Cut),
                egui::Event::Copy => Some(KeysEvent::Copy),
                egui::Event::Paste(_) => Some(KeysEvent::Paste),
                _ => None,
            })
            .collect()
    });

    let mut seen_clip = [false; 3]; // Cut, Copy, Paste
    for ev in events {
        match ev {
            KeysEvent::Cut => {
                if !roll.has_active_stroke() && !seen_clip[0] {
                    seen_clip[0] = true;
                    cut_selected_notes(app, roll);
                }
                continue;
            }
            KeysEvent::Copy => {
                if !roll.has_active_stroke() && !seen_clip[1] {
                    seen_clip[1] = true;
                    copy_selected_notes(roll);
                }
                continue;
            }
            KeysEvent::Paste => {
                if !roll.has_active_stroke() && !seen_clip[2] {
                    seen_clip[2] = true;
                    paste_clipboard_notes(app, roll);
                }
                continue;
            }
            KeysEvent::Key { key, physical, pressed, repeat, modifiers: m } => {
                let code = keysounds::key_code(physical);
                if !pressed {
                    if let Some(code) = code {
                        keysounds::typing_key_up(&mut roll.held, code);
                    }
                    roll.release_live_source(app, roll::HoldSource::Typing(physical));
                    continue;
                }
                if m.alt && !m.ctrl && !m.mac_cmd && physical == Key::K {
                    roll.toggle_typing(app);
                    continue;
                }
                if let Some(code) = code.filter(|_| roll.typing.enabled)
                    && let Some(action) = keysounds::typing_key_down(&mut roll.typing, &mut roll.held, code, m.ctrl, m.mac_cmd, m.alt, repeat)
                {
                    match action {
                        keysounds::TypingAction::Off | keysounds::TypingAction::Octave(_) => roll.release_typing_holds(app),
                        keysounds::TypingAction::Note(pitch, velocity) => {
                            roll.press_live_note(app, roll::HoldSource::Typing(physical), pitch, velocity);
                        }
                        keysounds::TypingAction::Velocity(_) | keysounds::TypingAction::Repeat(..) => {}
                    }
                    continue;
                }
                // Escape priority (C2): cancel active stroke (preserving selection) -> close chords -> release typing/deselect.
                if key == Key::Escape {
                    if roll.cancel_active_stroke() {
                        continue;
                    }
                    if roll.chords_open {
                        roll.chords_open = false;
                        continue;
                    }
                    roll.release_typing_holds(app);
                    if roll.selected.is_some() || !roll.selected_notes.is_empty() {
                        roll.clear_selection();
                        continue;
                    }
                }
                // Suppress mutating shortcuts while a velocity handle, marquee, ramp, or roll drag is open (C2).
                if roll.has_active_stroke() {
                    continue;
                }
                if let Some(id) = shared_command(app, key, m) {
                    // A held key steps on through the bookmarks; everything else runs once.
                    if !repeat || matches!(id, "previousBookmark" | "nextBookmark") {
                        app.command(id);
                    }
                    continue;
                }
                let cmd = m.command || m.ctrl;
                if cmd && !m.alt {
                    let step_ms = snap.step_ms(app.position_ms()).round().max(1.0);
                    match key {
                        Key::A if !m.shift => roll.select_all_notes(),
                        Key::A if m.shift => roll.clear_selection(),
                        Key::X if !m.shift && !seen_clip[0] => {
                            seen_clip[0] = true;
                            cut_selected_notes(app, roll);
                        }
                        Key::C if !m.shift && !seen_clip[1] => {
                            seen_clip[1] = true;
                            copy_selected_notes(roll);
                        }
                        Key::V if !m.shift && !seen_clip[2] => {
                            seen_clip[2] = true;
                            paste_clipboard_notes(app, roll);
                        }
                        Key::D if !m.shift => duplicate_selected_notes(app, roll),
                        Key::Z if !m.shift => {
                            roll.send(app, serde_json::json!({ "kind": "undo" }));
                        }
                        Key::Y | Key::Z => {
                            roll.send(app, serde_json::json!({ "kind": "redo" }));
                        }
                        Key::ArrowUp if !m.shift => roll.zoom_rows(2.0),
                        Key::ArrowDown if !m.shift => roll.zoom_rows(-2.0),
                        Key::ArrowLeft if !m.shift => nudge_selected_notes(app, roll, -step_ms),
                        Key::ArrowRight if !m.shift => nudge_selected_notes(app, roll, step_ms),
                        _ => {}
                    }
                } else if m.alt && !cmd {
                    let step_ms = snap.step_ms(app.position_ms()).round().max(1.0);
                    match key {
                        Key::X if !m.shift => split_at_playhead(app, roll),
                        Key::ArrowUp => adjust_selected_velocities(app, roll, if m.shift { 1 } else { 5 }),
                        Key::ArrowDown => adjust_selected_velocities(app, roll, if m.shift { -1 } else { -5 }),
                        Key::ArrowLeft if !m.shift => nudge_selected_edges(app, roll, -step_ms, 0.0),
                        Key::ArrowRight if m.shift => nudge_selected_edges(app, roll, step_ms, 0.0),
                        Key::ArrowLeft if m.shift => nudge_selected_edges(app, roll, 0.0, -step_ms),
                        Key::ArrowRight if !m.shift => nudge_selected_edges(app, roll, 0.0, step_ms),
                        _ => {}
                    }
                } else if !cmd && !m.alt {
                    match key {
                        Key::ArrowUp => transpose_selected_notes(app, roll, if m.shift { 12 } else { 1 }),
                        Key::ArrowDown => transpose_selected_notes(app, roll, if m.shift { -12 } else { -1 }),
                        Key::ArrowLeft => step_note_selection(app, roll, -1, m.shift),
                        Key::ArrowRight => step_note_selection(app, roll, 1, m.shift),
                        Key::Space if !m.shift && !browser_keys => app.command("play"),
                        Key::Home if !m.shift => app.command("start"),
                        Key::L if !m.shift && !roll.typing.enabled => app.command("cycle"),
                        Key::Q if !m.shift && !roll.typing.enabled => quantize_notes_at_snap(app, roll, snap),
                        Key::J if !m.shift && !roll.typing.enabled => toggle_snap_shortcut(app, scene),
                        Key::G if !m.shift && !roll.typing.enabled => app.command("zoomOut"),
                        Key::H if !m.shift && !roll.typing.enabled => app.command("zoomIn"),
                        Key::Delete | Key::Backspace if !m.shift => {
                            let indices = roll.selected_indices();
                            if let Some(track) = roll.track_id().filter(|_| !indices.is_empty()) {
                                roll.clear_selection();
                                roll.send(
                                    app,
                                    serde_json::json!({
                                        "kind": "delete_notes",
                                        "trackId": track,
                                        "noteIndices": indices
                                    }),
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}
