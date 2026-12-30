//! Beatmap notifications follow confirmed writes. Other outputs keep their own messages.
use dawsu_application::{Application, BeatmapSaveOutcome};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    status: String,
    error: bool,
    open: Option<u64>,
    beatmap_save_revision: u64,
    output_save_revision: u64,
    outcome: Option<BeatmapSaveOutcome>,
    lazer: bool,
    remind_reload: bool,
    /// The Export that left the open difficulty unsaved.
    unsaved_after: Option<u64>,
}

impl View {
    pub fn from_app(app: &Application) -> Self {
        Self {
            status: app.status().to_owned(),
            error: app.error().is_some(),
            // The open counter survives saves, unlike document_generation.
            open: app.document().map(|_| app.sound_set_prompt_open()),
            beatmap_save_revision: app.beatmap_save_revision(),
            output_save_revision: app.output_save_revision(),
            outcome: app.beatmap_save_outcome().cloned(),
            lazer: app.document().is_some_and(|d| dawsu_application::osu_link::is_lazer_external_edit_path(&d.path)),
            remind_reload: app.preferences().reload_osu_after_save,
            unsaved_after: app.unsaved_after_export().map(|unsaved| unsaved.write_id),
        }
    }
}

#[derive(Default)]
pub struct Seen {
    before: View,
}

impl Seen {
    fn observe(&mut self, now: View) -> Option<(&'static str, String)> {
        let before = std::mem::replace(&mut self.before, now);
        let after = &self.before;
        if after.open.is_none() || before.open != after.open || after.error {
            return None;
        }
        if before.beatmap_save_revision != after.beatmap_save_revision {
            let BeatmapSaveOutcome::Clean(summary) = after.outcome.as_ref()? else {
                return None;
            };
            if after.lazer {
                return Some(("Saved to osu!lazer", format!("{summary} Click Finish in osu!lazer to apply your changes.")));
            }
            if after.remind_reload {
                return Some(("Saved", format!("{summary} Check for unsaved work in osu! before reloading with Ctrl+L.")));
            }
            return Some(("Saved", summary.clone()));
        }
        if before.status == after.status && before.output_save_revision == after.output_save_revision {
            return None;
        }
        output_announcement(&after.status)
    }

    pub fn frame(&mut self, now: View) {
        // Only the message of the write that just finished can offer the Save.
        let saves_after = now.unsaved_after.filter(|_| now.unsaved_after != self.before.unsaved_after);
        if let Some((title, body)) = self.observe(now) {
            let tone = toast_tone(title, &body);
            crate::toasts::show(crate::toasts::Input { tone, title: title.into(), body, saves_after, about_map: saves_after.is_some(), ..Default::default() });
        }
    }
}

fn output_announcement(status: &str) -> Option<(&'static str, String)> {
    // Sound sets and drum maps already announce in their own dialogs.
    let title = if ["Saved Keysound project", "Saved a copy of the keysounds: ", "Saved edited WAV to ", "Saved master volume curve "]
        .iter()
        .any(|prefix| status.starts_with(prefix))
    {
        "Saved"
    } else if status.starts_with("Saved Drum Kit ") || status.starts_with("Loaded Drum Kit ") {
        "Drum Kit"
    } else if wrote_reviewed(status) {
        "Files written"
    } else if status.starts_with("Exported to ") {
        "Exported"
    } else if status.starts_with("Nothing new to export.") {
        "Already up to date"
    } else if exported_hitsound_only(status) {
        "Hitsound-only export written"
    } else if exported_osz(status) {
        "Exported .osz"
    } else {
        return None;
    };
    Some((title, status.to_owned()))
}

/// Toast tone for a write announcement: `"warning"` when an `.osz` exceeds the Bancho limit or an
/// Export left something out, else `"success"`.
pub fn toast_tone(title: &str, body: &str) -> &'static str {
    // An .osz is named after the song, so only what comes after its size counts.
    let notes = if title == "Exported .osz" { body.rsplit_once("Bancho limit").map_or("", |(_, notes)| notes) } else { body };
    let left_out = ["the sound the map had", "not in [Hitsounds]", " skipped,", "Open Export once", "no Level curves"].iter().any(|part| notes.contains(part));
    if title == "Exported .osz" && notes.contains("over limit") || title != "Saved" && left_out { "warning" } else { "success" }
}

/// `/^Wrote \d+ reviewed files?\b/`.
fn wrote_reviewed(status: &str) -> bool {
    let Some(rest) = status.strip_prefix("Wrote ") else { return false };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && {
        let rest = &rest[digits..];
        let rest = rest.strip_prefix(" reviewed file").unwrap_or("x");
        let rest = rest.strip_prefix('s').unwrap_or(rest);
        !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_')
    }
}

/// `/^Exported \d+ hitsound-only files?/`.
fn exported_hitsound_only(status: &str) -> bool {
    let Some(rest) = status.strip_prefix("Exported ") else { return false };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && rest[digits..].starts_with(" hitsound-only file")
}

/// `/^Exported .+\.osz\b/i`.
fn exported_osz(status: &str) -> bool {
    status.strip_prefix("Exported ").is_some_and(|rest| rest.to_ascii_lowercase().contains(".osz"))
}

