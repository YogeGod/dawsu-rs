use super::{Application, Document, safe_child, sample_watch::file_stamp};
use dawsu_editor_composer::HitKey;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::rules::read_sample_file_name;
use dawsu_osu_format::list_folder;
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};

impl Application {
    /// Keeps `bytes` pending as the new file `name`, without the fader and effects of a deleted
    /// file of that name.
    pub(super) fn add_new_sound(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.doc_session.document.as_mut().ok_or("Open a difficulty first.")?.pending.add(name, bytes)?;
        self.forget_fader_and_effects(&SampleIdentity::File(name.to_owned()));
        Ok(())
    }

    /// Claims a mapset name for `staged` beside `primary_lane`, keeps its bytes pending and
    /// registers its clip. Returns the new lane.
    pub(super) fn stage_backing(&mut self, primary_lane: &SampleIdentity, staged: StagedSample) -> Result<SampleIdentity, String> {
        self.stage_backing_with_policy(primary_lane, staged, false)
    }

    pub(super) fn stage_backing_with_policy(&mut self, primary_lane: &SampleIdentity, staged: StagedSample, drum: bool) -> Result<SampleIdentity, String> {
        let d = self.doc_session.document.as_mut().ok_or("Open a difficulty first.")?;
        let allow_index_one = !drum
            && matches!(
                primary_lane,
                SampleIdentity::Standard { index, .. } if index.get() == 0
            );
        let name = crate::layers::create_backing(d, primary_lane, &staged.ext, &staged.bytes, allow_index_one, drum)?;
        let lane = read_sample_file_name(&name).unwrap_or_else(|| SampleIdentity::File(name.clone()));
        // Keep the staged audio available for redo, but never expose its private backing
        // as a separate row. Once bound it inherits the logical slot's visibility.
        let new_lane = !d.composer.lanes.contains(&lane);
        self.add_new_sound(&name, &staged.bytes)?;
        self.register_samples(vec![(name, staged.clip)], false);
        if new_lane {
            self.doc_session.document.as_mut().expect("open document").composer.history.update_external(|hits| hits.set_lane_hidden(&lane, true));
        }
        Ok(lane)
    }

    /// Stages `staged` directly into the canonical osu! filename for `target_lane` (e.g.
    /// `drum-hitnormal.wav` for index 0/1 or `drum-hitfinish3.wav` for index 3), replacing any
    /// previous staged/on-disk sample for that slot in place so Drums mode never duplicates files.
    pub(super) fn stage_backing_in_slot(&mut self, target_lane: &SampleIdentity, staged: StagedSample) -> Result<SampleIdentity, String> {
        let SampleIdentity::Standard { set, sound, index } = *target_lane else {
            return self.stage_backing(target_lane, staged);
        };
        let target_index = if index.get() == 0 { dawsu_foundation::CustomIndex::new(1) } else { index };
        let lane = SampleIdentity::Standard { set, sound, index: target_index };
        let name = format!("{}.{}", crate::lane_name(&lane), staged.ext);
        let d = self.doc_session.document.as_mut().ok_or("Open a difficulty first.")?;
        let new_lane = !d.composer.lanes.contains(&lane);
        d.pending.replace_in_place(&name, &staged.bytes)?;
        self.register_samples(vec![(name, staged.clip)], false);
        if new_lane {
            self.doc_session.document.as_mut().expect("open document").composer.history.update_external(|hits| hits.set_lane_hidden(&lane, true));
        }
        Ok(lane)
    }

    pub fn lane_add_candidates(&self) -> Vec<SampleIdentity> {
        let Some(document) = self.document() else {
            return Vec::new();
        };
        let composer = &document.composer;
        let model = composer.hitsounds();
        composer
            .lanes
            .iter()
            .filter(|lane| !crate::sound_groups::is_slider_identity(lane) && model.is_lane_hidden(lane) && !model.lane_slots().any(|(_, slot)| slot == *lane))
            .cloned()
            .collect()
    }

    pub fn scan_lane_add_candidates(&self, expected_map: &Path) -> Result<Vec<SampleIdentity>, String> {
        let document = self.lane_edit_document(expected_map)?;
        let mut candidates = self.lane_add_candidates();
        candidates.extend(fresh_lane_files(document)?.into_keys());
        Ok(candidates)
    }

