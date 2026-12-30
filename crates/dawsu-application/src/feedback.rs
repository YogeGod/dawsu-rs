//! Snapshots for the private checklist. Disk access and hashing run on the worker.
use crate::{
    Application,
    local_notes::{CopyKey, Decision, Notes, Target},
};
use dawsu_editor_composer::HitKey;
use dawsu_foundation::{SampleIdentity, digest::sha256_hex};
use dawsu_hitsounding::rules::project_lane_key;
use dawsu_hitsounding::{Hitsounds, LaneSource, feedback_targets::anchors};
use std::{
    collections::{BTreeSet, HashMap},
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

type Stamp = (u32, Vec<u32>);
#[derive(PartialEq, Eq, Clone)]
pub struct Revision {
    pub key: CopyKey,
    pub path: PathBuf,
    generation: u64,
    history: u64,
    pending: u64,
}
impl Application {
    pub fn notes_revision(&self) -> Option<Revision> {
        let d = self.document()?;
        Some(Revision {
            key: self.notes_copy()?,
            path: d.path.clone(),
            generation: self.document_generation(),
            history: d.composer.history.version(),
            pending: d.pending.revision(),
        })
    }
    pub fn note_selection(&self) -> Option<(usize, String, u32)> {
        let d = self.document()?;
        let keys = d.composer.selected.items();
        if keys.len() != 1 {
            return None;
        }
        let key = keys.iter().next()?;
        let m = d.composer.hitsounds().moments().get(key.moment)?;
        m.has_hit(&key.lane).then(|| (key.moment, project_lane_key(&key.lane), m.time().ms().floor() as u32))
    }
    pub fn note_scan(&self, notes: &Notes) -> Option<Scan> {
        let d = self.document()?;
        let revision = self.notes_revision()?;
        if revision.key != notes.key {
            return None;
        }
        let hits = d.composer.hitsounds();
        let mut times = BTreeSet::new();
        let mut stamps = BTreeSet::new();
        for row in notes.comments.iter().flat_map(|g| &g.rows) {
            if let Some(s) = &row.stamp {
                times.insert(s.0);
                stamps.insert(s.clone());
            }
            if let Some(t) = &row.target {
                times.insert(t.anchor.ms);
            }
        }
        if let Some(r) = &notes.reminder {
            times.insert(r.hit.anchor.ms);
        }
        let selection = self.note_selection();
        times.insert(selection.as_ref().map_or(self.position_ms().floor() as u32, |s| s.2));
        let clips = hits
            .lanes()
            .iter()
            .filter(|l| matches!(l.source, LaneSource::Skin))
            .filter_map(|l| self.lane_clip(&l.identity).map(|c| (l.identity.clone(), c)))
            .collect();
        Some(Scan {
            revision,
            selection,
            stamps,
            times,
            clips,
            file: d.file.clone(),
            files: d.files.clone(),
            hits: hits.clone(),
            difficulties: d.difficulties.clone(),
            pending: d.pending.files().map(|f| (f.name.clone(), f.path.clone())).collect(),
        })
    }
    pub fn jump_note(&mut self, review: &Review, t: &Target) -> Result<(), &'static str> {
        if self.notes_revision().as_ref() != Some(&review.revision) {
            return Err("The map changed. Check again.");
        }
        let Some(candidate) = review.resolve(t) else {
            self.seek(t.anchor.ms as f64);
            return Err("Hit or lane missing or ambiguous. Kept the time. Select a hit and relink.");
        };
        let d = self.document().ok_or("Open the map first.")?;
        if d.path.file_name() != Some(std::ffi::OsStr::new(&t.diff)) {
            return Err("Open the linked difficulty first.");
        }
        let lane = d.composer.lanes.iter().position(|l| project_lane_key(l) == t.lane).ok_or("Lane missing. Select a hit and relink.")?;
        let key = HitKey { moment: candidate.moment, lane: d.composer.lanes[lane].clone() };
        let m = d.composer.hitsounds().moments().get(key.moment).filter(|m| m.has_hit(&key.lane)).ok_or("Hit changed. Check again.")?;
        let time = m.time().ms();
        self.select_hit(key, false);
        self.set_active_lane(lane);
        self.seek(time);
        self.set_viewport((time - 500.).max(0.), self.zoom(), self.row_height());
        if candidate.hit != *t || t.audio.is_none() {
            return Err("The sound changed or could not be verified. Listen again.");
        }
        Ok(())
    }
}
pub struct Scan {
    revision: Revision,
    selection: Option<(usize, String, u32)>,
    stamps: BTreeSet<Stamp>,
    times: BTreeSet<u32>,
    clips: HashMap<SampleIdentity, Arc<dawsu_audio::AudioClip>>,
    file: dawsu_osu_format::OsuFile,
    files: Vec<String>,
    hits: Hitsounds,
    difficulties: Vec<PathBuf>,
    pending: HashMap<String, PathBuf>,
}
pub struct Candidate {
    pub hit: Target,
    pub moment: usize,
}
pub struct Score {
    pub diff: String,
    pub matched: BTreeSet<Stamp>,
}
pub struct Review {
    pub revision: Revision,
    pub selection: Option<(usize, String, u32)>,
    pub scores: Vec<Score>,
    pub total: usize,
    pub skipped: usize,
    pub choices: Vec<Candidate>,
}
impl Review {
    pub fn resolve(&self, t: &Target) -> Option<&Candidate> {
        let mut matches = self.choices.iter().filter(|c| c.hit.diff == t.diff && c.hit.lane == t.lane && c.hit.anchor == t.anchor);
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    }
    pub fn reopen(&self, notes: &mut Notes) -> bool {
        let mut changed = false;
        for row in notes.comments.iter_mut().flat_map(|g| &mut g.rows) {
            if row.decision == Decision::Fixed
                && let Some(t) = &row.target
                && self.revision.path.file_name() == Some(std::ffi::OsStr::new(&t.diff))
                && self.resolve(t).is_none_or(|c| c.hit != *t || t.audio.is_none())
            {
                row.decision = Decision::Open;
                changed = true;
            }
        }
        changed
    }
    pub fn selected(&self) -> Option<&Target> {
        let (moment, lane, _) = self.selection.as_ref()?;
        let t = &self.choices.iter().find(|c| c.moment == *moment && c.hit.lane == *lane)?.hit;
        self.resolve(t).map(|c| &c.hit)
    }
}
fn read_bounded(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}
fn digest(path: &Path) -> Option<String> {
    read_bounded(path, 32 * 1024 * 1024).map(|bytes| sha256_hex(&bytes))
}
fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
impl Scan {
    fn audio(&self, id: &SampleIdentity) -> Option<String> {
        match &self.hits.lane(id)?.source {
            LaneSource::File(file) => {
                if let Some(path) = self.pending.get(file) {
                    return digest(path);
                }
                digest(&crate::safe_child(self.revision.path.parent()?, file).ok()?)
            }
            LaneSource::Skin => {
                let clip = self.clips.get(id)?;
                if clip.samples.len() > 8 * 1024 * 1024 {
                    return None;
                }
                let mut bytes = clip.sample_rate.to_le_bytes().to_vec();
                bytes.extend((clip.channels as u64).to_le_bytes());
                bytes.extend(clip.samples.iter().flat_map(|s| s.to_le_bytes()));
                Some(sha256_hex(&bytes))
            }
        }
    }
    pub fn run(self, cancel: &dyn Fn() -> bool) -> Option<Review> {
        let mut scores = vec![];
        let mut choices = vec![];
        let mut skipped = 0;
        let mut audio = HashMap::new();
        let mut paths = vec![self.revision.path.clone()];
        if !self.stamps.is_empty() {
            paths.extend(self.difficulties.iter().filter(|p| **p != self.revision.path).cloned());
        }
        for (i, path) in paths.iter().enumerate() {
            if cancel() {
                return None;
            }
            let diff = name(path);
            let other;
            let (file, hits) = if i == 0 {
                (&self.file, &self.hits)
            } else {
                if i >= 64 || path.parent() != self.revision.path.parent() {
                    skipped += 1;
                    continue;
                }
                let Some(bytes) = crate::safe_child(path.parent()?, &diff).ok().and_then(|p| read_bounded(&p, 16 * 1024 * 1024)) else {
                    skipped += 1;
                    continue;
                };
                let file = dawsu_osu_format::OsuFile::read(bytes).file;
                let dawsu_hitsounding::Decompiled::Done(hits) = dawsu_hitsounding::decompile(&file, &self.files, cancel, &mut |_, _| {}) else {
                    skipped += 1;
                    continue;
                };
                other = (file, hits);
                (&other.0, &other.1)
            };
            let mut matched = BTreeSet::new();
            for (moment, anchor) in anchors(file, hits) {
                if !self.times.contains(&anchor.ms) {
                    continue;
                }
                for stamp in self.stamps.range((anchor.ms, vec![])..).take_while(|s| s.0 == anchor.ms) {
                    if stamp.1.is_empty() || stamp.1.contains(&anchor.combo) {
                        matched.insert(stamp.clone());
                    }
                }
                if i != 0 {
                    continue;
                }
                let m = &hits.moments()[moment];
                for lane in m.hits() {
                    if cancel() {
                        return None;
                    }
                    let hash = audio.entry(lane.clone()).or_insert_with(|| self.audio(lane)).clone();
                    choices.push(Candidate {
                        moment,
                        hit: Target {
                            diff: diff.clone(),
                            anchor: anchor.clone(),
                            lane: project_lane_key(lane),
                            label: crate::lane_name(lane),
                            audio: hash,
                            volume: m.hit_volume(lane),
                        },
                    });
                }
            }
            scores.push(Score { diff, matched });
        }
        scores.sort_by_key(|s| std::cmp::Reverse(s.matched.len()));
        Some(Review { revision: self.revision, selection: self.selection, scores, total: self.stamps.len(), skipped, choices })
    }
}
