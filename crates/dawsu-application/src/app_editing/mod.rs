mod named_backing;
mod pointer;
mod strokes;
mod target;

use crate::editor_meter::EditorTimeSignature;
use crate::{Application, LaneLayout, PointerPhase, controller, layers, safe_child, shortcuts};
use dawsu_editor::commands::{EditorScope, HelpGroup, KeyOutcome, RunOutcome};
use dawsu_editor::keys::KeyChord;
use dawsu_editor::tools::{PointerInput, PointerSurface, ToolKind};
use dawsu_editor_composer::HitKey;
use dawsu_foundation::{SampleIdentity, Sound};
use dawsu_hitsounding::LaneSource;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use target::{SamplesRowTarget, resolve_volume_lanes};

/// The sound to put on a lane: the unsaved one of the map, else the picked file.
fn stage(unsaved: Option<crate::unsaved_sample::UnsavedSample>, source: &Path) -> Result<crate::lane_edit::StagedSample, String> {
    match unsaved {
        Some(unsaved) => unsaved.staged(),
        None => crate::lane_edit::stage_sample_source(source).map(|(ext, bytes, clip)| crate::lane_edit::StagedSample { ext, bytes, clip }),
    }
}

impl Application {
    pub fn set_lane_layout(&mut self, mut layout: LaneLayout) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current edit before changing the lane layout".into());
        }
        let document = self.doc_session.document.as_mut().ok_or("No difficulty is open")?;
        layout.normalise();
        let colours_changed = document.lane_layout.as_ref().is_none_or(|prev| prev.lane_colours != layout.lane_colours);
        if colours_changed {
            Self::sync_hitsounds_from_lane_layout(document, &layout);
        }
        document.lane_layout = Some(layout);
        self.bump_view_revision();
        Ok(())
    }

    pub fn set_time_signatures(&mut self, signatures: Vec<EditorTimeSignature>) -> Result<(), String> {
        if self.jobs.busy {
            return Err("Wait for the current job before changing time signatures".into());
        }
        if !signatures.iter().all(EditorTimeSignature::valid) {
            return Err("Each time signature needs a bar of 1 or later, 1–32 beats, and a beat unit of 1, 2, 4, 8 or 16.".into());
        }
        let document = self.doc_session.document.as_mut().ok_or("Open a difficulty first")?;
        document.update_time_signatures(signatures);
        self.bump_view_revision();
        Ok(())
    }

    pub fn auto_fix_problem(&mut self, time_ms: f64) -> bool {
        if self.jobs.busy || self.is_stroke_open() {
            return false;
        }
        let outcome = self.doc_session.document.as_mut().and_then(|d| d.composer.auto_fix_at(time_ms));
        if let Some(msg) = outcome {
            self.shell.status = msg;
            self.refresh_recovery_edit();
            self.bump_view_revision();
            true
        } else {
            false
        }
    }

    pub fn set_hs_mode(&mut self, hs: bool) {
        if self.jobs.busy {
            return;
        }
        if let Some(d) = self.doc_session.document.as_mut() {
            d.hs_mode = hs;
        }
        self.refresh_recovery_edit();
        self.bump_view_revision();
    }

    pub fn select_hit(&mut self, key: HitKey, add: bool) {
        self.editor_view.song_object_selection.clear();
        if let Some(d) = self.doc_session.document.as_mut() {
            if add {
                d.composer.selected.add(key);
            } else {
                d.composer.selected.replace([key]);
            }
            self.bump_view_revision();
        }
    }

    pub fn command(&mut self, id: &str) {
        let catalogue = self.shell.catalogue.clone();
        if let RunOutcome::Failed { message, .. } = catalogue.run(self, id, EditorScope::Hitsound) {
            self.shell.error = Some(message);
        }
        self.refresh_recovery_edit();
        self.bump_view_revision();
    }

    pub fn key(&mut self, chord: KeyChord) {
        let catalogue = self.shell.catalogue.clone();
        let keymap = self.shell.keymap.clone();
        if let KeyOutcome::Command { outcome: RunOutcome::Failed { message, .. }, .. } = catalogue.handle_key(self, &keymap, chord, EditorScope::Hitsound) {
            self.shell.error = Some(message);
        }
        self.refresh_recovery_edit();
        self.bump_view_revision();
    }

    pub fn key_with_lane_view(&mut self, chord: KeyChord, path: PathBuf, rows: Vec<usize>, span: f64) {
        self.editor_view.key_lane_view = Some((path, rows, span));
        self.key(chord);
        self.editor_view.key_lane_view = None;
    }

    /// The open map, its lanes on the screen from top to bottom and the time span on the screen in
    /// ms, for a command that goes to the lane above or below.
    pub fn set_lane_view(&mut self, view: Option<(PathBuf, Vec<usize>, f64)>) {
        self.editor_view.key_lane_view = view;
    }

    pub fn help(&self) -> Vec<HelpGroup> {
        self.shell.catalogue.help(&self.shell.keymap)
    }

    pub fn choose_key_preset(&mut self, preset: &str) {
        self.shell.preferences.key_preset = preset.into();
        self.shell.keymap = shortcuts::keymap(self.shell.catalogue.definitions(), &self.shell.preferences);
        self.shell.first_launch = false;
        self.save_preferences();
        self.bump_view_revision();
    }

    /// Replaces the active lane's editable hits, retaining its logical slot.
    /// In Drums view, consolidates all lanes merged into that drum row in one undoable step.
    pub fn replace_lane_sample(&mut self, expected_map: &Path, expected_lane: &SampleIdentity, source: &Path) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before replacing a sample.".into());
        }
        let d = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let current = d.composer.lanes.get(self.editor_view.active_lane);
        if d.path != expected_map || current != Some(expected_lane) {
            return Err("The active lane changed while choosing a sample.".into());
        }
        let member_lanes = self.lane_members(self.editor_view.active_lane, self.editor_view.drum_row_groups.as_ref())?;
        let primary_lane = member_lanes[0].clone();
        let single = member_lanes.iter().all(|l| l == &primary_lane);
        let d = self.doc_session.document.as_ref().expect("checked above");

        let root = d.path.parent().ok_or("Missing mapset folder")?;
        let unsaved = self.unsaved_from(source)?;
        let source = match &unsaved {
            Some(_) => source.to_path_buf(),
            None => source.canonicalize().map_err(|e| format!("Opening {}: {e}", source.display()))?,
        };
        let raw_ext = source
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .filter(|ext| matches!(ext.as_str(), "wav" | "ogg" | "mp3" | "flac"))
            .ok_or("Choose a WAV, OGG, MP3, or FLAC sample.")?;
        let hits = d.composer.hitsounds();
        let logical = hits.lane_slot(&primary_lane).unwrap_or(&primary_lane);
        let file_path = |lane: &SampleIdentity| match &hits.lane(lane)?.source {
            LaneSource::File(name) => safe_child(root, name).ok(),
            LaneSource::Skin => None,
        };
        let plays_source = |lane: &SampleIdentity| match &unsaved {
            Some(unsaved) => unsaved.lane == *lane,
            None => file_path(lane).as_ref() == Some(&source),
        };
        if single && raw_ext != "flac" && plays_source(&primary_lane) {
            return Ok(());
        }
        let in_drums_mode = self.editor_view.drum_row_groups.is_some();
        let logical_owned = logical.clone();
        if in_drums_mode && matches!(logical_owned, SampleIdentity::Standard { .. }) {
            let SampleIdentity::Standard { set, sound, index } = logical_owned else { unreachable!() };
            let target_index = if index.get() == 0 { dawsu_foundation::CustomIndex::new(1) } else { index };
            let target_lane = SampleIdentity::Standard { set, sound, index: target_index };
            let target_file = format!("{}.{raw_ext}", crate::lane_name(&target_lane));
            if single
                && raw_ext != "flac"
                && primary_lane == target_lane
                && plays_source(&target_lane)
                && (unsaved.is_some() || d.pending.get(&target_file).is_none())
            {
                return Ok(());
            }
            let staged = stage(unsaved, &source)?;
            let target_name = format!("{}.{}", crate::lane_name(&target_lane), staged.ext);
            let before_snap = crate::document::SlotOverwriteSnapshot {
                name: target_name.clone(),
                lane: target_lane.clone(),
                pending: self.doc_session.document.as_ref().and_then(|d| d.pending.get(&target_name).cloned()),
                clip: self.clip_for_lane(&target_lane).cloned(),
            };
            let replacement = self.stage_backing_in_slot(&target_lane, staged)?;
            let after_snap = crate::document::SlotOverwriteSnapshot {
                name: target_name,
                lane: replacement.clone(),
                pending: self
                    .doc_session
                    .document
                    .as_ref()
                    .and_then(|d| d.pending.get(&format!("{}.{raw_ext}", crate::lane_name(&replacement))).cloned())
                    .or_else(|| self.doc_session.document.as_ref().and_then(|d| d.pending.get(&before_snap.name).cloned())),
                clip: self.clip_for_lane(&replacement).cloned(),
            };
            let (old_evicted, old_global) = {
                let doc = self.doc_session.document.as_ref().expect("open document");
                let ev = doc.composer.history.evicted();
                (ev, ev.saturating_add(doc.composer.history.position() as u64))
            };
            if member_lanes != [replacement.clone()] {
                self.swap_member_lanes(&member_lanes, &replacement);
            } else {
                let doc = self.doc_session.document.as_mut().expect("open document");
                let _ = doc.composer.history.apply::<(), ()>("Replace sample", true, |_| Ok(()));
            }
            {
                let doc = self.doc_session.document.as_mut().expect("open document");
                doc.slot_overwrite_history.retain(|&step, _| step > old_evicted && step <= old_global);
                let new_evicted = doc.composer.history.evicted();
                let new_global = new_evicted.saturating_add(doc.composer.history.position() as u64);
                doc.slot_overwrite_history.retain(|&step, _| step > new_evicted);
                doc.slot_overwrite_history.insert(new_global, (before_snap, after_snap));
            }
            let composer = &self.doc_session.document.as_ref().expect("open document").composer;
            self.editor_view.active_lane =
                composer.lanes.iter().position(|lane| lane == &replacement).expect("the backing lane is registered before replacing hits");
            self.shell.status = format!("Assigned {}", source.file_name().unwrap_or_default().to_string_lossy());
            self.sync_audio();
            self.bump_view_revision();
            return Ok(());
        }
        let existing = (raw_ext != "flac" && (unsaved.is_some() || source.starts_with(root)))
            .then(|| {
                hits.lanes().iter().find(|candidate| {
                    let lane = &candidate.identity;
                    let compatible = match (&primary_lane, lane) {
                        (SampleIdentity::Standard { set, sound, .. }, SampleIdentity::Standard { set: other_set, sound: other_sound, .. }) => {
                            set == other_set && sound == other_sound
                        }
                        (SampleIdentity::File(_), SampleIdentity::File(_)) => true,
                        _ => false,
                    };
                    compatible
                        && !member_lanes.contains(lane)
                        && self.clip_for_lane(lane).is_some()
                        && (lane == logical || hits.lane_slot(lane).is_none())
                        && !hits.lane_slots().any(|(_, slot)| slot == lane)
                        && !hits.moments().iter().any(|moment| moment.hits().any(|used| used == lane))
                        && plays_source(lane)
                })
            })
            .flatten()
            .map(|lane| lane.identity.clone());
        let replacement = if let Some(lane) = existing {
            lane
        } else {
            let staged = stage(unsaved, &source)?;
            match source.file_stem().and_then(|stem| stem.to_str()) {
                Some(stem) if matches!(primary_lane, SampleIdentity::File(_)) => self.stage_backing_named(stem, staged)?,
                _ => self.stage_backing(&primary_lane, staged)?,
            }
        };
        self.swap_member_lanes(&member_lanes, &replacement);
        let composer = &self.doc_session.document.as_ref().expect("open document").composer;
        self.editor_view.active_lane =
            composer.lanes.iter().position(|lane| lane == &replacement).expect("the backing lane is registered before replacing hits");
        self.shell.status = format!("Assigned {}", source.file_name().unwrap_or_default().to_string_lossy());
        self.sync_audio();
        self.bump_view_revision();
        Ok(())
    }

    /// Replaces the lane at composer row `lane_row` (and the lanes merged into its drum row) with
    /// `staged`, as `replace_lane_sample` does, without its guards and without touching the
    /// active lane, the status or the audio graph. The drum rows are `groups`. Returns the
    /// replacement lane.
    pub(crate) fn replace_lane_with_staged(
        &mut self,
        lane_row: usize,
        staged: crate::lane_edit::StagedSample,
        groups: Option<&crate::drum_view::DrumRowGroups>,
    ) -> Result<SampleIdentity, String> {
        let member_lanes = self.lane_members(lane_row, groups)?;
        if member_lanes.len() == 1 && self.lane_plays_bytes(&member_lanes[0], &staged.bytes) {
            return Ok(member_lanes[0].clone());
        }
        self.replace_members(&member_lanes, staged, None)
    }

    /// `replace_lane_with_staged` for an edited version of the sound the lane has: a file row keeps
    /// the name of that sound.
    pub(crate) fn replace_lane_with_edited(
        &mut self,
        lane_row: usize,
        staged: crate::lane_edit::StagedSample,
        groups: Option<&crate::drum_view::DrumRowGroups>,
    ) -> Result<SampleIdentity, String> {
        let member_lanes = self.lane_members(lane_row, groups)?;
        if member_lanes.len() == 1 && self.lane_plays_bytes(&member_lanes[0], &staged.bytes) {
            return Ok(member_lanes[0].clone());
        }
        let name = self.version_stem(&member_lanes[0]);
        self.replace_members(&member_lanes, staged, name)
    }

    fn lane_plays_bytes(&self, lane: &SampleIdentity, bytes: &[u8]) -> bool {
        let Some(doc) = self.document() else { return false };
        let Some(LaneSource::File(name)) = doc.composer.hitsounds().lane(lane).map(|lane| &lane.source) else { return false };
        if let Some(file) = doc.pending.get(name) {
            return file.sha256 == dawsu_foundation::digest::sha256_hex(bytes);
        }
        doc.path.parent().and_then(|root| safe_child(root, name).ok()).is_some_and(|path| {
            std::fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64) && std::fs::read(path).is_ok_and(|on_disk| on_disk == bytes)
        })
    }

    /// Replaces the lane at `lane_row` with a new version of its sound that has the Mixer's fader or
    /// effects in it. A new file even when it sounds the same: the old one keeps both for Undo.
    pub(crate) fn replace_lane_with_new_version(
        &mut self,
        lane_row: usize,
        staged: crate::lane_edit::StagedSample,
        groups: Option<&crate::drum_view::DrumRowGroups>,
    ) -> Result<SampleIdentity, String> {
        let member_lanes = self.lane_members(lane_row, groups)?;
        let old: Vec<_> = member_lanes.iter().map(|lane| self.lane_plays(lane)).collect();
        let name = self.version_stem(&member_lanes[0]);
        let replacement = self.replace_members(&member_lanes, staged, name)?;
        self.remember_versions(old, self.lane_plays(&replacement));
        Ok(replacement)
    }

    /// `name` is what the new file of a file row is called; without it the file gets a made-up name.
    fn replace_members(
        &mut self,
        member_lanes: &[SampleIdentity],
        staged: crate::lane_edit::StagedSample,
        name: Option<String>,
    ) -> Result<SampleIdentity, String> {
        let model = self.document().ok_or("Open a difficulty first.")?.composer.hitsounds();
        let logical = model.lane_slot(&member_lanes[0]).unwrap_or(&member_lanes[0]).clone();
        let replacement = match name.filter(|_| matches!(logical, SampleIdentity::File(_))) {
            Some(stem) => self.stage_backing_named(&stem, staged)?,
            None => self.stage_backing_with_policy(&logical, staged, true)?,
        };
        self.swap_member_lanes(member_lanes, &replacement);
        Ok(replacement)
    }

    /// The lane at `lane_row` and the lanes merged into its drum row in `groups`; the first is
    /// the primary. Refuses slider body lanes.
    pub(crate) fn lane_members(&self, lane_row: usize, groups: Option<&crate::drum_view::DrumRowGroups>) -> Result<Vec<SampleIdentity>, String> {
        let d = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let lane = d.composer.lanes.get(lane_row).ok_or("That lane does not exist.")?;
        let member_lanes: Vec<SampleIdentity> = groups
            .and_then(|g| g.sound_members_for_row(lane_row))
            .map(|rows| rows.iter().filter_map(|&r| d.composer.lanes.get(r).cloned()).collect::<Vec<_>>())
            .filter(|v| v.len() > 1 && v.contains(lane))
            .unwrap_or_else(|| vec![lane.clone()]);
        if member_lanes.iter().any(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Slider(_), .. })) {
            return Err("Slider body samples are read-only here.".into());
        }
        Ok(member_lanes)
    }

    /// Moves the hits of `member_lanes` onto `replacement` in one composer step, hiding the
    /// merged secondaries.
    fn swap_member_lanes(&mut self, member_lanes: &[SampleIdentity], replacement: &SampleIdentity) {
        let primary_lane = member_lanes[0].clone();
        let secondaries: Vec<SampleIdentity> = member_lanes.iter().filter(|l| *l != &primary_lane).cloned().collect();
        let composer = &mut self.doc_session.document.as_mut().expect("open document").composer;
        let replaced_set: BTreeSet<SampleIdentity> = member_lanes.iter().cloned().collect();
        let mut seen_selected = BTreeSet::new();
        let selected = composer
            .selected
            .items()
            .iter()
            .cloned()
            .filter_map(|mut hit| {
                if replaced_set.contains(&hit.lane) {
                    hit.lane = replacement.clone();
                }
                seen_selected.insert((hit.moment, hit.lane.clone())).then_some(hit)
            })
            .collect::<Vec<_>>();
        let tx_label = if secondaries.is_empty() { "Replace lane sample" } else { "Replace drum sample" };
        composer.apply(tx_label, |hits| {
            hits.replace_lane(&primary_lane, replacement.clone());
            for sec in &secondaries {
                let moves: Vec<_> = hits
                    .moments()
                    .iter()
                    .enumerate()
                    .filter(|(_, moment)| moment.has_hit(sec))
                    .map(|(i, moment)| {
                        (dawsu_hitsounding::MomentId(i), moment.hit_volume(sec), moment.hit_color(sec).map(str::to_owned), moment.strike(sec).cloned())
                    })
                    .collect();
                for (moment_id, vol, color, strike) in moves {
                    hits.remove_hit(moment_id, sec);
                    if !hits.moments()[moment_id.0].has_hit(replacement) {
                        hits.add_hit_with_volume_and_color(moment_id, replacement.clone(), vol, color.as_deref());
                        if let Some(strike) = strike {
                            hits.set_strike(moment_id, replacement, strike);
                        }
                    }
                }
                hits.hide_lane_by_hand(sec);
            }
        });
        composer.selected.replace(selected);
    }

    pub fn add_numbered_layer(&mut self) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before adding a sample layer.".into());
        }
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let family = document.composer.lanes.get(self.editor_view.active_lane).ok_or("Choose a sample family.")?;
        let (name, bytes, clip) = layers::create(document, &self.shell.preferences.default_samples, family)?;
        let lane = dawsu_hitsounding::rules::read_sample_file_name(&name).expect("numbered layer names are constructed from sample identities");
        self.add_new_sound(&name, &bytes)?;
        self.register_samples(vec![(name.clone(), clip)], false);
        if let Some(document) = &self.doc_session.document
            && let Some(row) = document.composer.lanes.iter().position(|identity| *identity == lane)
        {
            self.editor_view.active_lane = row;
        }
        self.shell.status = format!("Added {name} with the default family sound.");
        self.bump_view_revision();
        Ok(())
    }
}