    pub(crate) fn lane_edit_document(&self, expected_map: &Path) -> Result<&Document, String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before editing lanes".into());
        }
        self.document().filter(|doc| doc.path == expected_map).ok_or_else(|| "The difficulty changed while choosing a lane".into())
    }

    pub fn show_lane(&mut self, expected_map: &Path, lane: &SampleIdentity) -> Result<(), String> {
        let doc = self.lane_edit_document(expected_map)?;
        if doc.composer.hitsounds().lane(lane).is_none() {
            let (_, name) = fresh_lane_files(doc)?.remove(lane).ok_or("This lane is no longer available")?;
            let root = doc.path.parent().ok_or("Missing mapset folder")?;
            let path = safe_child(root, &name)?;
            let before = file_stamp(&path).ok_or("This sample could not be read")?;
            let clip = dawsu_audio::decode(&path)?;
            if file_stamp(&path) != Some(before) {
                return Err("The sample changed while it was being read. Choose it again.".into());
            }
            self.register_added_samples(vec![(name, clip)]);
            // Keep the catalog entry and cached audio after Undo, but return it to the Add list.
            let doc = self.doc_session.document.as_mut().expect("open map was just validated");
            doc.composer.history.update_external(|hits| hits.set_lane_hidden(lane, true));
        }
        let doc = self.doc_session.document.as_mut().expect("open map was just validated");
        doc.composer.show_lane(lane);
        let hits = doc.composer.hitsounds();
        let slot = hits.lane_slot(lane).unwrap_or(lane).clone();
        self.restore_active_lane(Some(slot));
        Ok(())
    }

    /// Reveals one or more candidate/hidden lanes as one atomic undo step.
    pub fn show_lanes(&mut self, expected_map: &Path, lanes: &[SampleIdentity]) -> Result<usize, String> {
        if lanes.is_empty() {
            return Ok(0);
        }
        if lanes.len() == 1 {
            self.show_lane(expected_map, &lanes[0])?;
            return Ok(1);
        }
        self.lane_edit_document(expected_map)?;
        let label = format!("Add {} lanes", lanes.len());
        self.doc_session.document.as_mut().expect("open map was just validated").composer.history.begin(&label);
        let mut added = 0usize;
        let mut failed = Vec::new();
        for lane in lanes {
            match self.show_lane(expected_map, lane) {
                Ok(()) => added += 1,
                Err(why) => failed.push(why),
            }
        }
        if let Some(doc) = self.doc_session.document.as_mut()
            && doc.composer.history.is_transaction_open()
        {
            doc.composer.history.commit();
        }
        if added == 0 {
            self.bump_view_revision();
            return Err(failed.into_iter().next().unwrap_or_else(|| "No lanes were added.".into()));
        }
        if !failed.is_empty() {
            self.shell.status = format!("Added {added} of {} lanes ({} skipped).", lanes.len(), failed.len());
        } else {
            self.shell.status = format!("Added {added} lanes.");
        }
        self.bump_view_revision();
        Ok(added)
    }

    /// Adds an external or mapset audio file as a visible lane without writing to the mapset
    /// folder until a hit on that lane is saved.
    ///
    /// - If `source` already lives inside the open mapset folder and matches an existing lane,
    ///   unhides that lane (1 Undo step, 0 duplicate files).
    /// - Otherwise decodes & validates the audio, stages its bytes under a collision-safe
    ///   non-standard filename in `document.pending`, registers the lane, and reveals it in
    ///   1 Undo step (`dirty = false`).
    pub fn add_lane_from_file(&mut self, expected_map: &Path, source: &Path) -> Result<SampleIdentity, String> {
        let doc = self.lane_edit_document(expected_map)?;
        let root = doc.path.parent().ok_or("Missing mapset folder")?.canonicalize().map_err(|e| format!("Opening mapset folder: {e}"))?;
        let canonical = source.canonicalize().map_err(|e| format!("Opening {}: {e}", source.display()))?;
        let raw_ext = canonical
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .filter(|ext| matches!(ext.as_str(), "wav" | "ogg" | "mp3" | "flac"))
            .ok_or("Choose a WAV, OGG, MP3, or FLAC sample.")?;

        // 1. If an osu!-native file is already inside the mapset folder, reuse its existing lane or
        //    register the on-disk file directly without duplicating bytes into pending.
        if raw_ext != "flac" && canonical.starts_with(&root) {
            let hits = doc.composer.hitsounds();
            let existing = hits
                .lanes()
                .iter()
                .find(|lane| match &lane.source {
                    dawsu_hitsounding::LaneSource::File(name) => safe_child(&root, name).ok().as_ref() == Some(&canonical),
                    dawsu_hitsounding::LaneSource::Skin => false,
                })
                .map(|lane| lane.identity.clone());
            if let Some(identity) = existing {
                let doc = self.doc_session.document.as_mut().expect("open map was just validated");
                doc.composer.show_lane(&identity);
                let slot = doc.composer.hitsounds().lane_slot(&identity).unwrap_or(&identity).clone();
                self.restore_active_lane(Some(slot));
                self.shell.status = format!("Added {}", canonical.file_name().unwrap_or_default().to_string_lossy());
                return Ok(identity);
            }
            if let Ok(rel) = canonical.strip_prefix(&root) {
                let rel_name = rel.to_string_lossy().replace('\\', "/");
                let before = file_stamp(&canonical).ok_or("This sample could not be read")?;
                let clip = dawsu_audio::decode(&canonical)?;
                if file_stamp(&canonical) != Some(before) {
                    return Err("The sample changed while it was being read. Choose it again.".into());
                }
                let identity = read_sample_file_name(&rel_name).unwrap_or_else(|| SampleIdentity::File(rel_name.clone()));
                self.register_samples(vec![(rel_name, clip)], false);
                let doc = self.doc_session.document.as_mut().expect("open map was just validated");
                doc.composer.history.update_external(|hits| hits.set_lane_hidden(&identity, true));
                doc.composer.show_lane(&identity);
                self.restore_active_lane(Some(identity.clone()));
                self.shell.status = format!("Added {}", canonical.file_name().unwrap_or_default().to_string_lossy());
                return Ok(identity);
            }
        }

        // 2. External file (or FLAC transcoded to WAV16): validate, decode, stage in pending under a safe non-standard name.
        let (extension, bytes, clip) = stage_sample_source(&canonical)?;
        let original_stem = canonical.file_stem().and_then(|s| s.to_str()).unwrap_or("sample").trim().to_string();
        let (name, used_hash_fallback) = super::layers::create_custom_file_name(doc, &original_stem, &extension, &bytes)?;
        let identity = SampleIdentity::File(name.clone());

        self.add_new_sound(&name, &bytes)?;
        self.register_samples(vec![(name.clone(), clip)], false);

        let doc = self.doc_session.document.as_mut().expect("open map was just validated");
        if used_hash_fallback && !original_stem.is_empty() {
            let mut layout = doc.lane_layout().cloned().unwrap_or_default();
            layout.lane_names.insert(super::project::lane_key(&identity), original_stem.clone());
            layout.normalise();
            doc.lane_layout = Some(layout);
        }
        doc.composer.history.update_external(|hits| hits.set_lane_hidden(&identity, true));
        doc.composer.show_lane(&identity);
        self.restore_active_lane(Some(identity.clone()));
        self.shell.status = format!("Added {original_stem}.{extension}");
        self.bump_view_revision();
        Ok(identity)
    }

    /// Unhides all currently hidden Index-0 default osu! skin lanes in 1 Undo step without
    /// marking the document dirty. Pushes no Undo step when all 12 are already visible.
    pub fn show_default_skin_lanes(&mut self, expected_map: &Path) -> Result<usize, String> {
        let doc = self.lane_edit_document(expected_map)?;
        let skin_lanes: Vec<SampleIdentity> = doc
            .composer
            .hitsounds()
            .lanes()
            .iter()
            .filter(|lane| {
                matches!(
                    lane.identity,
                    SampleIdentity::Standard {
                        sound: dawsu_foundation::Sound::Hit(_),
                        index,
                        ..
                    } if index.get() == 0
                )
            })
            .map(|lane| lane.identity.clone())
            .collect();
        let doc = self.doc_session.document.as_mut().expect("open map was just validated");
        let shown = doc.composer.show_lanes("Show 12 default lanes", &skin_lanes);
        if shown > 0 {
            self.shell.status = format!("Shown {shown} default skin lanes.");
            self.restore_active_lane(None);
        }
        Ok(shown)
    }

    /// Commits a new saved `lane_order` as a single non-dirty Undo step (`"Reorder lanes"`) and
    /// persists the updated lane layout to the session.
    pub fn reorder_lanes(&mut self, order: Vec<String>) -> Result<(), String> {
        self.commit_layout_order("Reorder lanes", |layout| layout.lane_order = order)
    }

    /// Commits a new sample-set folder order (Normal / Soft / Drum) the same way: one non-dirty
    /// Undo step (`"Reorder folders"`, P2-04 S5), saved with the session.
    pub fn reorder_folders(&mut self, order: Vec<String>) -> Result<(), String> {
        self.commit_layout_order("Reorder folders", |layout| layout.folder_order = order)
    }

    /// Sets or clears a sample-set folder header colour (`normal`, `soft`, `drum`) as a single
    /// non-dirty Undo step (`"Folder colour"`), saved with the session.
    pub fn set_folder_color(&mut self, group: &str, color: Option<&str>) -> Result<bool, String> {
        let group = group.trim().to_ascii_lowercase();
        if !matches!(group.as_str(), "normal" | "soft" | "drum") {
            return Err("Unknown sample-set folder".into());
        }
        let cleaned = match color {
            Some(hex) => {
                let hex = hex.trim();
                if !(hex.len() == 7 && hex.starts_with('#') && hex.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)) {
                    return Err("Folder colour must be #rrggbb".into());
                }
                Some(hex.to_ascii_lowercase())
            }
            None => None,
        };
        let before = self.doc_session.document.as_ref().and_then(|d| d.lane_layout.as_ref()).and_then(|l| l.folder_colours.get(&group)).cloned();
        if before == cleaned {
            return Ok(false);
        }
        self.commit_layout_order("Folder colour", |layout| match cleaned {
            Some(hex) => {
                layout.folder_colours.insert(group, hex);
            }
            None => {
                layout.folder_colours.remove(&group);
            }
        })?;
        Ok(true)
    }

    fn commit_layout_order(&mut self, label: &str, edit: impl FnOnce(&mut crate::project::LaneLayout)) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current edit before reordering lanes".into());
        }
        let doc = self.doc_session.document.as_mut().ok_or("No difficulty is open")?;
        let mut next = doc.lane_layout.clone().unwrap_or_default();
        let before = (next.lane_order.clone(), next.folder_order.clone(), next.folder_colours.clone());
        edit(&mut next);
        next.normalise();
        let after = (next.lane_order.clone(), next.folder_order.clone(), next.folder_colours.clone());
        if after == before {
            return Ok(());
        }
        let old_evicted = doc.composer.history.evicted();
        let old_pos = doc.composer.history.position();
        let old_global = old_evicted.saturating_add(old_pos as u64);
        doc.lane_order_history.retain(|&step, _| step > old_evicted && step <= old_global);
        let _ = doc.composer.history.apply::<(), ()>(label, false, |_| Ok(()));
        let new_evicted = doc.composer.history.evicted();
        let new_global = new_evicted.saturating_add(doc.composer.history.position() as u64);
        doc.lane_order_history.retain(|&step, _| step > new_evicted);
        doc.lane_order_history.insert(new_global, (before, after));
        doc.lane_layout = Some(next);
        let _ = self.save_session();
        self.bump_view_revision();
        Ok(())
    }

    fn apply_slot_overwrite_snapshot(&mut self, snap: crate::document::SlotOverwriteSnapshot) {
        if snap.pending.is_none()
            && let Some(doc) = self.doc_session.document.as_mut()
        {
            doc.pending.release(&snap.name);
        }
        match snap.clip {
            Some(clip) => self.register_samples(vec![(snap.name, clip)], false),
            None => {
                self.playback.samples.remove(&snap.lane);
            }
        }
        self.sync_audio();
    }

    pub(crate) fn undo_with_layout(&mut self) -> Result<(), String> {
        let slot = self.active_lane_slot();
        let colors_before = self.snapshot_colors_for_history();
        let mut layout_changed = false;
        let mut undo_key = None;
        {
            let doc = self.doc_session.document.as_mut().ok_or("Open a difficulty first")?;
            let before_pos = doc.composer.history.position();
            let before_key = doc.composer.history.evicted().saturating_add(before_pos as u64);
            let is_reorder = before_pos > 0 && doc.composer.history.steps().get(before_pos - 1).copied().is_some_and(is_layout_step);
            doc.restore_deleted_samples_before_undo(before_pos.saturating_sub(1))?;
            if doc.composer.history.can_undo()
                && let Some((before, _)) = doc.slot_overwrite_history.get(&before_key)
                && let Some(file) = &before.pending
            {
                doc.pending.reclaim_slot(file)?;
            }
            if before_pos > 0 && doc.composer.history.steps()[before_pos - 1] != "Render VST3 drums" {
                doc.drum_history.remove(&before_key);
            }
            doc.composer.undo();
            if doc.composer.history.position() < before_pos {
                undo_key = Some(before_key);
                if is_reorder && let Some((prev_order, _)) = doc.lane_order_history.get(&before_key).cloned() {
                    let mut layout = doc.lane_layout.clone().unwrap_or_default();
                    set_orders(&mut layout, prev_order);
                    layout.normalise();
                    doc.lane_layout = Some(layout);
                    layout_changed = true;
                }
            }
        }
        if let Some(key) = undo_key {
            self.restore_kit_step(key, false);
            self.sync_render_history(key, false);
            self.apply_tick_override_undo(key);
            if let Some((before, _)) = self.doc_session.document.as_ref().and_then(|d| d.slot_overwrite_history.get(&key)).cloned() {
                self.apply_slot_overwrite_snapshot(before);
            }
        }
        self.sync_colors_after_history_step(colors_before);
        self.restore_active_lane(slot);
        if layout_changed {
            let _ = self.save_session();
        }
        self.sync_document_volume_line();
        self.resync_shared_base_track_snapshot();
        Ok(())
    }

    pub(crate) fn redo_with_layout(&mut self) -> Result<(), String> {
        let slot = self.active_lane_slot();
        let colors_before = self.snapshot_colors_for_history();
        let mut layout_changed = false;
        let mut redo_key = None;
        let mut is_apply = false;
        {
            let doc = self.doc_session.document.as_mut().ok_or("Open a difficulty first")?;
            let before_pos = doc.composer.history.position();
            let next_key = doc.composer.history.evicted().saturating_add(before_pos as u64 + 1);
            if doc.composer.history.can_redo()
                && let Some((_, after)) = doc.slot_overwrite_history.get(&next_key)
                && let Some(file) = &after.pending
            {
                doc.pending.reclaim_slot(file)?;
            }
            if doc.composer.history.can_redo() && doc.composer.history.steps()[before_pos] == "Render VST3 drums" {
                doc.restore_render(next_key)?;
            } else {
                doc.drum_history.remove(&next_key);
            }
            doc.composer.redo();
            let after_pos = doc.composer.history.position();
            if after_pos > before_pos {
                let after_key = doc.composer.history.evicted().saturating_add(after_pos as u64);
                redo_key = Some(after_key);
                let step = doc.composer.history.steps()[after_pos - 1].to_owned();
                is_apply = step == crate::base_layer::APPLY_STEP;
                let is_reorder = is_layout_step(&step);
                if is_reorder && let Some((_, next_order)) = doc.lane_order_history.get(&after_key).cloned() {
                    let mut layout = doc.lane_layout.clone().unwrap_or_default();
                    set_orders(&mut layout, next_order);
                    layout.normalise();
                    doc.lane_layout = Some(layout);
                    layout_changed = true;
                }
            }
        }
        if let Some(key) = redo_key {
            self.restore_kit_step(key, true);
            self.sync_render_history(key, true);
            self.apply_tick_override_redo(key);
            if let Some((_, after)) = self.doc_session.document.as_ref().and_then(|d| d.slot_overwrite_history.get(&key)).cloned() {
                self.apply_slot_overwrite_snapshot(after);
            }
        }
        self.sync_colors_after_history_step(colors_before);
        self.restore_active_lane(slot);
        if layout_changed {
            let _ = self.save_session();
        }
        self.sync_document_volume_line();
        if is_apply {
            self.resync_shared_base_track_snapshot();
        } else {
            // What comes back was changed by hand.
            self.record_shared_base_overrides_if_needed();
        }
        Ok(())
    }

    pub(crate) fn apply_lane_order_for_history_jump(&mut self, from_pos: usize, to_pos: usize) {
        let mut layout_changed = false;
        if let Some(doc) = self.doc_session.document.as_mut() {
            let evicted = doc.composer.history.evicted();
            let steps = doc.composer.history.steps();
            let reorder_steps: Vec<bool> = steps.into_iter().map(is_layout_step).collect();
            if to_pos < from_pos {
                for step in ((to_pos + 1)..=from_pos).rev() {
                    let key = evicted.saturating_add(step as u64);
                    if reorder_steps.get(step - 1).copied().unwrap_or(false)
                        && let Some((prev_order, _)) = doc.lane_order_history.get(&key).cloned()
                    {
                        let mut layout = doc.lane_layout.clone().unwrap_or_default();
                        set_orders(&mut layout, prev_order);
                        layout.normalise();
                        doc.lane_layout = Some(layout);
                        layout_changed = true;
                    }
                }
            } else if to_pos > from_pos {
                for step in (from_pos + 1)..=to_pos {
                    let key = evicted.saturating_add(step as u64);
                    if reorder_steps.get(step - 1).copied().unwrap_or(false)
                        && let Some((_, next_order)) = doc.lane_order_history.get(&key).cloned()
                    {
                        let mut layout = doc.lane_layout.clone().unwrap_or_default();
                        set_orders(&mut layout, next_order);
                        layout.normalise();
                        doc.lane_layout = Some(layout);
                        layout_changed = true;
                    }
                }
            }
        }
        if layout_changed {
            let _ = self.save_session();
        }
    }

    pub fn delete_lane(&mut self, expected_map: &Path, lane: &SampleIdentity, expected_revision: u64) -> Result<(), String> {
        let slot = self.active_lane_slot();
        let doc = self.lane_edit_document(expected_map)?;
        if doc.composer.history.version() != expected_revision {
            return Err("The hits changed before deletion. Review the lane again".into());
        }
        let hits = doc.composer.hitsounds();
        let name = lane_label(doc, hits.lane_slot(lane).unwrap_or(lane));
        let count = hits.moments().iter().filter(|moment| moment.has_hit(lane)).count();
        let links = super::sound_sets::live_placements(hits);
        let doc = self.doc_session.document.as_mut().expect("open map was just validated");
        doc.composer.delete_lane(lane)?;
        let broken = links - super::sound_sets::live_placements(doc.composer.hitsounds());
        self.restore_active_lane(slot);
        let mut status = match count {
            0 => format!("Removed {name}."),
            1 => format!("Removed {name} and 1 hit."),
            _ => format!("Removed {name} and {count} hits."),
        };
        // A sound set placement whose added hits were all on removed lanes links nothing any more.
        match broken {
            0 => {}
            1 => status.push_str(" 1 saved hit link no longer applies."),
            _ => status.push_str(&format!(" {broken} saved hit links no longer apply.")),
        }
        if count > 0 || broken > 0 {
            status.push_str(" Undo restores them.");
        }
        self.shell.status = status;
        self.bump_view_revision();
        Ok(())
    }

    /// Clones `lane`'s sample file to the next numbered variant (`name2.ext`, `name3.ext`, ...)
    /// in the mapset folder and adds it as a visible lane right after `lane`.
    pub fn clone_sample_variant(&mut self, lane: usize) -> Result<SampleIdentity, String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before cloning a sample variant.".into());
        }
        let doc = self.document().ok_or("Open a difficulty first.")?;
        let expected_map = doc.path.clone();
        let source_identity = doc.composer.lanes.get(lane).cloned().ok_or("Choose a valid lane to clone.")?;
        if matches!(source_identity, SampleIdentity::Standard { sound: dawsu_foundation::Sound::Slider(_), .. }) {
            return Err("Slider body samples cannot be cloned here.".into());
        }
        let hits = doc.composer.hitsounds();
        let slot = hits.lane_slot(&source_identity).unwrap_or(&source_identity);
        let source_name = match &hits.lane(slot).or_else(|| hits.lane(&source_identity)).ok_or("This lane has no sample entry.")?.source {
            dawsu_hitsounding::LaneSource::File(name) => name.clone(),
            dawsu_hitsounding::LaneSource::Skin => {
                return Err("Only mapset sample files can be cloned as numbered variants.".into());
            }
        };
        let root = expected_map.parent().ok_or("Missing mapset folder")?;
        let source_path = if let Some(pending) = doc.pending.files().find(|f| f.name.eq_ignore_ascii_case(&source_name)) {
            pending.path.clone()
        } else {
            safe_child(root, &source_name)?
        };
        let bytes = std::fs::read(&source_path).map_err(|e| format!("Reading {source_name}: {e}"))?;
        let clip = dawsu_audio::decode(&source_path)?;
        let ext = Path::new(&source_name)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .filter(|e| matches!(e.as_str(), "wav" | "ogg" | "mp3"))
            .unwrap_or_else(|| "wav".to_string());
        let variant_name = super::layers::create_backing(doc, &source_identity, &ext, &bytes, false, false)?;
        let variant_identity = read_sample_file_name(&variant_name).unwrap_or_else(|| SampleIdentity::File(variant_name.clone()));
        self.add_new_sound(&variant_name, &bytes)?;
        self.register_samples(vec![(variant_name.clone(), clip)], false);
        let doc = self.doc_session.document.as_mut().expect("open map was just validated");
        doc.composer.history.update_external(|hits| hits.set_lane_hidden(&variant_identity, true));
        doc.composer.show_lane(&variant_identity);
        if let Some(pos) = doc.composer.lanes.iter().position(|l| l == &variant_identity) {
            doc.composer.lanes.remove(pos);
        }
        let insert_at = (lane + 1).min(doc.composer.lanes.len());
        doc.composer.lanes.insert(insert_at, variant_identity.clone());
        self.editor_view.active_lane = insert_at;
        self.shell.status = format!("Cloned {source_name} as {variant_name}.");
        self.bump_view_revision();
        Ok(variant_identity)
    }

    /// Moves every second selected hit on `from_lane` (chronologically) onto `to_lane`
    /// as a single undoable edit. Returns how many moved and how many stayed.
    pub fn alternate_variants(&mut self, from_lane: usize, to_lane: usize) -> Result<(usize, usize), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before alternating variants.".into());
        }
        if from_lane == to_lane {
            return Err("Choose two different lanes to alternate.".into());
        }
        let doc = self.doc_session.document.as_mut().ok_or("Open a difficulty first.")?;
        let from_id = doc.composer.lanes.get(from_lane).cloned().ok_or("Source lane is unavailable.")?;
        let to_id = doc.composer.lanes.get(to_lane).cloned().ok_or("Target variant lane is unavailable.")?;
        let moments = doc.composer.hitsounds().moments();
        let on_lane = |key: &&HitKey| key.lane == from_id && moments.get(key.moment).is_some_and(|m| m.has_hit(&from_id));
        let selected = doc.composer.selected.items().iter().filter(on_lane).count();
        let moved = doc.composer.alternate_lane_hits(&from_id, &to_id);
        if moved == 0 {
            return Err("Nothing moved. Select two or more hits on this lane, at times where the next lane is empty.".into());
        }
        let from_name = lane_label(doc, &from_id);
        let to_name = lane_label(doc, &to_id);
        let stayed = selected / 2 - moved;
        let hits = if moved == 1 { "hit" } else { "hits" };
        let note = match stayed {
            0 => String::new(),
            1 => format!(" 1 stayed: {to_name} already has a hit there."),
            n => format!(" {n} stayed: {to_name} already has hits there."),
        };
        self.shell.status = format!("Alternated {moved} {hits} from {from_name} to {to_name}.{note}");
        self.bump_view_revision();
        Ok((moved, stayed))
    }
}

