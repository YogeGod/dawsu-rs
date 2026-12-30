//! Worker-side mapset inspection. A preview is a proposal, never a reservation.
use super::{Application, Event, KitPlan, KitPreview, Pending, Prepared, Preview, STALE, Token, authorize, drum_kit, files, mpsc};
use crate::{
    layers,
    pending::{self, shared::Mapset},
    safe_child,
};
use dawsu_foundation::{SampleIdentity, digest::sha256_hex};
use dawsu_hitsounding::{
    drum_kit::{DrumKit, Occupancy},
    drums::MAX_AUDIO_BYTES,
    rules::read_sample_file_name,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

pub(super) struct Destination {
    root: PathBuf,
    data: PathBuf,
    projects: Option<PathBuf>,
    pending: Pending,
    lanes: BTreeSet<SampleIdentity>,
    bindings: BTreeMap<SampleIdentity, SampleIdentity>,
    active_files: BTreeSet<String>,
    active_skins: BTreeSet<SampleIdentity>,
    song: Option<String>,
}

#[derive(PartialEq, Eq)]
pub(super) struct Stamp {
    files: BTreeMap<String, String>,
    maps: BTreeMap<String, String>,
    reserved: BTreeSet<SampleIdentity>,
    indexes: BTreeSet<u32>,
}

fn song_leaf(name: &str) -> String {
    name.trim().trim_matches('"').rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase()
}

impl Destination {
    pub(super) fn new(app: &Application) -> Result<Self, String> {
        let doc = app.document().ok_or("Open a difficulty first.")?;
        let hits = doc.composer.hitsounds();
        // The twelve built-in skin lanes also exist in a completely blank editor.
        // Only a binding or an actual hit occupies one of those logical slots.
        let mut lanes: BTreeSet<_> =
            hits.lanes().iter().map(|l| &l.identity).filter(|id| !matches!(id, SampleIdentity::Standard { index, .. } if index.get() == 0)).cloned().collect();
        // A virtual backing left by the active kit is reusable only as a skin.
        // Keep independent reservations (played hits and slot targets) below.
        let mut active_skins = doc.kit_lanes();
        active_skins.retain(|id| {
            matches!(id, SampleIdentity::Standard { index, .. } if index.get() != 0)
                && hits.lane(id).is_some_and(|lane| matches!(lane.source, dawsu_hitsounding::LaneSource::Skin))
        });
        lanes.retain(|id| !active_skins.contains(id));
        // bind_lane_slot creates a virtual target lane too. Let the planner reserve
        // it through the binding, keeping actual hits and file reservations independent.
        let bindings: BTreeMap<_, _> = hits.lane_slots().map(|(from, to)| (from.clone(), to.clone())).collect();
        for slot in active_skins.iter().filter_map(|id| bindings.get(id)) {
            if hits.lane(slot).is_some_and(|lane| matches!(lane.source, dawsu_hitsounding::LaneSource::Skin)) {
                lanes.remove(slot);
            }
        }
        lanes.extend(hits.moments().iter().flat_map(|moment| moment.hits()).cloned());
        Ok(Self {
            root: doc.path.parent().ok_or("Missing mapset folder.")?.to_owned(),
            data: app.data_root().to_owned(),
            pending: doc.pending.clone(),
            projects: app.doc_session.project_root.clone(),
            lanes,
            bindings,
            active_files: doc.kit_files(),
            active_skins,
            song: doc.file.general("AudioFilename").as_deref().map(song_leaf),
        })
    }

    pub(super) fn songs(&self) -> Result<BTreeSet<String>, String> {
        let files = pending::listing(&self.root, &Pending::default())?;
        let read = layers::read_beatmap_files(&self.root, &files)?;
        let mut songs: BTreeSet<_> = self.song.iter().cloned().collect();
        songs.extend(read.iter().filter_map(|(_, r)| r.file.general("AudioFilename").as_deref().map(song_leaf)));
        Ok(songs)
    }

    pub(super) fn sample(&self, name: &str, limit: usize) -> Result<Vec<u8>, String> {
        pending::bare_name(name)?;
        if let Some(file) = self.pending.get(name) {
            let root = self.data.join("pending-samples").canonicalize().map_err(|e| e.to_string())?;
            let path = file.path.canonicalize().map_err(|e| e.to_string())?;
            if !path.starts_with(root) {
                return Err("Pending sample leaves the data folder.".into());
            }
            let bytes = files::read(&path, limit)?;
            if sha256_hex(&bytes) != file.sha256 {
                return Err(format!("Pending sample {name} has changed."));
            }
            Ok(bytes)
        } else {
            files::read(&safe_child(&self.root, name)?, limit)
        }
    }

    fn inspect(&self, kit: &DrumKit) -> Result<(KitPlan, Stamp), String> {
        let files = pending::listing(&self.root, &Pending::default())?;
        let read = layers::read_beatmap_files(&self.root, &files)?;
        let (_, names) = layers::reservations_in(read.iter().map(|(name, r)| (name.as_str(), r)))?;
        let maps = read.iter().map(|(name, r)| (name.clone(), sha256_hex(r.file.original_bytes()))).collect();
        let mut songs: BTreeSet<_> = self.song.iter().cloned().collect();
        songs.extend(read.iter().filter_map(|(_, r)| r.file.general("AudioFilename").as_deref().map(song_leaf)));
        let mapset = Mapset { root: &self.root, data_root: &self.data, projects: self.projects.as_deref(), written: &[] };
        let needs = mapset.needs(&files, &read);
        // A timing point reserves the entire bank. Individual standard and catch hits
        // reserve only their actual lookup names in the candidate check below.
        let mut occupied = Occupancy { indexes: needs.timing_banks(), reserved: self.lanes.clone(), bindings: self.bindings.clone(), ..Default::default() };
        occupied.reserved.extend(names.into_iter().chain(songs.iter().cloned()).map(SampleIdentity::File));
        let incoming: BTreeSet<_> = kit.audio.keys().map(|name| name.to_lowercase()).collect();
        let claims = self.pending.checked_claimed_names()?;
        occupied.reserved.extend(claims.iter().cloned().map(SampleIdentity::File));
        occupied.reserved.extend(self.pending.skin_returns.iter().map(|f| SampleIdentity::File(f.name.clone())));
        for name in files.iter().chain(self.pending.files().map(|file| &file.name)) {
            let lower = name.to_lowercase();
            // The planner only reuses an exact leaf, never another encoding at the same stem.
            let reusable = (incoming.contains(&lower) || self.active_files.contains(&lower))
                && !songs.contains(&lower)
                && (!claims.contains(&lower) || self.pending.get(name).is_some())
                && !self.pending.skin_returns.iter().any(|file| file.name.eq_ignore_ascii_case(name));
            let digest = if reusable { sha256_hex(&self.sample(name, MAX_AUDIO_BYTES)?) } else { String::new() };
            occupied.files.insert(name.clone(), digest);
        }
        // Ask the normal save scanner about candidates too. It includes missing fallback
        // samples and project/recovery references that have no file in the mapset.
        let mut attempts = 0;
        let plan = loop {
            let proposed = drum_kit::plan(kit, &occupied)?;
            // Fallbacks claim their numbers first, including any previous remap.
            // Replan before accepting a file or a different binding in their place.
            let mut changed = false;
            if !self.active_skins.is_empty() {
                let kept: BTreeSet<_> = proposed
                    .kit
                    .lanes
                    .values()
                    .filter(|lane| lane.file.is_none() && lane.slot.as_ref() == self.bindings.get(&lane.identity))
                    .map(|lane| &lane.identity)
                    .collect();
                for id in &self.active_skins {
                    if !kept.contains(id) {
                        changed |= occupied.reserved.insert(id.clone());
                    }
                }
                if changed {
                    continue;
                }
            }
            for name in proposed.kit.audio.keys().filter(|n| !proposed.reuse.contains(*n)) {
                if let Some(user) = needs.user_of(name)? {
                    let id = read_sample_file_name(name).unwrap_or_else(|| SampleIdentity::File(name.clone()));
                    if !occupied.reserved.insert(id) || attempts >= 99 {
                        return Err(format!("Cannot safely reserve {name}. Check {user}."));
                    }
                    changed = true;
                }
            }
            if !changed {
                break proposed;
            }
            attempts += 1;
        };
        Ok((plan, Stamp { files: occupied.files, maps, reserved: occupied.reserved, indexes: occupied.indexes }))
    }

    pub(super) fn preview(&self, path: PathBuf, token: Token) -> Result<Preview, String> {
        let (kit, source) = files::load(&path)?;
        files::clips(&kit)?;
        let (plan, destination) = self.inspect(&kit)?;
        let mut warnings = Vec::new();
        if kit.lanes.values().any(|l| l.file.is_none()) {
            warnings.push("Skin sounds use the receiving skin.".into())
        }
        if token.skin_only {
            warnings.push("Skin sounds only is on. Turn it off to hear the kit samples.".into())
        }
        let shown = KitPreview { name: kit.name, rows: kit.map.rows.len(), samples: kit.audio.len(), changes: plan.changes.clone(), warnings };
        Ok(Preview { shown, path, token, source, plan, destination })
    }

    pub(super) fn stage(self, preview: Preview, tx: &mpsc::Sender<Event>) -> Result<Event, String> {
        let (kit, source) = files::load(&preview.path)?;
        if source != preview.source {
            return Err(STALE.into());
        }
        let clips = files::clips(&preview.plan.kit)?;
        let (plan, destination) = self.inspect(&kit)?;
        if plan != preview.plan || destination != preview.destination {
            return Err(STALE.into());
        }
        let mut claims = Claims { pending: self.pending, added: Vec::new() };
        for (name, bytes) in &plan.kit.audio {
            if !plan.reuse.contains(name) {
                let file = claims.pending.add(name, bytes)?;
                claims.added.push((file.name, file.sha256));
            }
        }
        let prepared = Box::new(Prepared::new(plan, claims.pending.clone(), clips));
        authorize(tx, |reply| Event::Apply(preview.token, prepared, reply))?;
        claims.added.clear();
        Ok(Event::Finished(Ok(format!("Loaded Drum Kit {}.", preview.shown.name))))
    }
}

/// Dropped on the worker, including when a receiver disappears or a later claim fails.
struct Claims {
    pending: Pending,
    added: Vec<(String, String)>,
}
impl Drop for Claims {
    fn drop(&mut self) {
        for (name, digest) in &self.added {
            self.pending.release_matching(name, digest)
        }
    }
}
