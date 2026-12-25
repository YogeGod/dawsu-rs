use super::{DecoratedDrumView, DrumView, Kit, SceneLaneKeys, current_mapset, defaults, hit_counts_for, visible_lanes};
use crate::drum_library::{self, apply_persisted_mutes, bind_preset_lanes, read_and_bind_builtin};
use crate::drum_view_snapshot::ViewBuildContext;
use crate::presentation::{lane_header_rows, scene_lane_key};
use crate::{Application, HsStarterMode};
use dawsu_hitsounding::drums::{BUILTIN_DRUM_MAPS, DEFAULT_OSU_KIT_NAME, DrumMap, default_note, read_dawsudrum};
use std::{collections::HashSet, path::Path};

pub(super) struct Detection {
    generation: u64,
    history: u64,
    result: std::sync::mpsc::Receiver<DrumMap>,
}

impl DrumView {
    /// Ensures the active document has an initialized drum kit (e.g. when Drum Map Setup is opened
    /// from the menu while in Hitsounds mode) without forcing the timeline into Drums mode.
    pub fn ensure_initialized(&mut self, app: &mut Application, expected_map: &Path) -> Result<(), String> {
        self.library.ensure_loaded(app.data_root());
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        if self.kit_for_mut(expected_map, &folder).is_some() {
            return Ok(());
        }
        let lanes = visible_lanes(app);
        let mut preset = read_and_bind_builtin(DEFAULT_OSU_KIT_NAME, &lanes)?;
        defaults::take_sound_defaults(&mut preset, app);
        self.per_diff.insert(expected_map.to_path_buf(), Kit { preset, enabled: false, auto_detected: false });
        self.bump_revision();
        Ok(())
    }

    /// Auditions one drum map row: plays MIDI note on live Drum VST3 when enabled, otherwise
    /// auditions the row's assigned osu! hitsound lane sample.
    pub fn audition_row(&self, app: &Application, row_index: usize) {
        let Some(doc) = app.document() else { return };
        let Some(kit) = self.kit_for(doc) else { return };
        let Some(row) = kit.preset.rows.get(row_index) else { return };
        if let Some(vst) = app.drum_vst().filter(|v| v.is_enabled()) {
            let note = row.midi_note.or_else(|| default_note(&row.name)).unwrap_or(36).min(127);
            vst.preview(note, row.strength.unwrap_or(100));
            return;
        }
        let lanes = visible_lanes(app);
        if let Some(idx) = row.lane.as_deref().and_then(|k| crate::drum_view_snapshot::resolve_row_lane_index(&lanes, doc.composer.hitsounds(), k)) {
            app.audition(&lanes[idx].identity);
        }
    }

    /// Exports the active drum map atomically to `path` via `dawsu_foundation::safe_write`.
    pub fn export_active_to_path(&self, app: &Application, path: &Path) -> Result<(), String> {
        let doc = app.document().ok_or("Open a difficulty first.")?;
        let kit = self.kit_for(doc).ok_or("Open a drum map first.")?;
        drum_library::export_map_to_path(&kit.preset, app.data_root(), path)
    }