/// Computes the next free numbered variant filename (e.g. `soft-hitwhistle.wav` ->
/// `soft-hitwhistle2.wav`, `soft-hitwhistle2.wav` -> `soft-hitwhistle3.wav`), checking
/// `existing_names` case-insensitively.
#[cfg(test)]
pub fn next_numbered_variant_name(existing_names: &[String], source_name: &str) -> String {
    let (stem, ext) = match source_name.rfind('.') {
        Some(dot) if dot > 0 => (&source_name[..dot], Some(&source_name[dot..])),
        _ => (source_name, None),
    };
    let digit_start = stem.char_indices().rev().take_while(|(_, ch)| ch.is_ascii_digit()).last().map(|(idx, _)| idx).unwrap_or(stem.len());
    let (base, mut next_num) = if digit_start < stem.len() && digit_start > 0 {
        let parsed = stem[digit_start..].parse::<u32>().unwrap_or(1);
        (&stem[..digit_start], parsed.saturating_add(1).max(2))
    } else {
        (stem, 2)
    };
    loop {
        let candidate = match ext {
            Some(ext) => format!("{base}{next_num}{ext}"),
            None => format!("{base}{next_num}"),
        };
        if !existing_names.iter().any(|name| name.eq_ignore_ascii_case(&candidate)) {
            return candidate;
        }
        next_num = next_num.saturating_add(1);
    }
}

