//! Static menu bar structure (top-level menus, submenus, separators, and command-catalogue IDs)
//! for `dawsu-native`.

/// One menu row: a separator, an item (optionally naming a catalogue command), or a nested submenu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    Separator,
    Item { id: &'static str, label: &'static str, command: Option<&'static str> },
    Submenu { label: &'static str, rows: &'static [Row] },
}

/// Flattened leaf menu item returned by [`iter_items`].
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuItem {
    pub id: &'static str,
    pub label: &'static str,
    pub command: Option<&'static str>,
}

/// Recursively collects every leaf `Row::Item` under `rows`, descending through `Row::Submenu`.
#[cfg(test)]
pub fn iter_items(rows: &'static [Row]) -> Vec<MenuItem> {
    fn walk(rows: &'static [Row], out: &mut Vec<MenuItem>) {
        for row in rows {
            match *row {
                Row::Separator => {}
                Row::Item { id, label, command } => out.push(MenuItem { id, label, command }),
                Row::Submenu { rows, .. } => walk(rows, out),
            }
        }
    }
    let mut out = Vec::new();
    walk(rows, &mut out);
    out
}

/// Recursively checks whether `rows` (including nested submenus) contains a leaf bound to `command_id`.
pub fn contains_command(rows: &[Row], command_id: &str) -> bool {
    rows.iter().any(|row| match *row {
        Row::Separator => false,
        Row::Item { command: Some(c), .. } => c == command_id,
        Row::Item { command: None, .. } => false,
        Row::Submenu { rows, .. } => contains_command(rows, command_id),
    })
}

/// Hover text for rows whose label alone does not say enough.
pub const HOVER: [(&str, &str); 2] = [
    ("skinSoundsOnly", "Plays default skin sounds, like osu!'s 'Ignore beatmap hitsounds'. Saved files do not change."),
    ("defaultHitsoundMode", "Restricts editing to osu!'s 12 built-in skin sounds with zero custom mixes, and switches Volume to Line mode."),
];

