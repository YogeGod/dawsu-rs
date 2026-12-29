//! The drum sound defaults on the open difficulty's drum map: the preview, a default for a single
//! row, and Apply. Also "Apply to all drum maps" on the mapset's other difficulties
//! (R-DRUM-DEFAULTS-FOLLOWUP). A child module of `drum_view`, so it refreshes the cached kits
//! along with the session files: a stale kit in memory can never write the old rows back.

use super::lane_plan::{LanePlan, RowStep};
use super::{DrumSetupRow, DrumView, Kit, current_mapset};
use crate::{Application, lane_name};
use dawsu_foundation::{Hitsound, SampleIdentity, SampleSet};
use dawsu_hitsounding::drums::{
    AUTO_DETECTED_KIT_ID, DrumFamily, DrumMap, DrumRow, DrumSoundTable, default_lanes_for_rows, read_dawsudrum, row_choice_for, row_choice_key, write_dawsudrum,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const APPLY_STEP: &str = "Apply drum sound defaults";

/// What Apply does with a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AfterApply {
    /// It keeps the lane it has.
    Keeps,
    /// It is on its default already.
    There,
    GoesTo(String),
    /// It goes to this lane, which has other hits at the same times. The hits of its old lane stay
    /// there, apart from those drawn for the row.
    HitsStay(String),
    /// Its hits can't be told from those of the row named here, so both go together: to `lane`, or
    /// nowhere when that row stays.
    Along {
        with: String,
        lane: Option<String>,
    },
    /// A sample put on it plays as a file of its old osu! hitsound.
    OwnSample,
    /// Its sample also plays the row named here, which keeps its lane.
    SharedSample(String),
}

/// One row of the open drum map with its default osu! hitsound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultRow {
    /// The row as Drum Map Setup shows it: its name, color, pitch, sample and lane now.
    pub row: DrumSetupRow,
    /// The drum it is a sound of, when that has another name.
    pub piece: Option<String>,
    /// The default osu! hitsound (`soft-hitclap2`).
    pub default: String,
    /// The user chose this default for the row.
    pub own: bool,
    pub after: AfterApply,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultsPreview {
    pub name: String,
    pub rows: Vec<DefaultRow>,
    /// The number of rows Apply gives another lane.
    pub changes: usize,
}

/// The rows Apply is for: with `replace` all, else those without a lane or on a `vst-drum-*` lane.
fn picked(row: &DrumRow, replace: bool) -> bool {
    let vst = |key: &str| key.strip_prefix("BeatmapFile|").is_some_and(|file| file.starts_with(crate::app_drum_vst::VST_DRUM_LANE_PREFIX));
    replace || row.lane.as_deref().is_none_or(vst)
}

/// Older detected kits all had the same id. Give their preferences a private key without
/// rewriting a loaded kit. A later explicit Auto-detect can keep this id and its choices.
pub(super) fn detected_key(map: &Path, project: Option<&str>) -> String {
    let portable = project.zip(map.file_name()).map(|(id, name)| Path::new(id).join(name));
    let hex = crate::project::path_digest(portable.as_deref().unwrap_or(map));
    let mut digits = hex.chars();
    let mut id = String::with_capacity(36);
    for (prefix, count) in [("d2", 6), ("-", 4), ("-4", 3), ("-8", 3), ("-", 12)] {
        id.push_str(prefix);
        id.extend(digits.by_ref().take(count));
    }
    id
}

fn settings_key(kit: &DrumMap, map: &Path, app: &Application) -> String {
    if kit.id == AUTO_DETECTED_KIT_ID { detected_key(map, app.project_id()) } else { kit.id.clone() }
}