/// A lane's name as its header shows it: the mapper's own name, else the sound and its number
/// ("Finish 3"), else a map file's name. app.js's `laneSound` names lanes the same way.
/// The (lane order, folder order, folder colours) a layout step moves between.
pub(crate) type LayoutOrders = (Vec<String>, Vec<String>, std::collections::BTreeMap<String, String>);

fn is_layout_step(label: &str) -> bool {
    matches!(label, "Reorder lanes" | "Reorder folders" | "Folder colour")
}

fn set_orders(layout: &mut crate::project::LaneLayout, (lanes, folders, folder_colours): LayoutOrders) {
    layout.lane_order = lanes;
    layout.folder_order = folders;
    layout.folder_colours = folder_colours;
}

pub(crate) fn lane_label(document: &Document, lane: &SampleIdentity) -> String {
    use dawsu_foundation::{Hitsound, SliderSound, Sound};
    if let Some(name) = document.lane_layout().and_then(|layout| layout.lane_names.get(&super::project::lane_key(lane))) {
        return name.clone();
    }
    match lane {
        SampleIdentity::File(name) => name.clone(),
        SampleIdentity::Standard { sound, index, .. } => {
            let sound = match sound {
                Sound::Hit(Hitsound::Normal) => "Normal",
                Sound::Hit(Hitsound::Whistle) => "Whistle",
                Sound::Hit(Hitsound::Finish) => "Finish",
                Sound::Hit(Hitsound::Clap) => "Clap",
                Sound::Slider(SliderSound::Slide) => "Slide",
                Sound::Slider(SliderSound::Whistle) => "Slide whistle",
                Sound::Slider(SliderSound::Tick) => "Tick",
            };
            if index.get() > 1 { format!("{sound} {}", index.get()) } else { sound.to_owned() }
        }
    }
}

