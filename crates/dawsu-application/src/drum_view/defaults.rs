//! "Apply to all drum maps" on the open mapset's other difficulties (R-DRUM-DEFAULTS-FOLLOWUP).
//! A child module of `drum_view`, so it refreshes the cached kits along with the session files:
//! a stale kit in memory can never write the old rows back.

use super::{DrumView, Kit};
use crate::Application;
use dawsu_hitsounding::drums::{DrumFamily, DrumMap, read_dawsudrum, write_dawsudrum};
use std::path::{Path, PathBuf};

impl DrumView {
    /// Puts the drum maps of the open mapset's other difficulties on the user's drum sound
    /// defaults: with `replace` every row except a `vst-drum-*` row (that difficulty's next open
    /// moves it and its notes), else only the rows without a lane. Their notes are in files that
    /// are not open, so they stay where they are. Each changed session file is backed up and
    /// written (`%LOCALAPPDATA%\dawsu-rs\projects`); the kits cached for them change too. The open
    /// difficulty keeps its own drum map. The number of drum maps changed.
    pub fn apply_sound_defaults_to_other_difficulties(&mut self, app: &Application, replace: bool) -> Result<usize, String> {
        let Some(current) = app.document().map(|d| d.path.clone()) else { return Ok(0) };
        let Some(folder) = current.parent().map(Path::to_path_buf) else { return Ok(0) };
        let table = DrumFamily::sound_table(app.drum_sound_choices());
        let apply = |map: &mut DrumMap| DrumFamily::apply_sound_defaults_to_closed_difficulty(map, replace, &table) > 0;
        let mut changed = 0;
        // The mapset-wide kit: the other difficulties without a drum map of their own use it.
        if let Some(kit) = self.mapsets.get(&folder) {
            let mut preset = kit.preset.clone();
            if apply(&mut preset) {
                // The open difficulty keeps the rows it has (its notes are on them).
                self.promote_to_per_diff(&current, &folder);
                if let Some(kit) = self.mapsets.get_mut(&folder) {
                    kit.preset = preset;
                }
                changed += 1;
            }
        }
        for sibling in other_difficulties(&folder, &current) {
            let cached = self.per_diff.get_mut(&sibling).map(|kit: &mut Kit| (apply(&mut kit.preset), write_dawsudrum(&kit.preset)));
            let Some(root) = app.doc_session.project_root.as_deref() else {
                changed += usize::from(cached.is_some_and(|(c, _)| c));
                continue;
            };
            let mut project =
                crate::project::Project::load(root, None, &sibling).map_err(|e| format!("Reading the session of {}: {e}", file_name(&sibling)))?;
            let json = match cached {
                Some((true, json)) => Some(json),
                Some((false, _)) => None,
                None => project.settings.drum_map_json.as_deref().and_then(|text| read_dawsudrum(text).ok()).and_then(|mut map| {
                    map.audio = Vec::new();
                    apply(&mut map).then(|| write_dawsudrum(&map))
                }),
            };
            let Some(json) = json else { continue };
            let json = json.map_err(|e| e.to_string())?;
            if project.settings.drum_map_json.as_deref() != Some(json.as_str()) {
                let mut next = project.settings.clone();
                next.drum_map_json = Some(json);
                project.save(next).map_err(|e| format!("Saving the drum map of {}: {e}", file_name(&sibling)))?;
            }
            changed += 1;
        }
        if changed > 0 {
            self.bump_revision();
        }
        Ok(changed)
    }
}

/// A built-in drum map the user picks takes the current drum sound defaults on every row (owner
/// 2026-12-08: the built-ins are embedded, so nothing is stored; a full override per drum). The
/// rows only change their lane: no note moves. A row the defaults put on a custom index (`Snare 2`
/// on `soft-hitclap2`) gets that lane shown, so it never shows as unassigned.
pub(super) fn take_sound_defaults(preset: &mut DrumMap, app: &mut Application) {
    with_sound_defaults(preset, app);
    show_custom_index_lanes(app, preset);
}

/// [`take_sound_defaults`] without showing a lane, for `toggle` (it has no `&mut Application`):
/// the first Drums view on. `open_or_toggle_and_sync` shows the lanes right after.
pub(super) fn with_sound_defaults(preset: &mut DrumMap, app: &Application) {
    DrumFamily::apply_sound_defaults(preset, true, &DrumFamily::sound_table(app.drum_sound_choices()));
}