impl Application {
    /// Save project as copies local choices for old detected kits once, when a folder becomes
    /// a project. They stay in preferences, outside the project. The open saves them with Recents.
    pub(crate) fn copy_detected_defaults_into_project(&mut self, project_id: &str) {
        let Some(doc) = self.doc_session.document.as_ref() else { return };
        let rows = &mut self.shell.preferences.drum_row_defaults;
        if !rows.keys().any(|id| id.starts_with("d2")) {
            return;
        }
        for map in &doc.difficulties {
            if let Some(choices) = rows.get(&detected_key(map, None)).cloned() {
                rows.entry(detected_key(map, Some(project_id))).or_insert(choices);
            }
        }
    }

    /// The user's drum sound defaults, with those for single rows.
    pub fn drum_sound_table(&self) -> DrumSoundTable {
        self.drum_sound_table_for(self.document().map(|doc| doc.path.as_path()))
    }

    fn drum_sound_table_for(&self, map: Option<&Path>) -> DrumSoundTable {
        let preferences = &self.shell.preferences;
        let mut rows = preferences.drum_row_defaults.clone();
        rows.remove(AUTO_DETECTED_KIT_ID);
        if !rows.is_empty()
            && let Some(choices) = map.and_then(|m| rows.get(&detected_key(m, self.project_id()))).cloned()
        {
            rows.insert(AUTO_DETECTED_KIT_ID.to_owned(), choices);
        }
        DrumFamily::sound_table(&preferences.drum_sound_defaults).with_row_choices(rows)
    }
}

impl DrumView {
    /// The open difficulty's drum map with the default of each row and what Apply would do, whether
    /// or not the Drums view is on. It changes nothing.
    pub fn defaults_preview(&self, app: &Application, replace: bool) -> Option<DefaultsPreview> {
        let doc = app.document()?;
        let kit = &self.kit_for(doc)?.preset;
        let hits = doc.composer.hitsounds();
        let table = app.drum_sound_table();
        let plan = LanePlan::new(hits, kit, &table, |row| picked(row, replace));
        let everything = LanePlan::new(hits, kit, &table, |_| true);
        let all: Vec<usize> = (0..kit.rows.len()).collect();
        let alone = default_lanes_for_rows(kit, &all, &HashSet::new(), &table);
        let name = |i: usize| kit.rows[i].name.clone();
        let rows = self.build_view(app, false)?.drum_view.rows;
        let rows = rows
            .into_iter()
            .zip(&kit.rows)
            .enumerate()
            .map(|(i, (row, kit_row))| DefaultRow {
                row,
                piece: kit_row.piece.clone().filter(|piece| !piece.eq_ignore_ascii_case(&kit_row.name)),
                default: lane_name(everything.defaults[i].as_ref().unwrap_or(&alone[i])),
                own: table.row_choice(kit, kit_row).is_some(),
                after: match &plan.steps[i] {
                    RowStep::Keep => AfterApply::Keeps,
                    RowStep::There => AfterApply::There,
                    RowStep::To(lane) if plan.hits_stay.contains(&i) => AfterApply::HitsStay(lane_name(lane)),
                    RowStep::To(lane) => AfterApply::GoesTo(lane_name(lane)),
                    RowStep::Along { with, lane } => AfterApply::Along { with: name(*with), lane: lane.as_ref().map(lane_name) },
                    RowStep::OwnSample => AfterApply::OwnSample,
                    RowStep::SharedSample { with } => AfterApply::SharedSample(name(*with)),
                },
            })
            .collect();
        Some(DefaultsPreview { name: kit.name.clone(), rows, changes: plan.changes() })
    }