/// Files on disk not yet lanes, so it reads the folder alone.
#[allow(clippy::disallowed_methods)]
fn fresh_lane_files(document: &Document) -> Result<BTreeMap<SampleIdentity, (usize, String)>, String> {
    let root = document.path.parent().ok_or("Missing mapset folder")?;
    let known: HashSet<_> = document.files.iter().map(String::as_str).collect();
    let song = document.file.general("AudioFilename").map(|name| name.replace('\\', "/"));
    let mut candidates = BTreeMap::new();
    for name in list_folder(root).map_err(|error| error.to_string())? {
        if known.contains(name.as_str()) || song.as_ref().is_some_and(|song| song.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let Some(extension) = Path::new(&name).extension() else {
            continue;
        };
        let Some(rank) = ["wav", "mp3", "ogg"].into_iter().position(|kind| extension.eq_ignore_ascii_case(kind)) else {
            continue;
        };
        let lane = read_sample_file_name(&name).unwrap_or_else(|| SampleIdentity::File(name.clone()));
        if crate::sound_groups::is_slider_identity(&lane) || document.composer.hitsounds().lane(&lane).is_some() || safe_child(root, &name).is_err() {
            continue;
        }
        let choice = candidates.entry(lane).or_insert((rank, name.clone()));
        if rank < choice.0 {
            *choice = (rank, name);
        }
    }
    Ok(candidates)
}

/// Decodes an audio sample file (`.wav`, `.ogg`, `.mp3`, `.flac`) and returns `(extension, bytes, clip)`
/// suitable for staging into an osu! mapset. `.flac` and `.mp3` inputs are transcoded cleanly to
/// 16-bit PCM WAV: osu! does not play `.flac` hitsounds, and the Ranking Criteria bar `.mp3` ones.
pub(crate) fn stage_sample_source(source: &Path) -> Result<(String, Vec<u8>, std::sync::Arc<dawsu_audio::AudioClip>), String> {
    let raw_ext = source
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|ext| matches!(ext.as_str(), "wav" | "ogg" | "mp3" | "flac"))
        .ok_or("Choose a WAV, OGG, MP3, or FLAC sample.")?;
    let bytes = std::fs::read(source).map_err(|e| format!("Reading sample: {e}"))?;
    let staged = stage_sample_bytes(&raw_ext, bytes.clone())?;
    if !std::fs::read(source).is_ok_and(|current| current == bytes) {
        return Err("The sample changed while it was being read. Choose it again.".into());
    }
    Ok((staged.ext, staged.bytes, staged.clip))
}

