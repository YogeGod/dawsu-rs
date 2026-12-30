//! A Drum Kit can be the first edit on a blank difficulty. Its assigned samples are
//! part of the editable setup even when no object in the .osu plays them.
use crate::{Document, document::PreparedSave, drum_view::is_full_kit, pending::PendingSample};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{
    Hitsounds, LaneSource,
    drums::{DrumFamily, read_dawsudrum},
};
use std::collections::BTreeSet;

/// Imported kits have explicit backing keys. Their optional slot keys describe where the
/// sample is mapped, and need not be the file one hears. Numbered skin keys retain their index.
pub(super) fn lanes(json: Option<&str>) -> BTreeSet<SampleIdentity> {
    let Some(map) = json.and_then(|json| read_dawsudrum(json).ok()).filter(is_full_kit) else {
        return BTreeSet::new();
    };
    map.rows
        .iter()
        .filter_map(|row| row.lane.as_deref())
        .flat_map(|key| {
            // A file called soft-hitclap2.wav can back a different logical lane. The drum
            // key names the file, while the saved bindings and hidden lanes tell which it is.
            let standard = DrumFamily::osu_lane_of_key(key);
            let file = key.strip_prefix("BeatmapFile|").map(|name| SampleIdentity::File(name.to_owned()));
            standard.into_iter().chain(file)
        })
        .collect()
}

pub(super) fn assigned_file(assigned: &BTreeSet<SampleIdentity>, name: &str) -> bool {
    assigned.iter().any(|lane| matches!(lane, SampleIdentity::File(file) if file.eq_ignore_ascii_case(name)))
        || dawsu_hitsounding::rules::read_sample_file_name(name).is_some_and(|lane| assigned.contains(&lane))
}

fn files(hits: &Hitsounds, assigned: &BTreeSet<SampleIdentity>) -> BTreeSet<String> {
    hits.lanes()
        .iter()
        .filter_map(|lane| match &lane.source {
            LaneSource::File(name) if assigned.contains(&lane.identity) || assigned.contains(&lane.plays_as()) => Some(name.to_ascii_lowercase()),
            _ => None,
        })
        .collect()
}

impl crate::project::SessionSettings {
    pub(crate) fn saved_kit_lanes(&self) -> BTreeSet<SampleIdentity> {
        lanes(self.drum_map_json.as_deref())
    }
}

impl Document {
    pub(crate) fn kit_lanes(&self) -> BTreeSet<SampleIdentity> {
        lanes(self.drum_map_json.as_deref())
    }

    pub(crate) fn kit_files(&self) -> BTreeSet<String> {
        files(self.composer.hitsounds(), &self.kit_lanes())
    }
}

impl PreparedSave {
    /// Keep a private sample in the session until it is actually used. This runs on the
    /// Save worker. The same source digest is checked again before committing the write.
    pub(super) fn keep_kit_samples(&mut self, pending: &crate::pending::Pending, json: Option<&str>) -> Result<(), String> {
        let assigned = lanes(json);
        if assigned.is_empty() || pending.is_empty() {
            return Ok(());
        }
        let published: BTreeSet<_> = self.pending_writes.iter().filter_map(|mix| mix.path.file_name()?.to_str().map(str::to_ascii_lowercase)).collect();
        for name in files(&self.drawn, &assigned) {
            let Some(file) = pending.get(&name) else { continue };
            if published.contains(&name) {
                continue;
            }
            if !self.inputs.iter().any(|(path, digest)| path == &file.path && digest == &file.sha256) {
                file.kept_bytes()?;
                self.inputs.push((file.path.clone(), file.sha256.clone()));
            }
            if !self.pending_kept.iter().any(|kept| kept.name.eq_ignore_ascii_case(&name)) {
                self.pending_kept.push(PendingSample { name: file.name.clone(), sha256: file.sha256.clone() });
            }
        }
        Ok(())
    }
}
