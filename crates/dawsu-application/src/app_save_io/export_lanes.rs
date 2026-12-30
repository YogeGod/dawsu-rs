//! Rows for samples that Export wrote for other difficulties. They wait in Add lane instead of
//! filling the timeline, unless this difficulty uses or keeps them. Only the display changes: no
//! file is touched, and what was only inferred here is never saved as the mapper's own choice.

use crate::export::transaction::settle;
use crate::export_manifest::{ExportOwnershipManifest, MANIFEST_VERSION, manifest_path};
use crate::original_snapshot::recovery_set::optional;
use crate::project::{self, LaneLayout, SessionSettings, lane_key};
use crate::sample_watch::file_stamp;
use crate::{Application, Document, export::published::Published, output::WritePlan, pending::Pending, safe_child, sound_groups::is_slider_identity};
use dawsu_foundation::{SampleIdentity, digest::sha256_hex};
use dawsu_hitsounding::drums::{lane_for_key, read_dawsudrum};
use dawsu_hitsounding::{Hitsounds, Lane, LaneSource, rules::read_sample_file_name};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

/// The lanes whose file is exactly what a Direct export recorded for this mapset. Anything that is
/// missing, changed, ambiguous or unreadable is left out, so its row stays. Reads and hashes files:
/// only the open worker calls it.
pub(super) fn verified<'a>(
    data_root: &Path,
    mapset: &Path,
    files: &[String],
    pending: &Pending,
    lanes: impl IntoIterator<Item = &'a Lane>,
    cancel: &dyn Fn() -> bool,
) -> BTreeSet<SampleIdentity> {
    let none = BTreeSet::new;
    let Ok(root) = mapset.canonicalize() else { return none() };
    let Some(record) = settled_record(data_root, &root) else { return none() };
    if record.owned_samples.0.is_empty() {
        return none();
    }
    // The same name with other capitals or another ending: which file a row means is not certain.
    let mut stems: BTreeMap<String, usize> = BTreeMap::new();
    for stem in files.iter().filter_map(|name| audio_stem(name)) {
        *stems.entry(stem).or_default() += 1;
    }
    let owned = owned_hashes(&record);
    let mut found = BTreeSet::new();
    for lane in lanes {
        if cancel() {
            return none();
        }
        let LaneSource::File(name) = &lane.source else { continue };
        if !is_slider_identity(&lane.identity)
            && pending.get(name).is_none()
            && audio_stem(name).is_some_and(|stem| stems.get(&stem) == Some(&1))
            && let Some(expected) = owned.get(&name.to_ascii_lowercase()).copied().flatten()
            && is_unchanged(&root, name, expected)
        {
            found.insert(lane.identity.clone());
        }
    }
    // A write that began meanwhile may have changed the files or the record.
    if cancel() || settled_record(data_root, &root).as_ref() != Some(&record) { none() } else { found }
}

/// The published mixes that Direct Export owns, by the check that the next open makes.
/// Reads and hashes files: only the write worker calls it.
pub(super) fn made_by(data_root: &Path, plan: &WritePlan) -> BTreeSet<String> {
    let Some(mapset) = plan.source.parent() else { return BTreeSet::new() };
    let names: Vec<_> = plan.export_samples().filter_map(|sample| sample.path.file_name()?.to_str().map(str::to_owned)).collect();
    if names.is_empty() {
        return BTreeSet::new();
    }
    let lanes: Vec<_> = names.iter().map(|name| Lane { identity: identity_of(name), source: LaneSource::File(name.clone()) }).collect();
    let own = verified(data_root, mapset, &plan.folder_listing_after_writes(), &Pending::default(), &lanes, &|| false);
    names.into_iter().filter(|name| own.contains(&identity_of(name))).collect()
}

fn identity_of(name: &str) -> SampleIdentity {
    read_sample_file_name(name).unwrap_or_else(|| SampleIdentity::File(name.to_owned()))
}

/// The names and hashes as the export record lists them. A map would keep only the last hash of a
/// name that is there twice.
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    owned_samples: Listed,
}

#[derive(Default, PartialEq)]
struct Listed(Vec<(String, String)>);

impl<'de> Deserialize<'de> for Listed {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Names;
        impl<'de> serde::de::Visitor<'de> for Names {
            type Value = Listed;