/// A sample decoded and ready for `pending.add`: `bytes` are what the mapset file will hold.
#[derive(Clone)]
pub(crate) struct StagedSample {
    pub ext: String,
    pub bytes: Vec<u8>,
    pub clip: std::sync::Arc<dawsu_audio::AudioClip>,
}

/// Decodes in-memory sample bytes of type `ext`; `.flac` and `.mp3` become 16-bit PCM WAV, as in
/// [`stage_sample_source`].
pub(crate) fn stage_sample_bytes(ext: &str, bytes: Vec<u8>) -> Result<StagedSample, String> {
    let clip = dawsu_audio::decode_bytes(bytes.clone(), Some(ext))?;
    if ext == "flac" || ext == "mp3" {
        let wav = encode_clip_wav16(&clip)?;
        return Ok(StagedSample { ext: "wav".into(), bytes: wav, clip });
    }
    Ok(StagedSample { ext: ext.into(), bytes, clip })
}

/// The audio type of sample bytes, from their first bytes; `None` for anything else.
pub(crate) fn sniff_audio_ext(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [b'R', b'I', b'F', b'F', ..] => Some("wav"),
        [b'O', b'g', b'g', b'S', ..] => Some("ogg"),
        [b'f', b'L', b'a', b'C', ..] => Some("flac"),
        [b'I', b'D', b'3', ..] => Some("mp3"),
        [0xFF, second, ..] if second & 0xE0 == 0xE0 => Some("mp3"),
        _ => None,
    }
}