pub(crate) fn poll(app: &mut Application, start: &mut crate::start::Start, toasts: &mut crate::toasts::Stack) {
    app.poll();
    if app.take_created_difficulty() {
        start.home = false;
        start.difficulty_created(app);
    }
    if app.take_audio_disconnect() {
        crate::toasts::show(crate::toasts::Input {
            tone: "warning",
            title: "Audio output disconnected".into(),
            body: "Reconnect your device or choose another device in Settings > Audio output.".into(),
            ..Default::default()
        });
    }
    let opened = app.take_opened();
    start.poll_project_offer(app, opened.is_some());
    if let Some(note) = opened {
        toasts.close_about_map();
        if let Some(note) = note {
            let (title, body) = (note.title, note.body);
            crate::toasts::show(crate::toasts::Input { tone: "warning", title, body, sticky: true, about_map: true, ..Default::default() });
        }
    }
    toasts.follow_export(app);
    show_notices(app);
}

pub(crate) fn show_notices(app: &mut Application) {
    for note in app.take_notices() {
        let tone = match note.title.as_str() {
            "Some hits were skipped" => "warning",
            _ if note.stays => "warning",
            dawsu_application::NOTHING_RECORDED => "info",
            _ => "success",
        };
        let (title, body) = (note.title, note.body);
        crate::toasts::show(crate::toasts::Input { tone, title, body, sticky: note.stays, about_map: true, ..Default::default() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn view(revision: u64) -> View {
        View {
            open: Some(1),
            beatmap_save_revision: revision,
            outcome: Some(BeatmapSaveOutcome::Clean("Saved with backup".into())),
            remind_reload: true,
            status: "Opening next difficulty".into(),
            ..Default::default()
        }
    }

    #[test]
    fn t9_keysound_save_does_not_prompt_reload() {
        let mut seen = Seen::default();
        seen.observe(view(0));
        for status in [
            "Saved Keysound project.",
            "Saved Keysound project (x.dawsuks).",
            "Saved a copy of the keysounds: x.dawsuks",
            "Saved edited WAV to x.wav",
            "Saved master volume curve (2 points).",
        ] {
            let after = View { status: status.into(), lazer: true, ..view(0) };
            assert_eq!(seen.observe(after.clone()), Some(("Saved", status.into())));
            assert_eq!(seen.observe(after), None);
        }
        for status in [
            "Saved with backup",
            "Saved drum map to x",
            "Saved hit x",
            "Saved the earlier revision. Newer edits are still open.",
            "Save did not complete; edits kept",
        ] {
            assert_eq!(seen.observe(View { status: status.into(), ..view(0) }), None);
        }
    }

    #[test]
    fn identical_output_saves_announce_once_per_write_without_reload() {
        for status in ["Saved Keysound project.", "Saved edited WAV to x.wav", "Saved master volume curve (2 point(s))."] {
            let mut seen = Seen::default();
            seen.observe(view(0));
            for output_save_revision in 1..=2 {
                let after = View { status: status.into(), output_save_revision, lazer: true, ..view(0) };
                assert_eq!(seen.observe(after.clone()), Some(("Saved", status.into())));
                assert_eq!(seen.observe(after), None);
            }
        }
    }

    #[test]
    fn confirmed_writes_only_once_even_with_identical_status_and_pending_open() {
        let mut seen = Seen::default();
        assert_eq!(seen.observe(view(1)), None);
        for revision in 2..=3 {
            let (_, body) = seen.observe(view(revision)).unwrap();
            assert!(body.starts_with("Saved with backup") && body.contains("Ctrl+L"));
            assert_eq!(seen.observe(view(revision)), None);
        }
        let (title, body) = seen.observe(View { lazer: true, ..view(4) }).unwrap();
        assert_eq!(title, "Saved to osu!lazer");
        assert!(body.contains("Finish") && !body.contains("Ctrl+L"));
        assert_eq!(seen.observe(View { remind_reload: false, ..view(5) }), Some(("Saved", "Saved with backup".into())));
    }

    #[test]
    fn warnings_errors_and_switches_are_consumed_without_replay() {
        let mut seen = Seen::default();
        seen.observe(view(0));
        for revision in 1..=4 {
            let mut now = view(revision);
            now.error = revision != 3;
            if revision != 1 {
                now.outcome = Some(BeatmapSaveOutcome::Warning("Difficulty saved.".into()));
            }
            assert_eq!(seen.observe(now.clone()), None);
            now.error = false;
            assert_eq!(seen.observe(now), None);
        }
        assert!(seen.observe(view(5)).is_some());
        let switched = View { open: Some(2), ..view(6) };
        assert_eq!(seen.observe(switched.clone()), None);
        assert_eq!(seen.observe(switched), None);
    }

    #[test]
    fn writes_are_named_by_their_status() {
        assert_eq!(output_announcement("Wrote 3 reviewed files.").map(|t| t.0), Some("Files written"));
        assert_eq!(output_announcement("Wrote 1 reviewed file").map(|t| t.0), Some("Files written"));
        assert_eq!(output_announcement("Exported 2 hitsound-only files to x").map(|t| t.0), Some("Hitsound-only export written"));
        assert_eq!(output_announcement("Exported 1 hitsound-only file to x").map(|t| t.0), Some("Hitsound-only export written"));
        assert_eq!(output_announcement("Exported Artist - Song.osz (1.2 MB)").map(|t| t.0), Some("Exported .osz"));
        assert_eq!(toast_tone("Exported .osz", "Exported Song.osz (12.0 MB / 20.0 MB Bancho limit)"), "success");
        assert_eq!(toast_tone("Exported .osz", "Exported Song.osz (25.0 MB / 20.0 MB Bancho limit — over limit)"), "warning");
        assert_eq!(output_announcement("Savedgame"), None);
        assert_eq!(output_announcement("Wrote files"), None);
    }
}
