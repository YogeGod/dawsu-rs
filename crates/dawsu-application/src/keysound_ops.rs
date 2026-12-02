//! Focused Keysounds editing and audio helpers extracted from `keysound_session.rs`
//! to respect the workspace non-test LOC cap.

use crate::Application;
use dawsu_audio::{AudioClip, STRIP_HITSOUNDS, ScheduledSound};
use dawsu_keysounding::{KeysoundDocument, KeysoundNote};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

/// Returns whether `track_id` is audible under current Mute and Solo rules.
pub(crate) fn is_track_audible(doc: &KeysoundDocument, track_id: u64) -> bool {
    let Some(track) = doc.tracks.iter().find(|t| t.id == track_id) else {
        return false;
    };
    if track.muted {
        return false;
    }
    let any_solo = doc.tracks.iter().any(|t| t.solo);
    !any_solo || track.solo
}

/// Synchronizes live audition voices, pending preview channels, and transport playback after a
/// keysound document mutation (especially Mute/Solo toggles, undo/redo, and track deletion).
pub(crate) fn on_document_changed(app: &mut Application, stop_voices: bool) {
    if stop_voices {
        app.async_jobs.keysounds_preview_rx = None;
        if let Some(audio) = app.audio.as_ref() {
            audio.stop_auditions();
        }
    }
    if stop_voices || app.keysounds_playback {
        app.sync_audio();
    }
}

/// Builds scheduled transport playback cues for all audible, non-muted keysound notes when
/// Keysounds playback is active. Uses purely non-blocking cached synthesis (never disk/VST3 I/O).
/// Synthesizes full-velocity normalized clips keyed by `(pitch, dur_bucket)` and applies note
/// velocity once via `ScheduledSound::gain` as one-shots (`end_ms: None`, never looped).
pub(crate) fn scheduled_keysound_cues(app: &Application) -> Vec<ScheduledSound> {
    if !app.keysounds_playback {
        return Vec::new();
    }
    let mut cache: HashMap<(u8, u32), Arc<AudioClip>> = HashMap::new();
    let mut cues = Vec::new();
    for track in &app.keysounds.document.tracks {
        if !is_track_audible(&app.keysounds.document, track.id) {
            continue;
        }
        for note in &track.notes {
            if note.muted || !note.start_ms.is_finite() || !note.end_ms.is_finite() {
                continue;
            }
            let start_ms = note.start_ms.max(0.0);
            let dur_ms = (note.end_ms - start_ms).clamp(40.0, 2000.0);
            let dur_bucket = ((dur_ms / 25.0).round() as u32).max(2) * 25;
            let clip = cache
                .entry((note.pitch, dur_bucket))
                .or_insert_with(|| {
                    crate::keysound_session::synth_note_clip(
                        note.pitch,
                        127,
                        f64::from(dur_bucket),
                    )
                })
                .clone();
            let gain = (f32::from(note.velocity) / 127.0).clamp(0.05, 1.0) * 0.8;
            cues.push(ScheduledSound {
                at_ms: start_ms,
                end_ms: None,
                clip,
                gain,
                strip_id: STRIP_HITSOUNDS,
            });
        }
    }
    cues
}

impl Application {
    /// Enables or disables live Keysounds transport playback (synced with the native Keysounds
    /// mode toggle). Resyncs scheduled audio immediately and stops lingering preview voices on exit.
    pub fn set_keysounds_playback(&mut self, enabled: bool) {
        if self.keysounds_playback == enabled {
            return;
        }
        self.keysounds_playback = enabled;
        if !enabled {
            self.async_jobs.keysounds_preview_rx = None;
            if let Some(audio) = self.audio.as_ref() {
                audio.stop_auditions();
            }
        }
        self.sync_audio();
    }
}