    /// Makes `sound` the default of one row of the open drum map, or with `None` lets the row follow
    /// its drum family again. Only the preferences change; Apply puts the row there.
    pub fn set_row_default(
        &mut self,
        app: &mut Application,
        expected_map: &Path,
        row_index: usize,
        sound: Option<(SampleSet, Hitsound)>,
    ) -> Result<(), String> {
        let kit = &self.open_kit(app, expected_map)?.preset;
        let row = kit.rows.get(row_index).ok_or("That drum row does not exist.")?;
        let (id, key) = (settings_key(kit, expected_map, app), row_choice_key(kit, row));
        let choice = sound.map(|sound| row_choice_for(kit, row_index, sound, &app.drum_sound_table()));
        let all = &mut app.shell.preferences.drum_row_defaults;
        match choice {
            Some(choice) => {
                all.entry(id).or_default().insert(key, choice);
            }
            None => {
                if let Some(rows) = all.get_mut(&id) {
                    rows.remove(&key);
                    if rows.is_empty() {
                        all.remove(&id);
                    }
                }
            }
        }
        app.save_preferences();
        self.bump_revision();
        Ok(())
    }

    /// Lets every row of the open drum map follow its drum family again.
    pub fn reset_row_defaults(&mut self, app: &mut Application, expected_map: &Path) -> Result<(), String> {
        let id = settings_key(&self.open_kit(app, expected_map)?.preset, expected_map, app);
        if app.shell.preferences.drum_row_defaults.remove(&id).is_some() {
            app.save_preferences();
            self.bump_revision();
        }
        Ok(())
    }

    fn open_kit(&self, app: &Application, expected_map: &Path) -> Result<&Kit, String> {
        let doc = app.document().filter(|doc| doc.path == expected_map).ok_or("The difficulty changed while choosing a default.")?;
        self.kit_for(doc).ok_or_else(|| "Open a drum map first.".into())
    }

    /// Puts the rows of the open difficulty's drum map on their defaults, with `replace` also those
    /// that have a lane, and moves their hits along as one Undo step. Only this difficulty changes,
    /// not the drum map library. The number of rows that got another lane.
    pub fn apply_defaults_here(&mut self, app: &mut Application, expected_map: &Path, replace: bool) -> Result<usize, String> {
        current_mapset(app, expected_map)?;
        if app.is_stroke_open() {
            return Err("Finish the edit before changing the drum lanes.".into());
        }
        if app.default_hitsound_mode() {
            return Err("Turn off Default Hitsounding first. It only has osu!'s own 12 sounds.".into());
        }
        let before = self.open_kit(app, expected_map)?.clone();
        let table = app.drum_sound_table();
        let hits = app.document().ok_or("Open a difficulty first.")?.composer.hitsounds();
        let plan = LanePlan::new(hits, &before.preset, &table, |row| picked(row, replace));
        if plan.changes() == 0 {
            return Ok(0);
        }
        // Tried on a copy first: a refusal here leaves everything as it was.
        let mut moved = hits.clone();
        plan.apply(&mut moved)?;
        let mut after = Kit { auto_detected: false, ..before.clone() };
        plan.assign(&mut after.preset, &moved);
        after.preset.validate().map_err(|e| e.to_string())?;
        app.record_lane_step(APPLY_STEP, before, after.clone(), &plan)?;
        // The user confirmed these lanes: a later Rebuild leaves them.
        if let Some(generated) = self.generated_lanes.get_mut(expected_map) {
            generated.rows.retain(|id, _| !after.preset.rows.iter().zip(&plan.steps).any(|(row, step)| row.id == *id && step.lane().is_some()));
        }
        self.per_diff.insert(expected_map.to_path_buf(), after);
        self.persist_per_diff(app);
        self.sync_app(app);
        app.record_shared_base_overrides_if_needed();
        app.refresh_recovery_edit();
        app.sync_audio();
        self.bump_revision();
        app.bump_view_revision();
        Ok(plan.changes())
    }

    /// Whether the last edit of the song is [`Self::apply_defaults_here`].
    pub fn can_undo_defaults(&self, app: &Application) -> bool {
        app.document().is_some_and(|doc| {
            let history = &doc.composer.history;
            history.position().checked_sub(1).and_then(|last| history.steps().get(last).copied()) == Some(APPLY_STEP)
        })
    }

