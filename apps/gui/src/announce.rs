//! Beatmap notifications follow confirmed writes. Other outputs keep their own messages.
use dawsu_application::{Application, BeatmapSaveOutcome};

const EXPORTED: &str = "Exported to ";
/// Ends the message of a Save into the map.
pub(crate) const RELOAD_REMINDER: &str = "Check for unsaved work in osu! before reloading with Ctrl+L.";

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
            let title = if summary.starts_with(EXPORTED) { "Exported" } else { "Saved" };
            if after.remind_reload {
                return Some((title, format!("{summary} {RELOAD_REMINDER}")));
            }
            return Some((title, summary.clone()));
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
    } else if status.starts_with(EXPORTED) {
        "Exported"
    } else if status.starts_with("Nothing new to export.") && status.contains(" Saved [") {
        "Saved"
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
    let left_out = [
        "the sound the map had",
        "not in [Hitsounds]",
        " skipped,",
        "Open Export once",
        "no Level curves",
        "] is not saved: ",
        "newer edits that are not saved",
        "clean-up stopped: ",
        "Then it stopped: ",
    ]
    .iter()
    .any(|part| notes.contains(part));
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
#[path = "../../../tests/apps/gui/unit/announce.rs"]
mod tests;
