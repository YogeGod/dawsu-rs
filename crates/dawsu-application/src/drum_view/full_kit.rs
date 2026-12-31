//! One history entry for the kit, its lane bindings and the files it introduced.
use super::{Application, Document, DrumMap, DrumView, Kit};
use crate::{pending::Pending, silent_rows::SavedSilentRows};
use dawsu_audio::AudioClip;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{
    Hitsounds,
    drum_kit::{DrumKit, KitPlan},
    drums::{lane_key, read_dawsudrum, row_choice_key, write_dawsudrum},
};

use std::{collections::BTreeMap, sync::Arc};
#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/drum_view/full_kit/tests.rs"]
mod tests;

#[derive(Default)]
pub(crate) struct FullKitState {
    // Last kit load on each side of the Save boundary, independent of history eviction.
    current: Option<String>,
    written: Option<String>,
}
pub(crate) const LOAD_KIT: &str = "Load Drum Kit";

impl Document {
    pub(crate) fn has_unsaved_full_kit(&self) -> bool {
        self.full_kit.current != self.full_kit.written
    }
    pub(crate) fn mark_full_kit_written(&mut self) {
        self.full_kit.written.clone_from(&self.full_kit.current);
    }
}
pub(crate) fn is_full_kit(map: &DrumMap) -> bool {
    map.id.starts_with("da57")
}

#[derive(Clone)]
pub(super) struct Side {
    current: Option<String>,
    json: Option<String>,
    enabled: Option<bool>,
    silent: SavedSilentRows,
    mutes: BTreeMap<SampleIdentity, bool>,
    lanes: Vec<SampleIdentity>,
    clips: BTreeMap<String, Option<Arc<AudioClip>>>,
}

pub(super) struct FullStep {
    before: Side,
    after: Side,
    choices: BTreeMap<String, String>,
}

impl FullStep {
    pub(super) fn state(&self, redo: bool, defaults: &mut dawsu_hitsounding::drums::DrumRowChoices, saved: &FullKitState) -> Side {
        // An undone but saved kit must still reopen with its choices. Leave later user edits alone.
        if let Some(id) = &self.after.current
            && !self.choices.is_empty()
        {
            if redo {
                defaults.entry(id.clone()).or_insert_with(|| self.choices.clone());
            } else if saved.written.as_ref() != Some(id) && defaults.get(id) == Some(&self.choices) {
                defaults.remove(id);
            }
        }

        if redo { self.after.clone() } else { self.before.clone() }
    }
}

impl Application {
    pub(super) fn restore_full_kit(&mut self, side: Side, kit: Option<Kit>) {
        let doc = self.doc_session.document.as_mut().expect("open kit history");
        doc.full_kit.current = side.current;
        doc.drum_map_json = side.json;
        doc.drum_view_enabled = side.enabled;
        let map = doc.drum_map_json.as_deref().and_then(|json| read_dawsudrum(json).ok());
        doc.silent_rows.restore_kit(side.silent, map.as_ref());
        doc.restored_kit = Some(kit);
        doc.composer.lanes = side.lanes;
        for (name, clip) in side.clips {
            let key = SampleIdentity::File(name);
            if let Some(clip) = clip {
                self.playback.samples.insert(key, clip);
            } else {
                self.playback.samples.remove(&key);
            }
        }
        self.playback.muted.retain(|lane| !side.mutes.contains_key(lane));
        self.playback.muted.extend(side.mutes.into_iter().filter_map(|(lane, muted)| muted.then_some(lane)));
        self.save_export.output_review = None;
        self.bump_view_revision();
        self.sync_audio();
    }
}