pub const MENUS: [(&str, &[Row]); 6] = [
    (
        "File",
        &[
            Row::Item { id: "openMap", label: "Open map…", command: Some("open") },
            Row::Item { id: "openFromOsu", label: "Open from osu!", command: None },
            Row::Submenu {
                label: "Import",
                rows: &[
                    Row::Item { id: "importOsz", label: "Import .osz…", command: Some("importOsz") },
                    Row::Item { id: "importMidi", label: "Import MIDI…", command: None },
                    Row::Item { id: "importManiaHitsounds", label: "Import mania hitsounds…", command: None },
                    Row::Item { id: "openKeysoundProject", label: "Open keysound project…", command: None },
                ],
            },
            Row::Item { id: "openFolder", label: "Open map folder", command: Some("openFolder") },
            Row::Separator,
            Row::Item { id: "save", label: "Save", command: Some("save") },
            Row::Item { id: "saveProjectAs", label: "Save project as…", command: None },
            Row::Item { id: "saveKeysoundProject", label: "Save keysound project", command: None },
            Row::Item { id: "saveKeysoundsAs", label: "Save keysounds as…", command: None },
            Row::Item { id: "reloadInOsu", label: "Reload in osu!", command: None },
            Row::Item { id: "export", label: "Export…", command: None },
            // Only while a project is open.
            Row::Item { id: "exportToOsu", label: "Export to osu!…", command: None },
            Row::Submenu {
                label: "Export more",
                rows: &[
                    Row::Item { id: "exportOsz", label: "Export .osz…", command: Some("exportOsz") },
                    Row::Item { id: "exportMidi", label: "Export MIDI…", command: None },
                ],
            },
            Row::Submenu {
                label: "Backups & Revert",
                rows: &[
                    Row::Item { id: "revert", label: "Revert to saved…", command: Some("revert") },
                    Row::Item { id: "revertOriginal", label: "Revert mapset to original…", command: None },
                    Row::Item { id: "undoRevert", label: "Undo revert", command: None },
                ],
            },
            Row::Separator,
            Row::Item { id: "startScreen", label: "Start screen", command: None },
            Row::Item { id: "folders", label: "Folders…", command: None },
            Row::Separator,
            Row::Item { id: "preferences", label: "Preferences…", command: None },
        ],
    ),
    (
        "Edit",
        &[
            Row::Item { id: "undo", label: "Undo", command: Some("undo") },
            Row::Item { id: "redo", label: "Redo", command: Some("redo") },
            Row::Separator,
            Row::Item { id: "cut", label: "Cut", command: Some("cut") },
            Row::Item { id: "copy", label: "Copy", command: Some("copy") },
            Row::Item { id: "paste", label: "Paste at playhead", command: Some("paste") },
            Row::Item { id: "duplicate", label: "Duplicate", command: Some("duplicate") },
            Row::Item { id: "delete", label: "Delete", command: Some("delete") },
            Row::Item { id: "selectAll", label: "Select all", command: Some("selectAll") },
            Row::Separator,
            Row::Item { id: "jumpToTime", label: "Jump to time…", command: Some("jumpToTime") },
            Row::Item { id: "copyOsuTimestamp", label: "Copy osu! timestamp", command: Some("copyOsuTimestamp") },
            Row::Separator,
            Row::Item { id: "quantize", label: "Quantize…", command: Some("quantizeDialog") },
            Row::Item { id: "repeat", label: "Repeat…", command: Some("repeat") },
            Row::Item { id: "editRange", label: "Edit range…", command: Some("editRange") },
            Row::Item { id: "scaleByVolume", label: "Scale by volume…", command: Some("scaleByVolume") },
            Row::Item { id: "placeSoundSet", label: "Place saved hit…", command: None },
            Row::Item { id: "saveSoundSet", label: "Save hit for reuse…", command: None },
            Row::Item { id: "soundSetPlacement", label: "Saved hit placement…", command: None },
            Row::Item { id: "removeUnusedSounds", label: "Remove unused sounds…", command: Some("removeUnusedSounds") },
            Row::Separator,
            Row::Item { id: "defaultHitsoundMode", label: "Default hitsounding", command: None },
            Row::Item { id: "protect", label: "Protect hitnormals from deletion", command: None },
            Row::Item { id: "audition", label: "Audition when placing hits", command: None },
        ],
    ),
    (
        "Playback",
        &[
            Row::Item { id: "play", label: "Play / pause", command: Some("play") },
            Row::Item { id: "stop", label: "Stop", command: Some("stop") },
            Row::Item { id: "goToStart", label: "Go to start", command: Some("start") },
            Row::Item { id: "goToEnd", label: "Go to end", command: None },
            Row::Item { id: "tapRecord", label: "Tap record (A–;)", command: None },
            Row::Separator,
            Row::Item { id: "playbackStart", label: "Start playing from", command: None },
            Row::Separator,
            Row::Item { id: "returnOnStop", label: "Return on stop", command: None },
            Row::Item { id: "follow", label: "Follow playhead", command: None },
            Row::Item { id: "cycle", label: "Cycle between L and R", command: Some("cycle") },
            Row::Item { id: "locatorsToSelection", label: "Locators to selection", command: Some("locatorsToSelection") },
            Row::Item { id: "playLocatorRange", label: "Play locator range", command: Some("playLocatorRange") },
            Row::Separator,
            Row::Item { id: "speed", label: "Speed · pitch stays the same", command: None },
            Row::Separator,
            Row::Item { id: "muteSong", label: "Mute song", command: None },
            Row::Item { id: "skinSoundsOnly", label: "Skin sounds only", command: None },
            Row::Item { id: "toggleStemMonitor", label: "Monitor drum stem", command: Some("toggleStemMonitor") },
            Row::Item { id: "separateDrumsAi", label: "Separate drums (AI)…", command: None },
            Row::Item { id: "attachDrumStem", label: "Attach drum stem…", command: None },
            Row::Item { id: "clearDrumStem", label: "Clear drum stem", command: None },
            Row::Separator,
            Row::Item { id: "audioOutput", label: "Audio output…", command: None },
        ],
    ),
    (
        "Map",
        &[
            Row::Item { id: "difficulty", label: "Difficulty", command: None },
            Row::Separator,
            Row::Item { id: "newDifficulty", label: "New hitsound difficulty…", command: Some("newDiff") },
            Row::Separator,
            Row::Item { id: "generate", label: "Generate hitsound difficulty…", command: Some("generate") },
            Row::Item { id: "copyHitsounds", label: "Copy hitsounds…", command: None },
            Row::Item { id: "sharedBase", label: "Shared Base layer…", command: None },
            Row::Item { id: "keysounds", label: "Keysounds & VST3…", command: None },
            Row::Separator,
            Row::Item { id: "hsMode", label: "Hitsounding mode", command: None },
            Row::Separator,
            Row::Item { id: "addBookmark", label: "Add bookmark", command: Some("addBookmark") },
            Row::Item { id: "previousBookmark", label: "Previous bookmark", command: Some("previousBookmark") },
            Row::Item { id: "nextBookmark", label: "Next bookmark", command: Some("nextBookmark") },
            Row::Separator,
            Row::Item { id: "addLane", label: "Add lane…", command: None },
            Row::Item { id: "deleteActiveLane", label: "Delete active lane…", command: None },
        ],
    ),
    (
        "View",
        &[
            Row::Item { id: "inspector", label: "Left Inspector", command: None },
            Row::Item { id: "browser", label: "Side Panel", command: None },
            Row::Item { id: "sampleBrowser", label: "Sample browser", command: None },
            Row::Item { id: "volumePanel", label: "Volume and Mixer", command: None },
            Row::Item { id: "mapPreview", label: "Map preview", command: None },
            Row::Item { id: "laneNames", label: "Lane names", command: None },
            Row::Item { id: "compactToolbar", label: "Compact toolbar", command: None },
            Row::Separator,
            Row::Item { id: "songWaveform", label: "Song waveform", command: None },
            Row::Item { id: "referenceGuide", label: "Reference guide", command: None },
            Row::Item { id: "mapsetOverview", label: "Overview", command: None },
            Row::Item { id: "soundFirst", label: "Sound-first · hide missing-object warnings", command: None },
            Row::Item { id: "objectLines", label: "Object lines", command: None },
            Row::Item { id: "showSetMerges", label: "Show sample set merges", command: None },
            Row::Submenu {
                label: "Lanes",
                rows: &[
                    Row::Item { id: "usedOnly", label: "Used lanes only", command: None },
                    Row::Item { id: "collapseLayers", label: "Collapse sample layers", command: None },
                    Row::Item { id: "filterLanes", label: "Filter lanes…", command: Some("filter") },
                    Row::Item { id: "tallerLanes", label: "Taller lanes", command: Some("rowsIn") },
                    Row::Item { id: "shorterLanes", label: "Shorter lanes", command: Some("rowsOut") },
                ],
            },
            Row::Separator,
            Row::Item { id: "zoomIn", label: "Zoom in", command: Some("zoomIn") },
            Row::Item { id: "zoomOut", label: "Zoom out", command: Some("zoomOut") },
            Row::Item { id: "fit", label: "Fit difficulty", command: None },
            Row::Separator,
            Row::Item { id: "drumMap", label: "Open drum map…", command: None },
            Row::Item { id: "editLayout", label: "Edit layout…", command: None },
            Row::Item { id: "viewSettings", label: "View settings…", command: None },
        ],
    ),
    (
        "Help",
        &[
            Row::Item { id: "quickStart", label: "Quick start tour", command: None },
            Row::Item { id: "extendedTour", label: "Extended deep-dive tour", command: None },
            Row::Item { id: "shortcuts", label: "Shortcuts", command: Some("help") },
            Row::Separator,
            Row::Item { id: "helpWiki", label: "Wiki", command: None },
            Row::Item { id: "helpFaq", label: "FAQ", command: None },
            Row::Item { id: "helpBugReport", label: "Report a bug…", command: None },
            Row::Item { id: "freePlugins", label: "Free plug-ins…", command: None },
            Row::Separator,
            Row::Item { id: "openCrashLogs", label: "Open crash log folder", command: None },
        ],
    ),
];