    /// Takes [`Self::apply_defaults_here`] back when it was the last edit of the song.
    pub fn undo_defaults(&mut self, app: &mut Application) -> Result<(), String> {
        let path = app.document().map(|doc| doc.path.clone()).ok_or("Open a difficulty first.")?;
        current_mapset(app, &path)?;
        if app.is_stroke_open() || !self.can_undo_defaults(app) {
            return Err("Something was edited since. Use Undo in the editor.".into());
        }
        let position = app.document().map_or(0, |doc| doc.composer.history.position());
        app.go_to_history(position.saturating_sub(1));
        self.sync_on_document_open(app);
        Ok(())
    }

    /// Puts the drum maps of the open mapset's other difficulties on the user's drum sound
    /// defaults: with `replace` every row except a `vst-drum-*` row (that difficulty's next open
    /// moves it and its notes), else only the rows without a lane. Their notes are in files that
    /// are not open, so they stay where they are. Each changed session file is backed up and
    /// written (`%LOCALAPPDATA%\dawsu-rs\projects`); the kits cached for them change too. The open
    /// difficulty keeps its own drum map. The number of drum maps changed.
    pub fn apply_sound_defaults_to_other_difficulties(&mut self, app: &mut Application, replace: bool) -> Result<usize, String> {
        let Some(current) = app.document().map(|d| d.path.clone()) else { return Ok(0) };
        let Some(folder) = current.parent().map(Path::to_path_buf) else { return Ok(0) };
        let table = app.drum_sound_table();
        let mut changed = 0;
        for sibling in other_difficulties(&folder, &current) {
            let apply = |map: &mut DrumMap| {
                let local;
                let choices = if map.id == AUTO_DETECTED_KIT_ID {
                    local = app.drum_sound_table_for(Some(&sibling));
                    &local
                } else {
                    &table
                };
                DrumFamily::apply_sound_defaults_to_closed_difficulty(map, replace, choices) > 0
            };
            let project = app
                .doc_session
                .project_root
                .as_deref()
                .map(|root| crate::project::Project::load(root, None, &sibling))
                .transpose()
                .map_err(|e| format!("Reading the session of {}: {e}", file_name(&sibling)))?;
            let cached = self.per_diff.get(&sibling);
            let preset = cached.map(|kit| kit.preset.clone()).or_else(|| read_dawsudrum(project.as_ref()?.settings.drum_map_json.as_deref()?).ok());
            let Some(mut map) = preset else { continue };
            map.audio.clear();
            if !apply(&mut map) {
                continue;
            }
            if let Some(mut project) = project {
                let json = write_dawsudrum(&map).map_err(|e| e.to_string())?;
                if project.settings.drum_map_json.as_deref() != Some(json.as_str()) {
                    let mut next = project.settings.clone();
                    next.drum_map_json = Some(json);
                    app.project_save_starts()?;
                    project.save(next).map_err(|e| format!("Saving the drum map of {}: {e}", file_name(&sibling)))?;
                }
            }
            // A refused write must leave the previous cached kit available for another try.
            if let Some(kit) = self.per_diff.get_mut(&sibling) {
                kit.preset = map;
            }
            changed += 1;
            if changed == 1 {
                self.bump_revision();
                app.bump_view_revision();
            }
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
    DrumFamily::apply_sound_defaults(preset, true, &app.drum_sound_table());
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
        row.lane.as_deref().and_then(DrumFamily::osu_lane_of_key).filter(|lane| matches!(lane, SampleIdentity::Standard { index, .. } if index.get() > 0))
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
    use crate::drum_view::{DecoratedDrumView, DrumMapAction, DrumView};
    use dawsu_test_support::Scratch;
    use std::path::{Path, PathBuf};

    const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Test\nTitle:Drums\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,3:0:0:0:\n";

    fn open(app: &mut Application, drums: &mut DrumView, path: PathBuf) -> PathBuf {
        crate::tests::open(app, path);
        drums.sync_on_document_open(app);
        app.document().unwrap().path.clone()
    }

    /// [`MAP`], open in a mapset of its own. No drum map is loaded yet.
    fn open_fixture(name: &str) -> (Scratch, Application, DrumView, PathBuf) {
        let scratch = Scratch::new(name);
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Test - Drums (Me) [Hard].osu");
        std::fs::write(&path, MAP).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        let mut drums = DrumView::for_editor();
        let map = open(&mut app, &mut drums, path);
        (scratch, app, drums, map)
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
        assert_eq!(drums.apply_sound_defaults_to_other_difficulties(&mut app, false), Ok(0), "Replace off keeps the chosen Kick");
        assert_eq!(saved_lanes(&app, &insane)[0].as_deref(), Some("Skin|soft-hitwhistle"));

        // Only Insane's per-diff drum map is updated (Hard is open and untouched, no shared mapset bleed).
        assert_eq!(drums.apply_sound_defaults_to_other_difficulties(&mut app, true), Ok(1));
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
        let (_scratch, mut app, mut drums, map) = open_fixture("drum-defaults-builtin");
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
    fn assert_custom_index_rows_assigned(view: &DecoratedDrumView, what: &str) -> usize {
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
        let (_scratch, mut app, mut drums, map) = open_fixture("drum-defaults-builtin-assigned");
        drums.ensure_initialized(&mut app, &map).unwrap();
        app.set_drum_sound_default("kick", "normal-hitnormal").unwrap();
        let mut custom_rows = 0;
        for (name, _) in dawsu_hitsounding::drums::BUILTIN_DRUM_MAPS {
            drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: (*name).into() }).unwrap();
            custom_rows += assert_custom_index_rows_assigned(&drums.build_view(&app, true).unwrap(), name);
        }
        assert!(custom_rows > 0, "the built-ins have rows on a custom index");

        // Reopened, the difficulty's lanes start fresh: the drum map's custom-index lanes come back.
        let name = dawsu_hitsounding::drums::DEFAULT_OSU_KIT_NAME;
        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::LoadBuiltin { name: name.into() }).unwrap();
        assert!(assert_custom_index_rows_assigned(&drums.build_view(&app, true).unwrap(), name) > 0, "{name} has rows on a custom index");
        open(&mut app, &mut drums, map);
        assert!(assert_custom_index_rows_assigned(&drums.build_view(&app, true).unwrap(), "reopened") > 0);
    }