    /// Runs whenever the open document generation, edit history, or attached Drum VST3 changes:
    /// restores saved per-diff drum maps (re-ensuring any `vst-drum-*` virtual lanes),
    /// auto-activates Path 2's `Default osu! kit`, syncs Drum VST routing and merged row groups,
    /// and bumps [`DrumView::revision`].
    pub fn sync_on_document_open(&mut self, app: &mut Application) -> bool {
        self.library.ensure_loaded(app.data_root());
        if let Some((path, kit)) = app.doc_session.document.as_mut().and_then(|d| d.restored_kit.take().map(|kit| (d.path.clone(), kit))) {
            self.generated_lanes.remove(&path);
            // The song's Undo changed the rows: Drum Map Setup's own Undo starts over.
            self.window_edits = None;
            if let Some(kit) = kit {
                self.per_diff.insert(path, kit);
            } else {
                self.per_diff.remove(&path);
            }
            self.sync_app(app);
            self.bump_revision();
            return true;
        }
        let generation = app.document_generation();
        let history_version = app.document().map_or(0, |doc| doc.composer.history.version());
        let attached_vst = app.drum_vst_attached_id().map(str::to_owned);
        if generation == 0 || app.document().is_none() {
            if app.drum_row_groups().is_some() {
                app.set_drum_row_groups(None);
            }
            self.last_drum_vst_id = None;
            return false;
        }
        if generation == self.last_generation {
            let mut changed = self.finish_detection(app, generation, history_version);
            if attached_vst != self.last_drum_vst_id {
                self.last_drum_vst_id = attached_vst;
                self.sync_vst(app);
                changed = true;
            }
            // Folding a piece is no edit, but the next click must already act on what shows.
            if history_version != self.last_history_version || self.last_folded != super::pieces::folded_keys(app) {
                self.last_history_version = history_version;
                if self.active_map(app).is_some() {
                    self.sync_app(app);
                    changed = true;
                }
            }
            if self.sync_default_hitsound_mode(app) {
                changed = true;
            }
            if changed {
                self.bump_revision();
            }
            return changed;
        }
        self.last_generation = generation;
        self.last_history_version = history_version;
        self.last_drum_vst_id = attached_vst;
        if let Some((path, starter_mode, has_mapset_preset)) =
            app.document().map(|doc| (doc.path.clone(), doc.starter_mode, doc.path.parent().is_some_and(|folder| self.mapsets.contains_key(folder))))
        {
            if !self.per_diff.contains_key(&path)
                && let (Some(saved_json), saved_enabled) = app.saved_drum_map()
                && let Ok(mut preset) = read_dawsudrum(saved_json)
            {
                preset.audio = Vec::new();
                app.ensure_virtual_lanes_for_existing_rows(&preset);
                app.move_drum_rows_to_osu_lanes(&mut preset, false);
                let lanes = visible_lanes(app);
                apply_persisted_mutes(app, &preset, &lanes);
                self.per_diff.insert(path.clone(), Kit { preset, enabled: saved_enabled.unwrap_or(true), auto_detected: false });
            } else if starter_mode == Some(HsStarterMode::Default12)
                && !self.per_diff.contains_key(&path)
                && !has_mapset_preset
                && let Some((_, text)) = BUILTIN_DRUM_MAPS.iter().find(|(name, _)| *name == DEFAULT_OSU_KIT_NAME)
                && let Ok(mut preset) = read_dawsudrum(text)
            {
                preset.audio = Vec::new();
                self.per_diff.insert(path.clone(), Kit { preset, enabled: true, auto_detected: false });
            }
            if app.default_hitsound_mode() {
                self.last_default_hitsound_mode = false;
                self.sync_default_hitsound_mode(app);
            } else {
                self.last_default_hitsound_mode = false;
                if let Some(saved) = self.default_mode_saved_kit.remove(&path) {
                    match saved {
                        Some(kit) => {
                            self.per_diff.insert(path, kit);
                        }
                        None => {
                            self.per_diff.remove(&path);
                        }
                    }
                }
                self.show_active_row_lanes(app);
                self.sync_app(app);
                self.bump_revision();
            }
            return true;
        }
        false
    }

    pub(crate) fn load_imported(&mut self, app: &Application, expected_map: &Path, preset: DrumMap) -> Result<(), String> {
        current_mapset(app, expected_map)?;
        self.per_diff.insert(expected_map.to_path_buf(), Kit { preset, enabled: true, auto_detected: false });
        self.bump_revision();
        Ok(())
    }

    /// Takes an external `.dawsudrum`/`.drm`/`.nka` file read on the worker into the persistent
    /// user library, binds lanes, activates it on the current diff, and persists via `safe_write`.
    pub(crate) fn load_imported_into_library(&mut self, app: &mut Application, expected_map: &Path, path: &Path, mut preset: DrumMap) -> Result<(), String> {
        current_mapset(app, expected_map)?;
        let lanes = visible_lanes(app);
        bind_preset_lanes(&mut preset, &lanes);
        let saved = self.library.import_and_save(app.data_root(), preset)?;
        let mut active = saved;
        if matches!(path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("nka" | "drm"))
            && app.document().is_some_and(|d| d.starter_mode == Some(HsStarterMode::Vst3Kit) || lanes.is_empty())
        {
            app.ensure_vst_kit_lanes(&mut active, true);
        }
        apply_persisted_mutes(app, &active, &lanes);
        self.per_diff.insert(expected_map.to_path_buf(), Kit { preset: active, enabled: true, auto_detected: false });
        self.persist_per_diff(app);
        self.sync_app(app);
        self.bump_revision();
        Ok(())
    }