/// Appends a batch of notes to `track_id` in one undo step (`add_notes`), used by Keysounds
/// Paste (`Ctrl+V`) and Duplicate (`Ctrl+D`).
pub(crate) fn add_notes(app: &mut Application, track_id: Option<u64>, payload: &Value) -> Result<(), String> {
    let id = track_id.ok_or("Missing trackId")?;
    let items = payload
        .get("notes")
        .and_then(|v| v.as_array())
        .ok_or("Missing notes")?;
    let track = app
        .keysounds
        .document
        .tracks
        .iter_mut()
        .find(|t| t.id == id)
        .ok_or("Keysound track not found")?;
    for item in items {
        let start_ms = item
            .get("startMs")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
            .max(0.0);
        let end_ms = item
            .get("endMs")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
            .unwrap_or(start_ms + 200.0)
            .max(start_ms + 20.0);
        let pitch = item.get("pitch").and_then(|v| v.as_u64()).unwrap_or(60).min(127) as u8;
        let velocity = item
            .get("velocity")
            .and_then(|v| v.as_u64())
            .unwrap_or(100)
            .clamp(1, 127) as u8;
        track.notes.push(KeysoundNote::new(start_ms, end_ms, pitch, velocity));
    }
    track.sort_notes();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use serde_json::json;

    #[test]
    fn keysound_playback_cues_and_pending_previews_honor_mute_and_solo() {
        let scratch = Scratch::new("keysound-ops-solo-mute-playback");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.set_keysounds_playback(true);

        let r1 = app.keysounds_action(&json!({ "kind": "add_track", "name": "Lead" })).unwrap();
        let t1 = r1["activeTrackId"].as_u64().unwrap();
        let r2 = app.keysounds_action(&json!({ "kind": "add_track", "name": "Bass" })).unwrap();
        let t2 = r2["activeTrackId"].as_u64().unwrap();
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": t1, "startMs": 500.0, "endMs": 800.0, "pitch": 60, "velocity": 100
        }))
        .unwrap();
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": t2, "startMs": 1000.0, "endMs": 1300.0, "pitch": 48, "velocity": 100
        }))
        .unwrap();

        // Both tracks audible -> 2 scheduled playback cues.
        assert_eq!(scheduled_keysound_cues(&app).len(), 2);

        // Mute Track 1 -> cancels pending preview & drops Track 1 from scheduled cues.
        let (tx, rx) = std::sync::mpsc::channel();
        app.async_jobs.keysounds_preview_rx = Some(rx);
        let _ = tx.send((Some(t1), crate::keysound_session::synth_note_clip(60, 100, 120.0), 0.8));
        app.keysounds_action(&json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
        assert!(app.async_jobs.keysounds_preview_rx.is_none(), "toggle_mute must drop stale preview channel");
        let cues_muted = scheduled_keysound_cues(&app);
        assert_eq!(cues_muted.len(), 1);
        assert!((cues_muted[0].at_ms - 1000.0).abs() < 1e-6);

        // Unmute Track 1, then Solo Track 1 -> only Track 1 plays; Track 2 is excluded.
        app.keysounds_action(&json!({ "kind": "toggle_mute", "trackId": t1 })).unwrap();
        app.keysounds_action(&json!({ "kind": "toggle_solo", "trackId": t1 })).unwrap();
        let cues_solo = scheduled_keysound_cues(&app);
        assert_eq!(cues_solo.len(), 1);
        assert!((cues_solo[0].at_ms - 500.0).abs() < 1e-6);

        // Undo solo -> both tracks audible again.
        app.keysounds_action(&json!({ "kind": "undo" })).unwrap();
        assert_eq!(scheduled_keysound_cues(&app).len(), 2);

        // Turning Keysounds playback off removes keysound cues from transport playback.
        app.set_keysounds_playback(false);
        assert!(scheduled_keysound_cues(&app).is_empty());
    }

    #[test]
    fn scheduled_keysound_cues_play_one_shot_and_scale_velocity_linearly() {
        let scratch = Scratch::new("keysound-ops-one-shot-linear-vel");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.set_keysounds_playback(true);
        let r = app.keysounds_action(&json!({ "kind": "add_track", "name": "Piano" })).unwrap();
        let tid = r["activeTrackId"].as_u64().unwrap();
        // Duration 112 ms rounds to 100 ms bucket: end_ms must be None so Mixer never loops the clip.
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": tid, "startMs": 100.0, "endMs": 212.0, "pitch": 60, "velocity": 64
        }))
        .unwrap();
        app.keysounds_action(&json!({
            "kind": "add_note", "trackId": tid, "startMs": 300.0, "endMs": 412.0, "pitch": 60, "velocity": 127
        }))
        .unwrap();

        let cues = scheduled_keysound_cues(&app);
        assert_eq!(cues.len(), 2);
        assert!(cues.iter().all(|c| c.end_ms.is_none()), "keysound cues must be one-shots, not looped slides");
        assert!(Arc::ptr_eq(&cues[0].clip, &cues[1].clip), "same (pitch, dur_bucket) must reuse cached clip");
        let peak_soft = cues[0].clip.samples.iter().fold(0.0f32, |m, &s| m.max(s.abs())) * cues[0].gain;
        let peak_loud = cues[1].clip.samples.iter().fold(0.0f32, |m, &s| m.max(s.abs())) * cues[1].gain;
        let ratio = peak_soft / peak_loud;
        assert!(
            (ratio - (64.0 / 127.0)).abs() < 0.02,
            "velocity scaling must be linear (expected ~{:.3}, got {ratio:.3})",
            64.0 / 127.0
        );
    }
}
