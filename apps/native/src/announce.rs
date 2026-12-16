//! The toast a finished write gets (Tauri `announceWrite` in `ui/src/editor/ipc.js`): Save and the
//! Export window's write run in the background and finish in a later frame, so the status they
//! leave is read each frame and told once.

/// What a frame's view says about writing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub status: String,
    pub error: bool,
    pub dirty: bool,
    pub has_map: bool,
    /// The open difficulty is osu!lazer's external-edit copy (`isLazerExternalEdit`).
    pub lazer: bool,
    pub remind_reload: bool,
}

/// The view seen last and the write message told last.
#[derive(Default)]
pub struct Seen {
    before: View,
    announced: Option<String>,
}

/// The toast for a write that just finished, as (title, body); none when there is nothing new.
pub fn announce(before: &View, after: &View, announced: &mut Option<String>) -> Option<(&'static str, String)> {
    let status = after.status.as_str();
    let title = if starts_word(status, "Saved") {
        "Saved"
    } else if wrote_reviewed(status) {
        "Files written"
    } else if exported_hitsound_only(status) {
        "Hitsound-only export written"
    } else if exported_osz(status) {
        "Exported .osz"
    } else {
        *announced = None;
        return None;
    };
    if !before.has_map || after.error {
        return None;
    }
    // The same message again is news only when the map became saved with it (a second Save).
    if announced.as_deref() == Some(status) && !(before.dirty && !after.dirty) {
        return None;
    }
    *announced = Some(status.to_string());
    if title == "Saved" && after.lazer {
        return Some(("Saved to osu!lazer", format!("{status} Click Finish in osu!lazer to apply your changes.")));
    }
    if title == "Saved" && after.remind_reload {
        return Some((title, format!("{status} Check for unsaved work in osu! before reloading with Ctrl+L.")));
    }
    Some((title, status.to_string()))
}

/// Toast tone for a write announcement: `"warning"` when an `.osz` exceeds the Bancho limit, else `"success"`.
pub fn toast_tone(title: &str, body: &str) -> &'static str {
    if title == "Exported .osz" && body.contains("over limit") { "warning" } else { "success" }
}

impl Seen {
    /// Reads this frame's view and queues the toast it calls for.
    /// Returns `true` when a difficulty Save just finished cleanly.
    pub fn frame(&mut self, now: View) -> bool {
        let mut saved = false;
        if let Some((title, body)) = announce(&self.before, &now, &mut self.announced) {
            saved = matches!(title, "Saved" | "Saved to osu!lazer");
            let tone = toast_tone(title, &body);
            crate::toasts::show(crate::toasts::Input { tone, title: title.into(), body, ..Default::default() });
        }
        self.before = now;
        saved
    }
}

/// `/^Saved\b/`.
fn starts_word(status: &str, word: &str) -> bool {
    status.strip_prefix(word).is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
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

/// `/^Exported \d+ hitsound-only file\(s\)/`.
fn exported_hitsound_only(status: &str) -> bool {
    let Some(rest) = status.strip_prefix("Exported ") else { return false };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && rest[digits..].starts_with(" hitsound-only file(s)")
}

/// `/^Exported .+\.osz\b/i`.
fn exported_osz(status: &str) -> bool {
    status.strip_prefix("Exported ").is_some_and(|rest| rest.to_ascii_lowercase().contains(".osz"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reload_preference_only_adds_a_manual_reminder() {
        let saved = View { remind_reload: true, ..view("Saved with backup", false) };
        let (_, body) = announce(&view("", true), &saved, &mut None).unwrap();
        assert!(body.contains("Ctrl+L"));
        let lazer = View { lazer: true, ..saved };
        let (_, body) = announce(&view("", true), &lazer, &mut None).unwrap();
        assert!(!body.contains("Ctrl+L"));
        assert!(body.contains("Finish"));
    }

    fn view(status: &str, dirty: bool) -> View {
        View { status: status.into(), dirty, has_map: true, ..View::default() }
    }

    /// A Save is told once; the same status again only when the map became saved again; another
    /// status forgets it; an error or no map before tells nothing.
    #[test]
    fn a_write_is_told_once() {
        let mut told = None;
        let dirty = view("Difficulty loaded", true);
        let saved = view("Saved Song [Hard].osu.", false);
        assert_eq!(announce(&dirty, &saved, &mut told), Some(("Saved", "Saved Song [Hard].osu.".into())));
        assert_eq!(announce(&saved, &saved, &mut told), None);
        assert_eq!(announce(&dirty, &saved, &mut told), Some(("Saved", "Saved Song [Hard].osu.".into())), "a second Save");
        assert_eq!(announce(&saved, &view("Ready", false), &mut told), None);
        assert_eq!(told, None);
        assert_eq!(announce(&dirty, &View { error: true, ..saved.clone() }, &mut told), None);
        assert_eq!(announce(&View { has_map: false, ..dirty.clone() }, &saved, &mut told), None);
    }

    #[test]
    fn writes_are_named_by_their_status() {
        let mut told = None;
        let before = view("", true);
        assert_eq!(announce(&before, &view("Wrote 3 reviewed files.", false), &mut told).map(|t| t.0), Some("Files written"));
        assert_eq!(announce(&before, &view("Wrote 1 reviewed file", false), &mut told).map(|t| t.0), Some("Files written"));
        assert_eq!(announce(&before, &view("Exported 2 hitsound-only file(s) to x", false), &mut told).map(|t| t.0), Some("Hitsound-only export written"));
        assert_eq!(announce(&before, &view("Exported Artist - Song.osz (1.2 MB)", false), &mut told).map(|t| t.0), Some("Exported .osz"));
        assert_eq!(toast_tone("Exported .osz", "Exported Song.osz (12.0 MB / 20.0 MB Bancho limit)"), "success");
        assert_eq!(toast_tone("Exported .osz", "Exported Song.osz (25.0 MB / 20.0 MB Bancho limit — over limit)"), "warning");
        assert_eq!(announce(&before, &view("Savedgame", false), &mut told), None);
        assert_eq!(announce(&before, &view("Wrote files", false), &mut told), None);
        let lazer = View { lazer: true, ..view("Saved x.", false) };
        assert_eq!(announce(&before, &lazer, &mut told), Some(("Saved to osu!lazer", "Saved x. Click Finish in osu!lazer to apply your changes.".into())));
    }
}