    /// Takes a drum file `path` read on the worker in as the mapset's drum map (Drums panel
    /// Import), making virtual VST3 kit lanes for a `.nka`/`.drm` file when the map needs them.
    pub(crate) fn load_imported_and_sync(&mut self, app: &mut Application, expected_map: &Path, path: &Path, preset: DrumMap) -> Result<(), String> {
        let should_create_virtual = matches!(path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("nka" | "drm"))
            && app.document().is_some_and(|d| d.starter_mode == Some(HsStarterMode::Vst3Kit) || visible_lanes(app).is_empty());
        self.load_imported(app, expected_map, preset)?;
        if should_create_virtual && let Some(kit) = self.per_diff.get_mut(expected_map) {
            app.ensure_vst_kit_lanes(&mut kit.preset, true);
        }
        self.persist_per_diff(app);
        self.sync_app(app);
        Ok(())
    }

    pub fn load_builtin(&mut self, app: &mut Application, expected_map: &Path, name: &str) -> Result<(), String> {
        current_mapset(app, expected_map)?;
        let mut preset = read_and_bind_builtin(name, &visible_lanes(app))?;
        defaults::take_sound_defaults(&mut preset, app);
        self.per_diff.insert(expected_map.to_path_buf(), Kit { preset, enabled: true, auto_detected: false });
        self.bump_revision();
        Ok(())
    }