impl DrumView {
    pub(crate) fn apply_full_kit(
        &mut self,
        app: &mut Application,
        plan: KitPlan,
        pending: Pending,
        clips: BTreeMap<String, Arc<AudioClip>>,
        reused: BTreeMap<String, String>,
    ) -> Result<(), String> {
        let doc = app.document().ok_or("Open a difficulty first.")?;
        if let Some(reason) = &doc.project_save_block {
            return Err(reason.clone());
        }
        if doc.composer.history.is_transaction_open() || app.is_busy() || app.save_review_pending() {
            return Err("Finish the current edit or save before loading a Drum Kit.".into());
        }
        if app.default_hitsound_mode() || app.drum_vst().is_some_and(|v| v.is_enabled()) {
            return Err("Turn off Default Hitsounding and the drum instrument before loading a Drum Kit.".into());
        }
        let mut kit = plan.kit;
        if kit.audio.keys().ne(clips.keys())
            || kit.audio.keys().any(|name| !plan.reuse.contains(name) && (pending.get(name).is_none() || doc.pending.get(name).is_some()))
        {
            return Err("The prepared Drum Kit samples have changed. Open the kit again.".into());
        }
        let (hits, lanes) = bindings(doc, &mut kit)?;
        let old = self.kit_for(doc).cloned();
        let defaults = &app.shell.preferences.drum_row_defaults;
        let avoid = std::collections::HashSet::new();
        loop {
            let mut id = self.library.next_guid(&avoid);
            id.replace_range(..4, "da57");
            if !defaults.contains_key(&id) && !self.library.contains_id(&id) && kit.map.id != id && !self.per_diff.values().any(|k| k.preset.id == id) {
                kit.map.id = id;
                break;
            }
        }
        let json = write_dawsudrum(&kit.map).map_err(|e| e.to_string())?;
        let silent = doc.silent_rows.for_kit(&kit);
        let mutes = checked_mutes(app, doc, &hits, &lanes, &kit.map, &silent, &clips)?;
        let choices: BTreeMap<_, _> = kit.map.rows.iter().filter_map(|row| Some((row_choice_key(&kit.map, row), kit.defaults.get(&row.id)?.clone()))).collect();
        let before = Side {
            current: doc.full_kit.current.clone(),
            json: doc.drum_map_json.clone(),
            enabled: doc.drum_view_enabled,
            silent: doc.silent_rows.to_save().unwrap_or_default(),
            mutes: mutes.keys().map(|lane| (lane.clone(), app.is_muted(lane))).collect(),
            lanes: doc.composer.lanes.clone(),
            clips: clips.keys().map(|name| (name.clone(), app.playback.samples.get(&SampleIdentity::File(name.clone())).cloned())).collect(),
        };
        let additions: Vec<_> = clips.iter().filter(|(name, _)| !plan.reuse.contains(*name)).map(|(name, clip)| (name.clone(), clip.clone())).collect();
        let after = Side {
            current: Some(kit.map.id.clone()),
            json: Some(json),
            enabled: Some(true),
            silent,
            mutes,
            lanes,
            clips: clips.into_iter().map(|(name, clip)| (name, Some(clip))).collect(),
        };
        let loaded = Kit { preset: kit.map, enabled: true, auto_detected: false };
        app.record_full_kit(old, loaded.clone(), FullStep { before, after: after.clone(), choices: choices.clone() }, hits)?;
        // Everything fallible precedes the history commit. The worker hands over only new claims.
        let doc = app.doc_session.document.as_mut().expect("open kit history");
        doc.pending = pending;
        let samples = doc.track_render(&additions);
        samples.reused = reused;
        samples.standard = kit.lanes.into_values().filter(|l| matches!(l.identity, SampleIdentity::Standard { .. })).map(|l| (l.identity, l.file)).collect();
        if !choices.is_empty() {
            app.shell.preferences.drum_row_defaults.insert(loaded.preset.id.clone(), choices);
        }
        app.restore_full_kit(after, Some(loaded));
        self.sync_on_document_open(app);
        Ok(())
    }
}

