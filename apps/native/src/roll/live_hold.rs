//! Held-note live sustain & Tap Recording capture for Keysounds typing keys, the floating piano
//! window, and the sidebar piano keys. Keeps notes sounding until explicit key/pointer release and
//! records actual held duration when Tap Record is armed during playback.

use crate::keysounds::{self as ks};
use dawsu_application::Application;
use eframe::egui;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Input origin holding a live Keysounds note down (`Typing`, `PianoWindow`, or `SidebarKey`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Ord, PartialOrd, Hash)]
pub enum HoldSource {
    Typing(egui::Key),
    PianoWindow(u8),
    SidebarKey(u8),
}

/// Active held note state, including Tap Recording start and farthest playhead seen while held.
#[derive(Clone, Copy, Debug)]
pub struct ActiveHold {
    pub track_id: u64,
    pub pitch: u8,
    pub velocity: u8,
    pub tap_start_ms: Option<f64>,
    pub tap_last_ms: f64,
}

/// Callback invoked whenever a held live note commits into the active track via Tap Recording.
pub(crate) type CommitNote = (u64, f64, u8);

/// True when any live input source currently holds `pitch` down.
pub fn is_pitch_held(holds: &BTreeMap<HoldSource, ActiveHold>, pitch: u8) -> bool {
    holds.values().any(|h| h.pitch == pitch)
}

/// Starts sustaining `pitch` from `source`, refcounting overlapping sources on the same pitch so
/// releasing one does not cut off another, and starting a live Tap Recording bar when armed.
pub fn press(app: &mut Application, holds: &mut BTreeMap<HoldSource, ActiveHold>, source: HoldSource, track_id: u64, pitch: u8, velocity: u8) {
    if holds.get(&source).is_some_and(|h| h.track_id == track_id && h.pitch == pitch) {
        return;
    }
    if holds.contains_key(&source) {
        let _ = release_source(app, holds, source);
    }
    let already_sounding = holds.values().any(|h| h.track_id == track_id && h.pitch == pitch);
    let tap_start_ms = ks::typed_note_records(app.tap_recording_armed(), app.is_playing(), Some(track_id)).then(|| app.position_ms().round().max(0.0));
    holds.insert(source, ActiveHold { track_id, pitch, velocity, tap_start_ms, tap_last_ms: tap_start_ms.unwrap_or(0.0) });
    if !already_sounding {
        let _ = ks::act(
            app,
            json!({
                "kind": "live_note_on",
                "trackId": track_id,
                "pitch": pitch,
                "velocity": velocity,
            }),
        );
    }
}

/// Releases `source`, sending `live_note_off` when no other source holds that pitch and returning
/// `(answer, committed)` if a Tap Recording bar finished and needs committing into the track.
pub fn release_source(app: &mut Application, holds: &mut BTreeMap<HoldSource, ActiveHold>, source: HoldSource) -> Option<(Result<Value, String>, CommitNote)> {
    let hold = holds.remove(&source)?;
    let still_sounding = holds.values().any(|h| h.track_id == hold.track_id && h.pitch == hold.pitch);
    if !still_sounding {
        let _ = ks::act(
            app,
            json!({
                "kind": "live_note_off",
                "trackId": hold.track_id,
                "pitch": hold.pitch,
            }),
        );
    }
    commit_tap_hold(app, hold)
}

/// Releases all active holds matching `predicate`, returning any Tap Recording add results.
pub fn release_matching(
    app: &mut Application,
    holds: &mut BTreeMap<HoldSource, ActiveHold>,
    mut predicate: impl FnMut(&HoldSource, &ActiveHold) -> bool,
) -> Vec<(Result<Value, String>, CommitNote)> {
    let keys: Vec<HoldSource> = holds.iter().filter(|(k, v)| predicate(k, v)).map(|(k, _)| *k).collect();
    let mut commits = Vec::new();
    for key in keys {
        if let Some(c) = release_source(app, holds, key) {
            commits.push(c);
        }
    }
    commits
}

/// Releases every held live note and flushes backend voices (`live_all_notes_off`).
pub fn release_all(app: &mut Application, holds: &mut BTreeMap<HoldSource, ActiveHold>) -> Vec<(Result<Value, String>, CommitNote)> {
    let keys: Vec<HoldSource> = holds.keys().copied().collect();
    let mut commits = Vec::new();
    for key in keys {
        if let Some(c) = release_source(app, holds, key) {
            commits.push(c);
        }
    }
    let _ = ks::act(app, json!({ "kind": "live_all_notes_off" }));
    commits
}

pub type TapCommits = Vec<(Result<Value, String>, CommitNote)>;

/// Advances in-flight Tap Recording bar end positions during playback and commits any in-flight tap
/// bars cleanly if playback stops or Tap Record is disarmed mid-hold. Also flushes everything on
/// mode exit or window focus loss so notes never stick.
pub fn sync_guard(app: &mut Application, holds: &mut BTreeMap<HoldSource, ActiveHold>, keys_mode: bool, focused: bool) -> (bool, TapCommits) {
    if !keys_mode || !focused {
        if holds.is_empty() {
            return (true, Vec::new());
        }
        return (true, release_all(app, holds));
    }
    if holds.is_empty() {
        return (false, Vec::new());
    }
    let playing = app.is_playing();
    let tap_armed = app.tap_recording_armed();
    let pos = app.position_ms().round().max(0.0);
    if playing && tap_armed {
        for hold in holds.values_mut() {
            if let Some(start) = hold.tap_start_ms
                && pos >= start
            {
                hold.tap_last_ms = hold.tap_last_ms.max(pos);
            }
        }
        return (false, Vec::new());
    }
    let mut commits = Vec::new();
    for hold in holds.values_mut() {
        if hold.tap_start_ms.is_some() {
            let ended = *hold;
            hold.tap_start_ms = None;
            if let Some(c) = commit_tap_hold(app, ended) {
                commits.push(c);
            }
        }
    }
    (false, commits)
}

/// Active growing Tap Recording preview notes on `track_id` (`(start_ms, end_ms, pitch, velocity)`).
pub fn active_tap_notes(holds: &BTreeMap<HoldSource, ActiveHold>, track_id: Option<u64>, live_pos_ms: f64) -> Vec<(f64, f64, u8, u8)> {
    let Some(track_id) = track_id else { return Vec::new() };
    let mut notes = Vec::new();
    for hold in holds.values() {
        if hold.track_id == track_id
            && let Some(start) = hold.tap_start_ms
        {
            let end = hold.tap_last_ms.max(live_pos_ms.round()).max(start + ks::NOTE_FLOOR_MS);
            notes.push((start, end, hold.pitch, hold.velocity));
        }
    }
    notes
}

fn commit_tap_hold(app: &mut Application, hold: ActiveHold) -> Option<(Result<Value, String>, CommitNote)> {
    let start_ms = hold.tap_start_ms?;
    let current = if app.is_playing() { app.position_ms().round() } else { hold.tap_last_ms };
    let pos = if current >= start_ms { current } else { hold.tap_last_ms };
    let end_ms = pos.max(hold.tap_last_ms).max(start_ms + ks::NOTE_FLOOR_MS);
    let answer = app.keysounds_action(&json!({
        "kind": "add_note",
        "trackId": hold.track_id,
        "startMs": start_ms,
        "endMs": end_ms,
        "pitch": hold.pitch,
        "velocity": hold.velocity,
    }));
    Some((answer, (hold.track_id, start_ms, hold.pitch)))
}
