//! Files owned by a conversion move with its history step. Saved WAVs are
//! outside this history and must never be removed from the mapset on Undo.
use super::{Document, pending};
use crate::Application;
use dawsu_foundation::SampleIdentity;
use std::collections::BTreeMap;
use std::sync::Arc;

type Sample = (pending::PendingFile, Arc<dawsu_audio::AudioClip>);
pub(crate) type DrumHistory = BTreeMap<u64, Vec<Sample>>;

impl Document {
    pub(crate) fn track_render(&mut self, additions: &[(String, Arc<dawsu_audio::AudioClip>)]) {
        let history = &self.composer.history;
        let key = history.evicted() + history.position() as u64;
        self.drum_history.retain(|&step, _| step > history.evicted() && step < key);
        self.slot_overwrite_history.remove(&key);
        let samples = additions.iter().filter_map(|(name, clip)| Some((self.pending.get(name)?.clone(), clip.clone()))).collect();
        self.drum_history.insert(key, samples);
    }

    pub(crate) fn restore_render(&mut self, key: u64) -> Result<(), String> {
        let Some(samples) = self.drum_history.get(&key) else { return Ok(()) };
        let root = self.path.parent().ok_or("Missing mapset folder.")?;
        let mut missing = Vec::new();
        for (file, _) in samples {
            match pending::slot_digest(root, &file.name)? {
                Some(hash) if hash == file.sha256 => continue,
                Some(_) => return Err(format!("{} changed on disk. Redo stopped.", file.name)),
                None => {}
            }
            if let Some(current) = self.pending.get(&file.name) {
                if current.sha256 != file.sha256 {
                    return Err(format!("{} now belongs to another sample.", file.name));
                }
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
        let Some(samples) = doc.drum_history.get(&key) else { return };
        for (file, clip) in samples {
            let lane = SampleIdentity::File(file.name.clone());
            if redo {
                self.playback.samples.insert(lane, clip.clone());
            } else if doc.pending.get(&file.name).is_some_and(|p| p.sha256 == file.sha256) {
                doc.pending.release_matching(&file.name, &file.sha256);
                self.playback.samples.remove(&lane);
            }
        }
        let composer = &mut doc.composer;
        let model = composer.history.document();
        composer.lanes.retain(|lane| {
            model.lane(lane).is_some()
                || !samples.iter().any(|(file, _)| {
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
