//! Raw takes belong to one instrument state. Only workers lock the cache.
//! The pack rate and note length are fixed, and each batch includes its
//! exact note-off frame. Gain, trim and fades are applied after lookup.
use super::{MidiEvent, PackFile};

pub(super) fn silent(pcm: &[f32]) -> bool {
    !pcm.iter().any(|v| v.is_finite() && v.abs() > 0.000001)
}
use std::sync::{Arc, Mutex};

pub(super) const KIT_CHANGED: &str = "The drum kit changed or its settings are unavailable. Reopen the pack dialog and preview again.";

#[derive(Default)]
pub(super) struct Cache {
    context: Option<(String, String, [u8; 128])>,
    takes: Arc<Mutex<Takes>>,
}

impl Cache {
    pub(super) fn checked(&self, instance: &str, state: Option<&str>, choke: [u8; 128]) -> Result<Arc<Mutex<Takes>>, String> {
        if self.context.as_ref().is_some_and(|(id, saved, groups)| id == instance && Some(saved.as_str()) == state && *groups == choke) {
            return Ok(self.takes.clone());
        }
        Err(KIT_CHANGED.into())
    }

    pub(super) fn for_kit(&mut self, instance: &str, state: Option<&str>, choke: [u8; 128]) -> Arc<Mutex<Takes>> {
        let context = state.map(|s| (instance.to_owned(), s.to_owned(), choke));
        if context.is_none() || self.context != context {
            self.takes = Arc::default();
            self.context = context;
        }
        self.takes.clone()
    }
}

// A separate destination is an independent take, even at identical velocity.
type TakeKey = (String, Vec<MidiEvent>);
#[derive(Default)]
pub(super) struct Takes(Vec<(TakeKey, Vec<f32>)>);

impl Takes {
    pub(super) fn resolve(
        &mut self,
        files: &[PackFile],
        batches: &[Vec<MidiEvent>],
        refresh: bool,
        render: impl FnOnce(&[Vec<MidiEvent>]) -> Result<Vec<Vec<f32>>, String>,
    ) -> Result<Vec<Vec<f32>>, String> {
        let keys: Vec<TakeKey> = files
            .iter()
            .flat_map(|file| std::iter::repeat_n(&file.file_name, file.layers.len()))
            .zip(batches)
            .map(|(name, events)| (name.clone(), events.clone()))
            .collect();
        if keys.len() != batches.len() {
            return Err("The drum layer plan is incomplete.".into());
        }
        let mut missing = Vec::new();
        for batch in &keys {
            if (refresh || !self.0.iter().any(|(key, _)| key == batch)) && !missing.contains(batch) {
                missing.push(batch.clone());
            }
        }
        if !missing.is_empty() {
            let events: Vec<_> = missing.iter().map(|(_, events)| events.clone()).collect();
            let clips = render(&events)?;
            if clips.len() != missing.len() {
                return Err("The instrument returned an incomplete pack.".into());
            }
            for (batch, pcm) in missing.iter().zip(&clips) {
                if silent(pcm) {
                    let row = keys
                        .iter()
                        .position(|key| key == batch)
                        .and_then(|index| files.iter().flat_map(|file| (0..file.layers.len()).map(move |i| (file, i))).nth(index));
                    return Err(row.map_or_else(|| "A drum layer rendered silent.".to_owned(), |(file, i)| super::silent_layer(file, i)));
                }
            }
            const MAX_FLOATS: usize = 96 * 1024 * 1024 / size_of::<f32>();
            let needed: usize = clips.iter().map(Vec::len).sum();
            let kept: usize = self.0.iter().filter(|(k, _)| !missing.contains(k)).map(|(_, pcm)| pcm.len()).sum();
            if kept + needed > MAX_FLOATS {
                self.0.retain(|(k, _)| keys.contains(k));
                let retained: usize = self.0.iter().filter(|(k, _)| !missing.contains(k)).map(|(_, pcm)| pcm.len()).sum();
                if retained + needed > MAX_FLOATS {
                    return Err("This pack exceeds the take cache. Export fewer layers at a time.".into());
                }
            }
            self.0.retain(|(k, _)| !missing.contains(k));
            self.0.extend(missing.into_iter().zip(clips));
        }
        keys.iter().map(|batch| self.0.iter().find(|(k, _)| k == batch).map(|(_, pcm)| pcm.clone()).ok_or_else(|| "Missing drum take.".to_owned())).collect()
    }
}
