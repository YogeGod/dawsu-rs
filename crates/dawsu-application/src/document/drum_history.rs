//! Files owned by a conversion move with its history step. Saved WAVs are
//! outside this history and must never be removed from the mapset on Undo.
use super::{Document, pending};
use crate::Application;
use dawsu_foundation::SampleIdentity;
use std::collections::BTreeMap;
use std::sync::Arc;

type Sample = (pending::PendingFile, Arc<dawsu_audio::AudioClip>);
pub(crate) type DrumHistory = BTreeMap<u64, Samples>;

#[derive(Clone)]
pub(crate) struct Samples {
    added: Vec<Sample>,
    // A Shorten step owns one file. Keep its latest fader while the lane is undone.
    tail_gain: Option<f32>,
    pub(crate) reused: BTreeMap<String, String>,
    pub(crate) standard: BTreeMap<SampleIdentity, Option<String>>,
}

mod kit_redo;
pub(crate) use kit_redo::KitRedo;

impl Document {
    /// Queue the batch before moving the cursor so a worker startup failure leaves the kit intact.
    pub(crate) fn prepare_render_undo(
        &mut self,
        key: u64,
        project: Option<&crate::project::Project>,
        releases: &mut pending::ClaimReleases,
    ) -> Result<(), String> {
        let history = &self.composer.history;
        if !history.can_undo() {
            return Ok(());
        }
        match history.steps()[history.position() - 1] {
            crate::drum_view::LOAD_KIT | dawsu_editor_composer::Composer::TAIL_STEP => {}
            "Render VST3 drums" => return Ok(()),
            _ => {
                self.drum_history.remove(&key);
                return Ok(());
            }
        }
        let Some(samples) = self.drum_history.get(&key) else { return Ok(()) };
        // A saved but unused drum still belongs to the last saved session, even across Undo.
        let saved = project.and_then(|p| p.settings.pending_samples.as_deref()).unwrap_or_default();
        let files = samples
            .added
            .iter()
            .map(|(file, _)| file)
            .filter(|file| {
                self.pending.get(&file.name).is_some_and(|p| p.sha256 == file.sha256)
                    && !saved.iter().any(|s| s.name.eq_ignore_ascii_case(&file.name) && s.sha256 == file.sha256)
            })
            .collect();
        releases.enqueue(&mut self.pending, files, self.presence.clone())
    }

    pub(crate) fn track_render(&mut self, additions: &[(String, Arc<dawsu_audio::AudioClip>)]) -> &mut Samples {
        let history = &self.composer.history;
        let key = history.evicted() + history.position() as u64;
        self.drum_history.retain(|&step, _| step > history.evicted() && step < key);
        self.slot_overwrite_history.remove(&key);
        let samples = additions.iter().filter_map(|(name, clip)| Some((self.pending.get(name)?.clone(), clip.clone()))).collect();
        self.drum_history.entry(key).or_insert(Samples { added: samples, tail_gain: None, reused: BTreeMap::new(), standard: BTreeMap::new() })
    }

    pub(crate) fn restore_render(&mut self, key: u64) -> Result<(), String> {
        let Some(samples) = self.drum_history.get(&key) else { return Ok(()) };
        let root = self.path.parent().ok_or("Missing mapset folder.")?;
        let mut missing = Vec::new();
        for (file, _) in &samples.added {
            match pending::slot_digest(root, &file.name)? {
                Some(hash) if hash == file.sha256 => continue,
                Some(_) => return Err(format!("{} changed on disk. Redo stopped.", file.name)),
                None => {}
            }
            if let Some(current) = self.pending.get(&file.name) {
                if current.sha256 != file.sha256 {
                    return Err(format!("{} now belongs to another sample.", file.name));
                }
                current.kept_bytes()?;
            } else {
                missing.push(file);
            }
        }
        for (index, file) in missing.iter().enumerate() {
            if let Err(error) = self.pending.restore_with_overwrite(&file.name, &file.sha256, false) {
                for prior in &missing[..index] {
                    self.pending.release_matching(&prior.name, &prior.sha256);
                }
                return Err(error);
            }
        }
        Ok(())
    }
}

impl Application {
    pub(crate) fn sync_render_history(&mut self, key: u64, redo: bool) {
        let Some(doc) = self.doc_session.document.as_mut() else { return };
        let Some(samples) = doc.drum_history.get_mut(&key) else { return };
        let history = &doc.composer.history;
        let index = key.saturating_sub(history.evicted() + 1) as usize;
        let steps = history.steps();
        if steps.get(index) == Some(&crate::drum_view::LOAD_KIT) {
            // The kit restores its own clips and lanes.
            return;
        }
        for (file, clip) in &samples.added {
            let lane = SampleIdentity::File(file.name.clone());
            if redo {
                if let Some(gain) = samples.tail_gain.take() {
                    self.playback.lane_gains.entry(lane.clone()).or_insert(gain);
                }
                self.playback.samples.insert(lane, clip.clone());
            } else if steps.get(index).copied() == Some(dawsu_editor_composer::Composer::TAIL_STEP) {
                samples.tail_gain = self.playback.lane_gains.remove(&lane);
                // prepare_render_undo already queued unsaved claims. Keep saved project claims.
                self.playback.samples.remove(&lane);
            } else if doc.pending.get(&file.name).is_some_and(|p| p.sha256 == file.sha256) {
                doc.pending.release_matching(&file.name, &file.sha256);
                self.playback.samples.remove(&lane);
            }
        }
        let composer = &mut doc.composer;
        let model = composer.history.document();
        composer.lanes.retain(|lane| {
            model.lane(lane).is_some()
                || !samples.added.iter().any(|(file, _)| {
                    let identity = dawsu_hitsounding::rules::read_sample_file_name(&file.name).unwrap_or_else(|| SampleIdentity::File(file.name.clone()));
                    &identity == lane
                })
        });
        for lane in model.lanes() {
            if !composer.lanes.contains(&lane.identity) {
                composer.lanes.push(lane.identity.clone());
            }
        }
        self.sync_audio();
    }
}