            fn expecting(&self, text: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                text.write_str("sample names with their hashes")
            }

            fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> Result<Listed, M::Error> {
                let mut names = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    names.push(entry);
                }
                Ok(Listed(names))
            }
        }
        from.deserialize_map(Names)
    }
}

/// The export record, while no write to the mapset is running or was cut off. Only for what the
/// timeline shows: Export reads its record itself.
fn settled_record(data_root: &Path, root: &Path) -> Option<Record> {
    if settle::is_unsettled(data_root, root) {
        return None;
    }
    let bytes = optional(&manifest_path(data_root, root)).ok()??;
    let whole: ExportOwnershipManifest = serde_json::from_slice(&bytes).ok()?;
    if whole.version != MANIFEST_VERSION {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn audio_stem(name: &str) -> Option<String> {
    let lower = name.replace('\\', "/").to_lowercase();
    [".wav", ".mp3", ".ogg"].iter().find_map(|ext| lower.strip_suffix(ext)).map(str::to_owned)
}

/// The recorded hashes by name in small letters. A name recorded twice has none.
fn owned_hashes(record: &Record) -> BTreeMap<String, Option<&str>> {
    let mut hashes = BTreeMap::new();
    for (name, hash) in &record.owned_samples.0 {
        hashes.entry(name.to_ascii_lowercase()).and_modify(|known| *known = None).or_insert(Some(hash.as_str()));
    }
    hashes
}

pub(super) fn is_unchanged(root: &Path, name: &str, expected: &str) -> bool {
    let Ok(path) = safe_child(root, name) else { return false };
    // A link to another file in the folder is not the file Export wrote.
    let same_name = path.strip_prefix(root).is_ok_and(|own| own.to_string_lossy().replace('\\', "/").eq_ignore_ascii_case(&name.replace('\\', "/")));
    let before = file_stamp(&path);
    same_name && before.is_some() && std::fs::read(&path).is_ok_and(|bytes| sha256_hex(&bytes).eq_ignore_ascii_case(expected)) && file_stamp(&path) == before
}

/// The lanes that saved settings keep on the timeline although they have no hits: named, coloured,
/// ordered, with a fader or effects of their own, or on a drum row.
pub(super) struct Kept {
    keys: BTreeSet<String>,
    /// The drum rows could not be read, so any lane may be on one.
    all: bool,
}

impl Kept {
    pub(super) fn by_layout(layout: Option<&LaneLayout>) -> Self {
        let mut kept = Self { keys: BTreeSet::new(), all: false };
        if let Some(layout) = layout {
            layout.lane_names.keys().chain(layout.lane_colours.keys()).chain(&layout.lane_order).for_each(|key| kept.add(key));
        }
        kept
    }

    /// `lanes` are those of the difficulty: a drum row finds its lane as the drum view finds it.
    pub(super) fn by(settings: &SessionSettings, lanes: &[Lane]) -> Self {
        let mut kept = Self::by_layout(settings.lane_layout.as_ref());
        settings.lane_gains.keys().for_each(|key| kept.add(key));
        for (strip, _) in settings.mixer_fx.iter().flat_map(|fx| &fx.strips).filter(|(_, effects)| !effects.is_empty()) {
            if let Some(key) = strip.strip_prefix("lane:") {
                kept.add(key);
            }
        }
        match settings.drum_map_json.as_deref().map(read_dawsudrum) {
            Some(Ok(map)) => map.rows.iter().flat_map(|row| [&row.lane, &row.slot]).flatten().for_each(|key| {
                kept.add(key);
                if let Some(found) = lane_for_key(key, lanes) {
                    kept.keys.insert(lane_key(&lanes[found].identity).to_lowercase());
                }
            }),
            Some(Err(_)) => kept.all = true,
            None => {}
        }
        kept
    }

    fn add(&mut self, key: &str) {
        let key = project::lane_identity(key).map_or_else(|| key.to_owned(), |lane| lane_key(&lane));
        self.keys.insert(key.to_lowercase());
    }

    pub(super) fn has(&self, lane: &SampleIdentity) -> bool {
        self.all || self.keys.contains(&lane_key(lane).to_lowercase())
    }
}

/// The lanes that play in the place of another one, and those places.
pub(super) fn bound(hits: &Hitsounds) -> BTreeSet<&SampleIdentity> {
    hits.lane_slots().flat_map(|(source, slot)| [source, slot]).collect()
}

/// The rows a reload leaves as they are.
pub(super) struct KeptRows {
    pub(super) hidden: BTreeSet<SampleIdentity>,
    pub(super) hidden_by_hand: BTreeSet<SampleIdentity>,
    pub(super) lanes: BTreeSet<SampleIdentity>,
}

/// Every row as it is now, without the generated ones that only a check of the export record hid.
/// Their files or the record may have changed, so the open worker decides about them again.
pub(super) fn kept_on_reload(document: &Document) -> KeptRows {
    let hits = document.composer.hitsounds();
    let inferred: BTreeSet<_> = document
        .export_outputs
        .iter()
        .filter(|lane| hits.is_lane_hidden(lane) && !hits.is_lane_hidden_by_hand(lane))
        .map(|lane| lane_key(lane).to_lowercase())
        .collect();
    let is_kept = |lane: &&SampleIdentity| !inferred.contains(&lane_key(lane).to_lowercase());
    KeptRows {
        hidden: hits.hidden_lanes().filter(is_kept).cloned().collect(),
        hidden_by_hand: hits.hidden_lanes().filter(|lane| hits.is_lane_hidden_by_hand(lane)).cloned().collect(),
        lanes: hits.lanes().iter().map(|lane| &lane.identity).filter(is_kept).cloned().collect(),
    }
}

/// Makes `settings` say what the mapper chose about the generated rows: a row that only the open
/// put in Add lane is not saved as hidden, and an empty row shown on purpose gets a place in the
/// saved row order, which keeps it on the next open. `on_disk` has the hits the map file holds.
pub(super) fn record_choices(
    document: &Document,
    saved_hidden: Option<&BTreeSet<String>>,
    always_list: bool,
    on_disk: &Hitsounds,
    settings: &mut SessionSettings,
) {
    let outputs: BTreeSet<_> = document.export_outputs.union(&document.recovered_outputs).collect();
    if outputs.is_empty() {
        return;
    }
    let hits = document.composer.hitsounds();
    let kept = Kept::by(settings, hits.lanes());

    if let Some(hidden) = &mut settings.hidden_lanes {
        // A row that the mapper hid carries that mark, however many edits came after it.
        let inferred: BTreeSet<_> = document
            .export_outputs
            .iter()
            .filter(|lane| hits.is_lane_hidden(lane) && !hits.is_lane_hidden_by_hand(lane) && !kept.has(lane))
            .map(|lane| lane_key(lane).to_lowercase())
            .collect();
        hidden.retain(|key| !inferred.contains(&key.to_lowercase()) || saved_hidden.is_some_and(|saved| saved.contains(key)));
        if hidden.is_empty() && !always_list {
            settings.hidden_lanes = None;
        }
    }

    let bound = bound(hits);
    let mut shown: Vec<_> = document
        .composer
        .lanes
        .iter()
        .filter(|lane| outputs.contains(lane) && !hits.is_lane_hidden(lane) && !bound.contains(lane) && !kept.has(lane) && !is_slider_identity(lane))
        .collect();
    if shown.is_empty() {
        return;
    }
    // Loose hits are not in the map file, but come back from the project. One pass over the hits.
    let clean = !document.composer.dirty();
    let played = on_disk.moments().iter().chain(hits.moments().iter().filter(|_| clean)).flat_map(|moment| moment.hits());
    let played: HashSet<&SampleIdentity> = played.collect();
    shown.retain(|lane| !played.contains(lane));
    if shown.is_empty() {
        return;
    }
    // Named rows come before the others, so every row gets its present place: naming only the shown
    // one would move it to the top.
    let layout = settings.lane_layout.get_or_insert_default();
    let sources: BTreeSet<_> = hits.lane_slots().map(|(source, _)| source).collect();
    let rows = document
        .composer
        .lanes
        .iter()
        .filter(|lane| !is_slider_identity(lane) && !sources.contains(lane) && !(outputs.contains(lane) && hits.is_lane_hidden(lane)));
    layout.lane_order.extend(rows.map(lane_key));
    layout.normalise();
}

impl Application {
    /// Export just put these files in the mapset. Only its own mixes count, not the mapper's samples
    /// that it copied or used again. Most have no lane here until the mapper adds one or
    /// the map opens again. A row that already shows one was there first. No file is read: the write
    /// worker checked them.
    pub(super) fn note_exported_lanes(&mut self, published: &[Published]) {
        let Some(document) = self.doc_session.document.as_mut() else { return };
        let mut expired = BTreeSet::new();
        for file in published {
            let lane = identity_of(&file.name);
            if file.made {
                if !document.composer.hitsounds().is_lane_hidden(&lane) {
                    document.export_outputs.insert(lane);
                }
            } else if document.export_outputs.remove(&lane) && !document.recovered_outputs.contains(&lane) {
                expired.insert(lane);
            }
        }
        // Remove only hides that depended on the expired proof. Undo must not bring one back
        // as a deliberate choice on the next session save.
        if !expired.is_empty() {
            document.composer.history.update_external(|hits| {
                for lane in &expired {
                    if hits.is_lane_hidden(lane)
                        && !hits.is_lane_hidden_by_hand(lane)
                        && hits.lane_slot(lane).is_none()
                        && !hits.lane_slots().any(|(_, slot)| slot == lane)
                    {
                        hits.set_lane_hidden(lane, false);
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use std::cell::Cell;

    #[test]
    fn only_a_finished_check_of_files_in_the_mapset_proves_anything() {
        let scratch = Scratch::new("verified-export-lanes");
        let (data, mapset) = (scratch.path("data"), scratch.path("mapset"));
        std::fs::create_dir(&mapset).unwrap();
        let mut record = ExportOwnershipManifest::default();
        let mut lanes = Vec::new();
        for name in ["soft-hitclap7.wav", "dawsu-mix-a.wav", "normal-slidertick4.wav", "gone.wav"] {
            if name != "gone.wav" {
                std::fs::write(mapset.join(name), name).unwrap();
            }
            record.owned_samples.insert(name.into(), sha256_hex(name.as_bytes()));
            let identity = read_sample_file_name(name).unwrap_or_else(|| SampleIdentity::File(name.into()));
            lanes.push(Lane { identity, source: LaneSource::File(name.into()) });
        }
        std::fs::write(scratch.path("outside.wav"), "outside").unwrap();
        record.owned_samples.insert("../outside.wav".into(), sha256_hex(b"outside"));
        lanes.push(Lane { identity: SampleIdentity::File("../outside.wav".into()), source: LaneSource::File("../outside.wav".into()) });
        crate::export_manifest::save_manifest(&data, &mapset, &record).unwrap();
        let files: Vec<_> = record.owned_samples.keys().cloned().collect();
        let check = |pending: &Pending, cancel: &dyn Fn() -> bool| verified(&data, &mapset, &files, pending, &lanes, cancel);

        let certain = BTreeSet::from([lanes[0].identity.clone(), lanes[1].identity.clone()]);
        assert_eq!(check(&Pending::default(), &|| false), certain, "slider, missing and outside files are no such rows");
        // Stopped at any point, it says nothing instead of half of it.
        let calls = Cell::new(0_u32);
        let count = || {
            calls.set(calls.get() + 1);
            false
        };
        check(&Pending::default(), &count);
        for stop in 0..calls.get() {
            let left = Cell::new(stop);
            let cancel = || left.replace(left.get().saturating_sub(1)) == 0;
            assert!(check(&Pending::default(), &cancel).is_empty(), "stopped at {stop}");
        }
        // A write that starts during the check makes it worthless.
        let (_, journal) = crate::original_snapshot::acquire_for_save(&data, &mapset).unwrap();
        let write = || {
            std::fs::write(&journal, "{}").unwrap();
            false
        };
        assert!(check(&Pending::default(), &write).is_empty());
        std::fs::remove_file(&journal).unwrap();
        // A pending file plays from its kept copy, not from the mapset.
        let mut pending = Pending::for_mapset(&data, &mapset);
        pending.replace_in_place("soft-hitclap7.wav", b"new").unwrap();
        assert_eq!(check(&pending, &|| false), BTreeSet::from([lanes[1].identity.clone()]));
    }
}