fn encode_clip_wav16(clip: &dawsu_audio::AudioClip) -> Result<Vec<u8>, String> {
    let channels = u16::try_from(clip.channels.max(1)).map_err(|_| "Unsupported channel count")?;
    let block_align = channels.checked_mul(2).ok_or("Unsupported channel count")?;
    let rate = clip.sample_rate.max(1);
    let byte_rate = rate.checked_mul(u32::from(block_align)).ok_or("Unsupported sample rate")?;
    let data_bytes = clip.samples.len().checked_mul(2).and_then(|n| u32::try_from(n).ok()).ok_or("Sample is too long to encode as WAV")?;
    let riff_size = 36u32.checked_add(data_bytes).ok_or("Sample is too long to encode as WAV")?;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for &sample in &clip.samples {
        let s = if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 };
        wav.extend_from_slice(&((s * 32767.0).round() as i16).to_le_bytes());
    }
    Ok(wav)
}

#[cfg(test)]
mod tests {
    use super::{encode_clip_wav16, next_numbered_variant_name};
    use crate::Application;
    use dawsu_test_support::Scratch;

    #[test]
    fn numbered_variant_increments_and_avoids_case_insensitive_collisions() {
        let existing = vec!["soft-hitwhistle.wav".to_owned(), "SOFT-HITWHISTLE2.WAV".to_owned()];
        assert_eq!(next_numbered_variant_name(&existing, "soft-hitwhistle.wav"), "soft-hitwhistle3.wav");
        assert_eq!(next_numbered_variant_name(&existing, "soft-hitwhistle2.wav"), "soft-hitwhistle3.wav");
        assert_eq!(next_numbered_variant_name(&[], "drum-snare.wav"), "drum-snare2.wav");
    }