    /// Owner 2026-12-08 (r1): Drum Map Setup opened while the Drums view is still off loads the
    /// built-in drum map on the defaults, and every row it puts on a custom index (`Snare 2` on
    /// `soft-hitclap2`) shows on its lane in Setup, never as unassigned.
    #[test]
    fn setup_opened_with_the_drums_view_off_shows_custom_index_rows_assigned() {
        let (_scratch, mut app, mut drums, map) = open_fixture("drum-defaults-setup-off");
        drums.ensure_initialized(&mut app, &map).unwrap();
        assert!(drums.active_map(&app).is_none(), "the Drums view stays off");
        let (_, view) = drums.rows_even_when_off(&app).expect("Setup shows the drum rows");
        assert!(assert_custom_index_rows_assigned(&view, "Drums view off") > 0, "the defaults put rows on a custom index");
    }

    /// Owner 2026-12-08 (r1): a built-in drum map loaded on its own also takes the current
    /// defaults: the first Drums view on with Auto-detect off, and Drum Map Setup opened before
    /// the Drums view. (Auto-detect builds its rows from the mapset's lanes, not a built-in.)
    #[test]
    fn a_built_in_drum_map_loaded_on_its_own_takes_the_current_defaults() {
        for setup_first in [false, true] {
            let (_scratch, mut app, mut drums, map) = open_fixture("drum-defaults-auto-load");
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
            assert!(assert_custom_index_rows_assigned(&drums.build_view(&app, true).unwrap(), "Drums view on") > 0, "Setup first: {setup_first}");
        }
    }
}