    /// Use the analysis from the open worker while the decoded clips still match.
    /// For replacements, sync_on_document_open collects a fresh analysis from a worker.
    pub fn auto_detect_now(&mut self, app: &Application, expected_map: &Path) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_owned();
        let doc = app.document().ok_or("Open a difficulty first.")?;
        let lanes = visible_lanes(app);
        let hit_counts = hit_counts_for(doc);
        let clips: std::collections::HashMap<_, _> =
            lanes.iter().filter_map(|l| app.playback.samples.get(&l.plays_as()).map(|clip| (l.identity.clone(), clip.clone()))).collect();
        let prepared = &app.playback.drum_sounds;
        if lanes.iter().all(|l| {
            let key = l.plays_as();
            match (clips.get(&l.identity), prepared.get(&key)) {
                (Some(clip), Some(sound)) => sound.matches(clip),
                (None, None) => true,
                _ => false,
            }
        }) {
            let preset = crate::drum_classify::auto_detect_drum_map_with_counts(&lanes, |id| clips.get(id).cloned(), &hit_counts, |_| None, Some(prepared));
            self.per_diff.insert(expected_map.to_path_buf(), Kit { preset, enabled: true, auto_detected: true });
            self.bump_revision();
            return Ok(());
        }
        // Sounds dropped or replaced since open have no analysis yet.
        let pending = doc.pending.clone();
        let defaults = app.shell.preferences.default_samples.clone();
        let (tx, result) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("drum-names".into())
            .spawn(move || {
                let names = if defaults.is_dir() { crate::pending::sample_folder(&defaults) } else { Vec::new() };
                let preset = crate::drum_classify::auto_detect_drum_map_with_counts(
                    &lanes,
                    |id| clips.get(id).cloned(),
                    &hit_counts,
                    |lane| {
                        let path = crate::skin_only::sample_path(lane, &folder, &pending, &defaults, &names).ok()?;
                        dawsu_audio::read_wav_title(&path)
                    },
                    None,
                );
                let _ = tx.send(preset);
            })
            .map_err(|e| e.to_string())?;
        self.detection = Some(Detection { generation: app.document_generation(), history: doc.composer.history.version(), result });
        Ok(())
    }

    fn finish_detection(&mut self, app: &mut Application, generation: u64, history: u64) -> bool {
        let Some(job) = &self.detection else { return false };
        if generation != job.generation || history != job.history {
            self.detection = None;
            return false;
        }
        if app.is_busy() {
            return false;
        }
        let preset = match job.result.try_recv() {
            Ok(preset) => preset,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(_) => {
                self.detection = None;
                return false;
            }
        };
        self.detection = None;
        let Some(path) = app.document().map(|d| d.path.clone()) else { return false };
        let before = self.map_before(app);
        self.per_diff.insert(path.clone(), Kit { preset, enabled: true, auto_detected: true });
        self.carry_colors(app, &path, before.as_ref());
        self.show_active_row_lanes(app);
        self.persist_per_diff(app);
        self.sync_app(app);
        true
    }

    pub fn set_auto_detect(&mut self, app: &mut Application, expected_map: &Path, on: bool) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        self.auto_detect = on;
        if on {
            self.auto_detect_now(app, expected_map)?;
        } else if self.per_diff.get(expected_map).or_else(|| self.mapsets.get(&folder)).is_some_and(|kit| kit.auto_detected) {
            self.load_builtin(app, expected_map, BUILTIN_DRUM_MAPS[0].0)?;
        } else {
            self.bump_revision();
        }
        Ok(())
    }

    pub fn set_hide_unassigned(&mut self, app: &Application, expected_map: &Path, on: bool) -> Result<(), String> {
        current_mapset(app, expected_map)?;
        self.hide_unassigned = on;
        self.bump_revision();
        Ok(())
    }

    pub fn toggle(&mut self, app: &Application, expected_map: &Path, on: bool) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?.to_path_buf();
        if !on {
            self.detection = None;
        }
        if let Some(kit) = self.kit_for_mut(expected_map, &folder) {
            kit.enabled = on;
            self.bump_revision();
        } else if on {
            if self.auto_detect {
                self.auto_detect_now(app, expected_map)?;
            } else {
                let lanes = visible_lanes(app);
                let mut preset = read_and_bind_builtin(BUILTIN_DRUM_MAPS[0].0, &lanes)?;
                defaults::with_sound_defaults(&mut preset, app);
                self.per_diff.insert(expected_map.to_path_buf(), Kit { preset, enabled: true, auto_detected: false });
                self.bump_revision();
            }
        }
        Ok(())
    }

    /// Turns the Drums view on or off. With `Some(path)` it only asks the worker to read the drum
    /// file: `Ok` means the import was requested, not done; `finish_import` reports the outcome.
    pub fn open_or_toggle_and_sync(&mut self, app: &mut Application, expected_map: &Path, preset: Option<&Path>, on: bool) -> Result<(), String> {
        match preset {
            // The file is read on the worker; `finish_import` takes it in.
            Some(path) => return self.request_import(app, expected_map, path, false),
            None => {
                self.toggle(app, expected_map, on)?;
                self.show_active_row_lanes(app);
                self.persist_per_diff(app);
            }
        }
        self.sync_app(app);
        Ok(())
    }

    /// Computes both the DrumView metadata snapshot and (when active and `want_scene`) shown drum
    /// rows directly from `Application`, or using precomputed `scene_lanes` (`(lane_order, [(key, source_key)])`).
    pub fn build_decorated_view(&self, app: &Application, scene_lanes: Option<SceneLaneKeys<'_>>) -> Option<DecoratedDrumView> {
        self.decorated_view(app, scene_lanes, false)
    }

    fn decorated_view(&self, app: &Application, scene_lanes: Option<SceneLaneKeys<'_>>, even_when_off: bool) -> Option<DecoratedDrumView> {
        let document = app.document()?;
        let kit = self.kit_for(document)?;
        crate::drum_view_snapshot::build_decorated_view(
            ViewBuildContext {
                preset: &kit.preset,
                enabled: kit.enabled || even_when_off,
                auto_detect: self.auto_detect,
                hide_unassigned: self.hide_unassigned,
                library: &self.library,
            },
            app,
            scene_lanes,
        )
    }

    /// Convenience helper for UI shells (like `apps/native`) that render directly from `Application`
    /// without building a full JSON scene first.
    pub fn build_view(&self, app: &Application, include_scene: bool) -> Option<DecoratedDrumView> {
        self.build_view_with(app, include_scene, false)
    }

    /// The drum map of this difficulty and its shown drum rows, whether or not the Drums view is
    /// on: Drum Map Setup's sample presets work from Hitsounds mode too.
    pub(crate) fn rows_even_when_off(&self, app: &Application) -> Option<(&DrumMap, DecoratedDrumView)> {
        let kit = self.kit_for(app.document()?)?;
        Some((&kit.preset, self.build_view_with(app, true, true)?))
    }

    fn build_view_with(&self, app: &Application, include_scene: bool, even_when_off: bool) -> Option<DecoratedDrumView> {
        let document = app.document()?;
        if !include_scene {
            return self.build_decorated_view(app, None);
        }
        let c = &document.composer;
        let model = c.hitsounds();
        let used: HashSet<_> = model.moments().iter().flat_map(|m| m.hits()).collect();
        let (lane_order, backing_slots) = lane_header_rows(document, &|lane| used.contains(lane));
        let lane_keys: Vec<(String, String)> = c
            .lanes
            .iter()
            .enumerate()
            .map(|(row, lane)| {
                let slot = backing_slots.get(&row).copied().unwrap_or(lane);
                (scene_lane_key(slot), scene_lane_key(lane))
            })
            .collect();
        self.decorated_view(app, Some((&lane_order, &lane_keys)), even_when_off)
    }
}
