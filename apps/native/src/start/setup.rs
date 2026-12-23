//! The setup steps at the bottom of the song list: audio, Songs folder, shortcuts, first map.

/// One setup checklist step: id, label, done, state, detail, the action it runs.
pub struct Step {
    pub id: &'static str,
    pub label: &'static str,
    pub done: bool,
    pub state: String,
    pub detail: String,
    pub action: &'static str,
}

/// What the checklist reads.
pub struct Setup<'a> {
    pub output_device: &'a str,
    pub songs_folder: &'a str,
    pub key_preset: &'a str,
    pub first_launch: bool,
    pub recent: usize,
    pub has_document: bool,
    pub practice_tried: bool,
}

/// `setupChecklistState`: the four steps, and whether the list shows (not dismissed, not all done).
pub fn setup_checklist(setup: &Setup<'_>, dismissed: bool) -> (bool, usize, Vec<Step>) {
    let device = setup.output_device.trim();
    let audio = !device.is_empty() && device.to_lowercase() != "audio unavailable";
    let songs = !setup.songs_folder.trim().is_empty();
    let keys = !setup.key_preset.is_empty() && !setup.first_launch;
    let first = setup.recent > 0 || setup.has_document || setup.practice_tried;
    let steps = vec![
        Step {
            id: "audio",
            label: "Audio",
            done: audio,
            state: (if audio { "Ready" } else { "Set output" }).into(),
            detail: if audio { format!("Output: {}", setup.output_device) } else { "Choose an audio output device".into() },
            action: "audio",
        },
        Step {
            id: "songs-folder",
            label: "Songs folder",
            done: songs,
            state: (if songs { "Set" } else { "Choose" }).into(),
            detail: if songs { format!("Songs: {}", setup.songs_folder) } else { "Point to your osu! Songs folder".into() },
            action: "folders",
        },
        Step {
            id: "shortcut-style",
            label: "Shortcuts",
            done: keys,
            state: if keys { setup.key_preset.to_string() } else { "Choose".into() },
            detail: if keys { format!("Preset: {}", setup.key_preset) } else { "Pick osu! or DAW-like keys".into() },
            action: "shortcuts",
        },
        Step {
            id: "first-map",
            label: "First map",
            done: first,
            state: (if first { "Ready" } else { "Try practice" }).into(),
            detail: (if first { "Map opened" } else { "Open a map or try the bundled practice mapset" }).into(),
            action: "tryPractice",
        },
    ];
    let done = steps.iter().filter(|s| s.done).count();
    (!dismissed && done < steps.len(), done, steps)
}