impl DrumView {
    /// Shows the custom-index hitsound lanes of this difficulty's drum map when the Drums view is
    /// on (a reopened difficulty whose rows Apply put on a custom index it never showed).
    pub(crate) fn show_active_row_lanes(&self, app: &mut Application) {
        if let Some(preset) = self.active_map(app).cloned() {
            show_custom_index_lanes(app, &preset);
        }
    }
}

/// Makes each custom-index osu! hitsound lane a row names (`soft-hitclap2`) a shown lane (no hit
/// added, no file written). The skin's own sounds (index 0) keep how they are shown: the
/// Hitsounds view hides the unused ones, and turning the Drums view off must give that back.
fn show_custom_index_lanes(app: &mut Application, preset: &DrumMap) {
    let custom = |row: &dawsu_hitsounding::drums::DrumRow| {
        row.lane
            .as_deref()
            .and_then(DrumFamily::osu_lane_of_key)
            .filter(|lane| matches!(lane, dawsu_foundation::SampleIdentity::Standard { index, .. } if index.get() > 0))
    };
    for target in preset.rows.iter().filter_map(custom) {
        app.ensure_drum_target_lane(&target);
    }
}

/// The mapset's `.osu` files other than `current`.
fn other_difficulties(folder: &Path, current: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut maps: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")) && path != current)
        .collect();
    maps.sort();
    maps
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use crate::Application;
    use crate::drum_view::{DrumMapAction, DrumView};
    use dawsu_test_support::Scratch;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Test\nTitle:Drums\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,3:0:0:0:\n";

    fn open(app: &mut Application, drums: &mut DrumView, path: PathBuf) -> PathBuf {
        app.request_open(path);
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        drums.sync_on_document_open(app);
        app.document().unwrap().path.clone()
    }

    fn saved_lanes(app: &Application, map: &Path) -> Vec<Option<String>> {
        let project = crate::project::Project::load(app.doc_session.project_root.as_deref().unwrap(), None, map).unwrap();
        let map = dawsu_hitsounding::drums::read_dawsudrum(project.settings.drum_map_json.as_deref().expect("a saved drum map")).unwrap();
        map.rows.into_iter().map(|r| r.lane).collect()
    }

    fn active_lanes(app: &Application, drums: &DrumView) -> Vec<Option<String>> {
        drums.active_map(app).unwrap().rows.iter().map(|r| r.lane.clone()).collect()
    }

    /// Owner 2026-12-08 (R-DRUM-DEFAULTS-FOLLOWUP 2): Apply also changes the other difficulties'
    /// drum maps: Replace off keeps a chosen row, Replace on overwrites it in the session file
    /// (backed up first) and in the kit cached for that difficulty, so reopening it shows the new
    /// row and a later edit there never writes the old one back. The open difficulty is untouched.
    #[test]
    fn apply_changes_the_other_difficulties_drum_maps_and_their_cached_kits() {
        let scratch = Scratch::new("drum-defaults-siblings");
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let (hard, insane) = (folder.join("Test - Drums (Me) [Hard].osu"), folder.join("Test - Drums (Me) [Insane].osu"));
        std::fs::write(&hard, MAP).unwrap();
        std::fs::write(&insane, MAP.replace("Version:Hard", "Version:Insane")).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        let mut drums = DrumView::for_editor();

        // Insane gets a New Map kit; the user puts its Kick (row 0) on soft-hitwhistle.
        let insane = open(&mut app, &mut drums, insane);
        drums.ensure_initialized(&mut app, &insane).unwrap();
        drums.apply_action_and_sync(&mut app, &insane, DrumMapAction::NewMap).unwrap();
        let whistle = crate::drum_library::drum_osu_target(dawsu_foundation::SampleSet::Soft, dawsu_foundation::Hitsound::Whistle, 0);
        let key = app.ensure_drum_target_lane(&whistle).unwrap();
        drums.apply_action_and_sync(&mut app, &insane, DrumMapAction::AssignRow { row_index: 0, lane_key: Some(key) }).unwrap();
        assert_eq!(saved_lanes(&app, &insane)[0].as_deref(), Some("Skin|soft-hitwhistle"));

        let hard = open(&mut app, &mut drums, hard);
        drums.ensure_initialized(&mut app, &hard).unwrap();
        let hard_rows = |drums: &DrumView, app: &Application| drums.rows_even_when_off(app).map(|(map, _)| map.rows.clone()).expect("Hard has a drum map");
        let hard_before = hard_rows(&drums, &app);
        assert!(!hard_before.is_empty(), "Hard shows its drum rows");
        app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
        assert_eq!(drums.apply_sound_defaults_to_other_difficulties(&app, false), Ok(0), "Replace off keeps the chosen Kick");
        assert_eq!(saved_lanes(&app, &insane)[0].as_deref(), Some("Skin|soft-hitwhistle"));

        // Only Insane's per-diff drum map is updated (Hard is open and untouched, no shared mapset bleed).
        assert_eq!(drums.apply_sound_defaults_to_other_difficulties(&app, true), Ok(1));
        assert_eq!(saved_lanes(&app, &insane)[0].as_deref(), Some("Skin|normal-hitnormal"), "the session file is rewritten");
        let backups = app.doc_session.project_root.as_deref().unwrap().join("backups");
        assert!(std::fs::read_dir(&backups).is_ok_and(|mut d| d.next().is_some()), "a backup first");
        assert_eq!(hard_rows(&drums, &app), hard_before, "the open difficulty keeps its drum map");

        // Back on Insane: the cached kit shows the new row, and an edit keeps it.
        let insane = open(&mut app, &mut drums, insane);
        assert_eq!(active_lanes(&app, &drums)[0].as_deref(), Some("Skin|normal-hitnormal"), "the cached kit changed too");
        drums.apply_action_and_sync(&mut app, &insane, DrumMapAction::SetMidiNote { row_index: 1, midi_note: Some(40) }).unwrap();
        assert_eq!(saved_lanes(&app, &insane)[0].as_deref(), Some("Skin|normal-hitnormal"), "no stale kit writes the old row back");
    }

    /// Owner 2026-12-08: a picked built-in drum map takes the current defaults on every row, so
    /// "Kick on normal-hitnormal" and "Kick on drum-hitnormal" load the same Kick. No note moves.
    #[test]
    fn a_picked_built_in_drum_map_takes_the_current_defaults() {
        let scratch = Scratch::new("drum-defaults-builtin");
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        let mut drums = DrumView::for_editor();
        let map = open(&mut app, &mut drums, {
            let path = folder.join("Test - Drums (Me) [Hard].osu");
            std::fs::write(&path, MAP).unwrap();
            path
        });
        drums.ensure_initialized(&mut app, &map).unwrap();
        let hits = |app: &Application| {
            app.document().unwrap().composer.hitsounds().moments().iter().map(|m| m.hits().cloned().collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        let before = hits(&app);
        let kick_of = |drums: &mut DrumView, app: &mut Application, name: &str| {
            drums.apply_action_and_sync(app, &map, DrumMapAction::LoadBuiltin { name: name.into() }).unwrap();
            let rows = &drums.active_map(app).unwrap().rows;
            rows.iter().find(|r| r.name == "Kick").and_then(|r| r.lane.clone())
        };
        assert_eq!(kick_of(&mut drums, &mut app, "Kick on normal-hitnormal").as_deref(), Some("Skin|drum-hitnormal"), "the dawsu! Kick default");
        app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
        for name in ["Kick on drum-hitnormal", "Kick on normal-hitnormal"] {
            assert_eq!(kick_of(&mut drums, &mut app, name).as_deref(), Some("Skin|normal-hitnormal"), "{name}");
        }
        app.reset_drum_sound_defaults();
        assert_eq!(kick_of(&mut drums, &mut app, "Kick on drum-hitnormal").as_deref(), Some("Skin|drum-hitnormal"), "nothing was stored");
        assert_eq!(hits(&app), before, "no note moved");
    }

    /// A row the defaults put on a custom index (`Snare 2` on `soft-hitclap2`) shows on that lane,
    /// never as unassigned. The number of such rows.
    fn assert_custom_index_rows_assigned(app: &Application, drums: &DrumView, what: &str) -> usize {
        let view = drums.build_view(app, true).expect("a drum view");
        let custom = |key: &str| {
            dawsu_hitsounding::drums::DrumFamily::osu_lane_of_key(key)
                .is_some_and(|lane| matches!(lane, dawsu_foundation::SampleIdentity::Standard { index, .. } if index.get() > 0))
        };
        let rows: Vec<_> = view.drum_view.rows.iter().filter(|row| row.lane_key.as_deref().is_some_and(custom)).collect();
        for row in &rows {
            assert!(row.assigned, "{what}: {} is unassigned ({:?})", row.name, row.lane_key);
        }
        rows.len()
    }

    /// Owner 2026-12-08 (r1): every built-in drum map, picked or loaded on its own, has its
    /// custom-index rows (Snare 2 ...) shown on their lanes, also after the difficulty is reopened.
    #[test]
    fn every_built_in_drum_map_shows_its_custom_index_rows_assigned() {
        let scratch = Scratch::new("drum-defaults-builtin-assigned");
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        let mut drums = DrumView::for_editor();
        let map = open(&mut app, &mut drums, {
            let path = folder.join("Test - Drums (Me) [Hard].osu");
            std::fs::write(&path, MAP).unwrap();
            path
        });
        drums.ensure_initialized(&mut app, &map).unwrap();
        app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
        let mut custom_rows = 0;
        for (name, _) in dawsu_hitsounding::drums::BUILTIN_DRUM_MAPS {
            drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: (*name).into() }).unwrap();
            custom_rows += assert_custom_index_rows_assigned(&app, &drums, name);
        }
        assert!(custom_rows > 0, "the built-ins have rows on a custom index");

        // Reopened, the difficulty's lanes start fresh: the drum map's custom-index lanes come back.
        let name = dawsu_hitsounding::drums::DEFAULT_OSU_KIT_NAME;
        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: name.into() }).unwrap();
        assert!(assert_custom_index_rows_assigned(&app, &drums, name) > 0, "{name} has rows on a custom index");
        open(&mut app, &mut drums, map);
        assert!(assert_custom_index_rows_assigned(&app, &drums, "reopened") > 0);
    }

    /// Owner 2026-12-08 (r1): Drum Map Setup opened while the Drums view is still off loads the
    /// built-in drum map on the defaults, and every row it puts on a custom index (`Snare 2` on
    /// `soft-hitclap2`) shows on its lane in Setup, never as unassigned.
    #[test]
    fn setup_opened_with_the_drums_view_off_shows_custom_index_rows_assigned() {
        let scratch = Scratch::new("drum-defaults-setup-off");
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        let mut drums = DrumView::for_editor();
        let map = open(&mut app, &mut drums, {
            let path = folder.join("Test - Drums (Me) [Hard].osu");
            std::fs::write(&path, MAP).unwrap();
            path
        });
        drums.ensure_initialized(&mut app, &map).unwrap();
        assert!(drums.active_map(&app).is_none(), "the Drums view stays off");
        let (_, view) = drums.rows_even_when_off(&app).expect("Setup shows the drum rows");
        let custom = |key: &str| {
            dawsu_hitsounding::drums::DrumFamily::osu_lane_of_key(key)
                .is_some_and(|lane| matches!(lane, dawsu_foundation::SampleIdentity::Standard { index, .. } if index.get() > 0))
        };
        let rows: Vec<_> = view.drum_view.rows.iter().filter(|row| row.lane_key.as_deref().is_some_and(custom)).collect();
        assert!(!rows.is_empty(), "the defaults put rows on a custom index");
        for row in rows {
            assert!(row.assigned, "{} is unassigned ({:?})", row.name, row.lane_key);
        }
    }

    /// Owner 2026-12-08 (r1): a built-in drum map loaded on its own also takes the current
    /// defaults: the first Drums view on with Auto-detect off, and Drum Map Setup opened before
    /// the Drums view. (Auto-detect builds its rows from the mapset's lanes, not a built-in.)
    #[test]
    fn a_built_in_drum_map_loaded_on_its_own_takes_the_current_defaults() {
        for setup_first in [false, true] {
            let scratch = Scratch::new("drum-defaults-auto-load");
            let folder = scratch.path("mapset");
            std::fs::create_dir_all(&folder).unwrap();
            let mut app = Application::headless_with_projects(scratch.path("data"));
            let mut drums = DrumView::for_editor();
            let map = open(&mut app, &mut drums, {
                let path = folder.join("Test - Drums (Me) [Hard].osu");
                std::fs::write(&path, MAP).unwrap();
                path
            });
            app.set_drum_sound_default("kick", "soft-hitwhistle").unwrap();
            if setup_first {
                drums.ensure_initialized(&mut app, &map).unwrap();
            } else {
                drums.set_auto_detect(&mut app, &map, false).unwrap();
            }
            drums.open_or_toggle_and_sync(&mut app, &map, None, true).unwrap();
            let kick = active_lanes(&app, &drums)
                .into_iter()
                .zip(drums.active_map(&app).unwrap().rows.iter().map(|r| r.name.clone()))
                .find_map(|(lane, name)| name.ends_with("Kick").then_some(lane))
                .expect("a Kick row");
            assert_eq!(kick.as_deref(), Some("Skin|soft-hitwhistle"), "Setup first: {setup_first}");
            assert!(assert_custom_index_rows_assigned(&app, &drums, "Drums view on") > 0, "Setup first: {setup_first}");
        }
    }
}