// Resolve against the future folder listing, before any changes reach the editor.
fn bindings(doc: &Document, kit: &mut DrumKit) -> Result<(Hitsounds, Vec<SampleIdentity>), String> {
    let old = doc.composer.hitsounds();
    let mut hits = old.clone();
    hits.add_folder_samples(&kit.audio.keys().cloned().collect::<Vec<_>>());
    let mut lanes = doc.composer.lanes.clone();
    for row in &mut kit.map.rows {
        let Some(binding) = kit.lanes.get(&row.id) else { continue };
        let id = &binding.identity;
        let conflict = || format!("{} would play a different sample. Choose another slot first.", row.name);
        if old.lane_slot(id).is_some_and(|slot| Some(slot) != binding.slot.as_ref()) {
            return Err(conflict());
        }
        hits.ensure_virtual_lane(id);
        // A named sample can look like an osu! filename. The folder scan then also creates
        // a standard lane with the same row key. Do not let it steal the explicit backing.
        if let SampleIdentity::File(name) = id
            && let Some(alias) = dawsu_hitsounding::rules::read_sample_file_name(name)
            && old.lane(&alias).is_none()
        {
            hits.set_lane_hidden(&alias, true);
        }
        if let Some(slot) = &binding.slot {
            if old
                .lane_slots()
                .any(|(other, target)| target == slot && other != id && !kit.lanes.values().any(|l| &l.identity == other && l.slot.as_ref() == Some(slot)))
            {
                return Err(conflict());
            }
            hits.bind_lane_slot(id.clone(), slot.clone());
        }
        let lane = hits.lane(id).ok_or_else(conflict)?;
        match (&lane.source, &binding.file) {
            (dawsu_hitsounding::LaneSource::File(name), Some(expected)) if name == expected => {}
            (dawsu_hitsounding::LaneSource::Skin, None) => {}
            _ => return Err(conflict()),
        }
        // Persist a physical key even when capture came from the logical slot.
        if binding.slot.is_some() {
            row.lane = Some(lane_key(lane));
        }
    }
    for lane in hits.lanes() {
        if !lanes.contains(&lane.identity) {
            lanes.push(lane.identity.clone());
        }
    }
    let visible: Vec<_> = lanes.iter().filter(|id| !hits.is_lane_hidden(id)).filter_map(|id| hits.lane(id).cloned()).collect();
    for row in &mut kit.map.rows {
        let Some(key) = row.lane.as_deref() else { continue };
        let resolved = crate::drum_view_snapshot::resolve_row_lane_index(&visible, &hits, key).map(|i| &visible[i]);
        if resolved.map(|lane| &lane.identity) != kit.lanes.get(&row.id).map(|lane| &lane.identity) {
            return Err(format!("{} would play another lane. Choose another slot first.", row.name));
        }
        // A named row can resolve to a different extension. Save and cleanup need the exact file.
        if let Some(lane) = resolved
            && matches!(lane.identity, SampleIdentity::File(_))
        {
            row.lane = Some(lane_key(lane));
        }
    }
    Ok((hits, lanes))
}

fn checked_mutes(
    app: &Application,
    doc: &Document,
    hits: &Hitsounds,
    lanes: &[SampleIdentity],
    map: &DrumMap,
    silent: &SavedSilentRows,
    clips: &BTreeMap<String, Arc<AudioClip>>,
) -> Result<BTreeMap<SampleIdentity, bool>, String> {
    let clip = |id: &SampleIdentity| {
        let key = hits.lane(id)?.plays_as();
        if let SampleIdentity::File(name) = &key
            && let Some(clip) = clips.get(name)
        {
            return Some(clip.clone());
        }
        app.playback.samples.get(&key).cloned()
    };
    let visible: Vec<_> = lanes.iter().filter(|id| !hits.is_lane_hidden(id)).filter_map(|id| hits.lane(id).cloned()).collect();
    let members = crate::drum_library::row_members_with(map, &visible, &clip);
    let mut mutes = BTreeMap::new();
    for (row, group) in map.rows.iter().zip(members) {
        for index in group {
            let id = &visible[index].identity;
            if mutes.insert(id.clone(), row.muted).is_some_and(|previous| previous != row.muted) {
                return Err(format!("{} shares a sound with a row with a different mute setting.", row.name));
            }
        }
    }
    mutes.retain(|id, muted| app.is_muted(id) != *muted);
    let old = doc.composer.hitsounds();
    let before = app.silent_hitnormals();
    let after = if app.shell.preferences.silent_hitnormals { Application::kit_silence(hits, map, silent, &clip) } else { crate::SilentHitnormals::Off };
    for moment in old.moments() {
        for id in moment.hits() {
            if old.lane(id) != hits.lane(id) || old.lane_slot(id) != hits.lane_slot(id) {
                return Err(format!("Loading this kit would change an existing hit on {}.", crate::lane_name(id)));
            }
            if mutes.contains_key(id) {
                return Err(format!("Loading this kit would change the mute setting of an existing hit on {}.", crate::lane_name(id)));
            }
        }
        if before.silences(old, moment.hits()) != after.silences(hits, moment.hits()) {
            return Err("Loading this kit would change the silent hitnormal of an existing hit.".into());
        }
    }
    Ok(mutes)
}
