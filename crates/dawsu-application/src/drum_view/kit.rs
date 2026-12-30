use super::{DecoratedDrumView, DrumView, Kit, SceneLaneKeys, current_mapset, defaults, hit_counts_for, visible_lanes};
use crate::drum_library::{self, apply_persisted_mutes, bind_preset_lanes, read_and_bind_builtin};
use crate::drum_view_snapshot::ViewBuildContext;
use crate::presentation::{lane_header_rows, scene_lane_key};
use crate::{Application, HsStarterMode};
use dawsu_hitsounding::drums::{AUTO_DETECTED_KIT_ID, BUILTIN_DRUM_MAPS, DEFAULT_OSU_KIT_NAME, DrumMap, DrumRow, default_note, read_dawsudrum};
use std::{collections::HashSet, path::Path};

impl DrumView {
    /// Ensures the active document has an initialized drum kit (e.g. when Drum Map Setup is opened
    /// from the menu while in Hitsounds mode) without forcing the timeline into Drums mode.
    pub fn ensure_initialized(&mut self, app: &mut Application, expected_map: &Path) -> Result<(), String> {
        self.library.ensure_loaded(app.data_root());
        current_mapset(app, expected_map)?;
        if self.per_diff.contains_key(expected_map) {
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

    /// A difficulty was opened. When unsaved hits were dropped since its drum map was cached, its
    /// rows are on other lanes there than in the session file, which has those of the saved hits.
    fn forget_dropped_lanes(&mut self, app: &Application) {
        let Some(path) = app.document().map(|doc| doc.path.clone()) else { return };
        let saved = app.saved_drum_map().0.and_then(|json| read_dawsudrum(json).ok());
        // A discarded kit can have replaced the entire setup, even on a map without
        // any saved rows. Rebuild both the visible and suspended kit from this open.
        let full = |kit: &Kit| super::is_full_kit(&kit.preset);
        if self.per_diff.get(&path).is_some_and(full)
            || self.default_mode_saved_kit.get(&path).and_then(Option::as_ref).is_some_and(full)
            || saved.as_ref().is_some_and(super::is_full_kit)
        {
            self.per_diff.remove(&path);
            self.default_mode_saved_kit.remove(&path);
            return;
        }
        let Some(mut saved) = saved else { return };
        saved.audio = Vec::new();
        let is_virtual = |lane: &Option<String>| {
            lane.as_deref().and_then(|key| key.strip_prefix("BeatmapFile|")).is_some_and(|file| file.starts_with(crate::app_drum_vst::VST_DRUM_LANE_PREFIX))
        };
        // Rows on an old `vst-drum-*` lane move on open, and the session file has that only later.
        let is_stale = |kit: &Kit| {
            let moved = |old: &DrumRow| !is_virtual(&old.lane) && kit.preset.rows.iter().any(|row| row.id == old.id && row.lane != old.lane);
            kit.preset.id == saved.id && saved.rows.iter().any(moved)
        };
        if self.per_diff.get(&path).is_some_and(is_stale) {
            self.per_diff.remove(&path);
        }
        // Default Hitsounding shows its own drum map and keeps this one for later.
        if let Some(Some(kit)) = self.default_mode_saved_kit.get_mut(&path)
            && is_stale(kit)
        {
            kit.preset = saved.clone();
        }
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
            let mut changed = false;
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
        if std::mem::replace(&mut self.last_open, app.doc_session.opens) != app.doc_session.opens {
            self.forget_dropped_lanes(app);
        }
        if let Some((path, starter_mode)) = app.document().map(|doc| (doc.path.clone(), doc.starter_mode)) {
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

    /// Takes a drum file `path` read on the worker in as the difficulty's drum map (Drums panel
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

    pub fn auto_detect_now(&mut self, app: &Application, expected_map: &Path) -> Result<(), String> {
        let folder = current_mapset(app, expected_map)?;
        let doc = app.document().ok_or("Open a difficulty first.")?;
        let lanes = visible_lanes(app);
        let prepared = |lane: &dawsu_hitsounding::Lane| {
            let key = lane.plays_as();
            let clip = app.playback.samples.get(&key)?;
            app.playback.drum_sounds.get(&key).filter(|s| s.matches(clip))
        };
        let mut preset = crate::drum_classify::auto_detect_drum_map_with_counts(
            &lanes,
            |id| app.lane_clip(id),
            &hit_counts_for(doc),
            |lane| {
                if let Some(sound) = prepared(lane) {
                    return sound.title.clone();
                }
                app.playback.samples.get(&lane.plays_as())?;
                let defaults = &app.shell.preferences.default_samples;
                let path = crate::skin_only::sample_path(lane, folder, &doc.pending, defaults, &[]).ok()?;
                dawsu_audio::read_wav_title(&path)
            },
            |lane, clip| prepared(lane).map_or_else(|| dawsu_sample_analysis::drum_classify::extract_features(clip), |s| s.features),
        );
        preset.id = self.detected_id(expected_map, &preset.name, app.project_id());
        self.per_diff.insert(expected_map.to_path_buf(), Kit { preset, enabled: true, auto_detected: true });
        self.bump_revision();
        Ok(())
    }

    /// The id for the drum map that Auto-detect made for this difficulty: the one it had before, else
    /// a new one. The preferences keep a row's own default under it, so no two detected maps share one.
    fn detected_id(&mut self, map: &Path, name: &str, project: Option<&str>) -> String {
        let own = |kit: &&Kit| kit.preset.name == name && !self.library.contains_id(&kit.preset.id);
        let shown = || self.per_diff.get(map).filter(own).map(|kit| kit.preset.id.clone());
        let id = match self.detected_ids.get(map).cloned().or_else(shown) {
            Some(id) if id == AUTO_DETECTED_KIT_ID => defaults::detected_key(map, project),
            Some(id) => id,
            None => self.library.next_guid(&HashSet::new()),
        };
        self.detected_ids.insert(map.to_path_buf(), id.clone());
        id
    }

    pub fn set_auto_detect(&mut self, app: &mut Application, expected_map: &Path, on: bool) -> Result<(), String> {
        current_mapset(app, expected_map)?;
        self.auto_detect = on;
        if on {
            self.auto_detect_now(app, expected_map)?;
        } else if self.per_diff.get(expected_map).is_some_and(|kit| kit.auto_detected) {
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
        current_mapset(app, expected_map)?;
        if let Some(kit) = self.kit_for_mut(expected_map) {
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

    /// `include_scene` matches the rows to the open difficulty's lanes and their header order.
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