    #[test]
    fn encode_clip_wav16_roundtrips_and_sanitizes_non_finite_samples() {
        let clip = dawsu_audio::AudioClip { samples: vec![0.0, 0.5, -0.5, f32::NAN, f32::INFINITY, -2.0], channels: 2, sample_rate: 44_100 };
        let wav = encode_clip_wav16(&clip).expect("valid wav16");
        let decoded = dawsu_audio::decode_bytes(wav, Some("wav")).expect("decodes wav16");
        assert_eq!(decoded.channels, 2);
        assert_eq!(decoded.sample_rate, 44_100);
        assert_eq!(decoded.samples.len(), 6);
        assert!(decoded.samples[3].abs() < 1e-4, "NaN must encode as silence");
        assert!(decoded.samples[4].abs() < 1e-4, "Inf must encode as silence");
        assert!((decoded.samples[1] - 0.5).abs() < 0.01);
        assert!((decoded.samples[5] + 1.0).abs() < 0.01);
    }

    #[test]
    fn lane_reorder_undo_survives_max_history_evictions_from_normal_edits() {
        let scratch = Scratch::new("lane-reorder-eviction");
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(
            &map,
            "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n\
             [TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
        )
        .unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }

        // Push 10 edits, then a lane reorder, then 250 more edits (> MAX_HISTORY_STEPS = 256)
        // so the oldest steps evict while the lane reorder remains inside the retained history.
        let push_noop = |app: &mut Application| {
            let doc = app.doc_session.document.as_mut().unwrap();
            let _ = doc.composer.history.apply::<(), ()>("Edit hit", false, |_| Ok(()));
        };
        for _ in 0..10 {
            push_noop(&mut app);
        }
        let reordered = vec!["Skin|normal-hitclap".to_owned(), "Skin|normal-hitnormal".to_owned()];
        app.reorder_lanes(reordered.clone()).unwrap();
        assert_eq!(app.document().unwrap().lane_layout().unwrap().lane_order, reordered);
        for _ in 0..250 {
            push_noop(&mut app);
        }
        assert!(app.document().unwrap().composer.history.evicted() > 0);
        // Undo the 250 edits, then undo the retained lane reorder.
        for _ in 0..250 {
            app.undo_with_layout().unwrap();
        }
        assert_eq!(app.document().unwrap().lane_layout().unwrap().lane_order, reordered);
        app.undo_with_layout().unwrap();
        assert!(
            app.document().unwrap().lane_layout().unwrap().lane_order.is_empty(),
            "undoing a retained lane reorder after MAX_HISTORY_STEPS evictions must restore prior order"
        );
        app.redo_with_layout().unwrap();
        assert_eq!(app.document().unwrap().lane_layout().unwrap().lane_order, reordered);
    }

    #[test]
    fn show_lanes_reveals_multiple_hidden_lanes_in_one_undo_step() {
        let scratch = Scratch::new("show-lanes-atomic");
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(
            &map,
            "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n\
             [TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
        )
        .unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }

        let map = app.document().unwrap().path.clone();
        let candidates = app.lane_add_candidates();
        assert!(candidates.len() >= 2, "expected at least 2 hidden skin candidates");
        let pick = vec![candidates[0].clone(), candidates[1].clone()];
        let added = app.show_lanes(&map, &pick).unwrap();
        assert_eq!(added, 2);
        for lane in &pick {
            assert!(!app.document().unwrap().composer.hitsounds().is_lane_hidden(lane));
        }
        // Single Undo hides both lanes together.
        app.undo_with_layout().unwrap();
        for lane in &pick {
            assert!(app.document().unwrap().composer.hitsounds().is_lane_hidden(lane));
        }
    }

    #[test]
    fn set_folder_color_validates_persists_and_undoes_without_dirtying_osu() {
        let scratch = Scratch::new("folder-color-undo");
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(
            &map,
            "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n\
             [TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
        )
        .unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(app.set_folder_color("invalid", Some("#ef4444")).is_err());
        assert!(app.set_folder_color("soft", Some("not-hex")).is_err());

        assert!(app.set_folder_color("soft", Some("#EF4444")).unwrap());
        assert!(!app.document().unwrap().composer.dirty(), "folder colour must not dirty the .osu file");
        assert_eq!(app.document().unwrap().lane_layout().unwrap().folder_colours.get("soft").map(String::as_str), Some("#ef4444"));

        // Undo restores default (no colour), Redo restores #ef4444.
        app.undo_with_layout().unwrap();
        assert!(!app.document().unwrap().lane_layout().unwrap().folder_colours.contains_key("soft"));
        app.redo_with_layout().unwrap();
        assert_eq!(app.document().unwrap().lane_layout().unwrap().folder_colours.get("soft").map(String::as_str), Some("#ef4444"));

        // Resetting clears it.
        assert!(app.set_folder_color("soft", None).unwrap());
        assert!(!app.document().unwrap().lane_layout().unwrap().folder_colours.contains_key("soft"));
    }
}
