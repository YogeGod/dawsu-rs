//! A stopped selection draft. Only Apply writes to the document.
use crate::{
    Application,
    drum_view::{DrumView, visible_lanes},
};
use dawsu_audio::AudioClip;
use dawsu_editor_composer::{Composer, HitKey, ROTATE_STEP, ReplaceRefusal, Replacement, rotated};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{
    drums::{lane_for_key, lane_key},
    rules::lane_name,
};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    Fill,
    Accents,
}

pub struct Pad {
    pub name: String,
    lane: Result<SampleIdentity, &'static str>,
    clip: Option<Arc<AudioClip>>,
}
impl Pad {
    pub fn reason(&self) -> Option<&'static str> {
        self.lane.as_ref().err().copied()
    }
}

pub struct Draft {
    gesture: Gesture,
    generation: u64,
    history: u64,
    selection: u64,
    kit: u64,
    default_mode: bool,
    protected: bool,
    keys: Vec<HitKey>,
    times: Vec<f64>,
    levels: Vec<i32>,
    pads: Vec<Pad>,
    choices: Vec<Option<usize>>,
    // The preview uses row indices, never display labels as identity.
    labels: Vec<String>,
    source_rows: Vec<usize>,
    neighbours: Vec<Vec<usize>>,
    pinned: Vec<bool>,
    later: i32,
    projected: Vec<i32>,
}
fn stopped(app: &Application) -> Result<(), String> {
    if app.is_busy() || app.is_stroke_open() || app.is_playing() || app.tap_recording_armed() || app.midi_recorder_armed() {
        return Err("Stop playback and recording and finish the current edit first.".into());
    }
    Ok(())
}
fn routed(app: &Application, lane: &SampleIdentity) -> bool {
    app.drum_vst().is_some_and(|v| {
        v.routed_note_for(lane).is_some()
            || app.document().and_then(|d| d.composer.hitsounds().lane(lane)).is_some_and(|l| v.routed_note_for(&l.plays_as()).is_some())
    })
}

fn pads(app: &Application, drums: &DrumView, c: &Composer) -> Result<Vec<Pad>, String> {
    if !app.drum_vst_plays_routed_hits() {
        return Err("Turn off Skin sounds only to preview assigned samples.".into());
    }
    let map = drums.active_map(app).ok_or("Switch to Drums and assign samples first.")?;
    let lanes = visible_lanes(app);
    let hits = c.hitsounds();
    let mut pads: Vec<_> = map
        .rows
        .iter()
        .map(|row| {
            let resolve = || {
                let key = row.lane.as_deref().ok_or("Unassigned")?;
                let mut candidates = lanes.iter().filter(|l| {
                    let slot = hits.lane_slot(&l.identity).and_then(|s| hits.lane(s)).unwrap_or(l);
                    lane_key(slot) == key || lane_for_key(key, std::slice::from_ref(*l)).is_some()
                });
                let candidate = candidates.next().ok_or("Missing sample")?;
                if matches!(candidate.source, dawsu_hitsounding::LaneSource::Skin) && matches!(candidate.identity, SampleIdentity::File(_)) {
                    return Err("Missing sample");
                }
                let lane = &candidate.identity;
                if candidates.next().is_some() {
                    return Err("Several lanes match");
                }
                if routed(app, lane) {
                    return Err("Instrument velocity controls this row");
                }
                if app.listen_clip_for_lane(lane).is_none() {
                    return Err("Sample unavailable");
                }
                Ok(lane.clone())
            };
            let lane = resolve();
            let clip = lane.as_ref().ok().and_then(|l| app.listen_clip_for_lane(l)).cloned();
            Pad { name: row.name.clone(), lane, clip }
        })
        .collect();
    let mut seen = std::collections::HashSet::new();
    let mut repeated = std::collections::HashSet::new();
    for lane in pads.iter().filter_map(|p| p.lane.as_ref().ok()) {
        if !seen.insert(lane) {
            repeated.insert(lane.clone());
        }
    }
    for pad in &mut pads {
        if pad.lane.as_ref().is_ok_and(|l| repeated.contains(l)) {
            pad.lane = Err("Several rows share this lane");
        }
    }
    pads.sort_by_key(|p| p.lane.is_err());
    Ok(pads)
}
const STALE: &str = "The difficulty, selection, sample or kit changed. Cancel and start again.";
impl Draft {
    pub fn start(app: &Application, drums: &DrumView, gesture: Gesture) -> Result<Self, String> {
        stopped(app)?;
        let c = &app.document().ok_or(STALE)?.composer;
        let keys = c.selection_in_time_order();
        let len = keys.len();
        if len == 0 || len != c.selected.len() {
            return Err("Select hits first.".into());
        }
        if gesture == Gesture::Accents && keys.iter().any(|k| k.lane != keys[0].lane) {
            return Err("Select hits on one lane to rotate their accents.".into());
        }
        let pads = if gesture == Gesture::Fill { pads(app, drums, c)? } else { vec![] };
        let (times, levels): (Vec<f64>, Vec<i32>) = keys
            .iter()
            .map(|k| {
                let m = &c.hitsounds().moments()[k.moment];
                (m.time().ms(), m.hit_volume(&k.lane))
            })
            .unzip();
        let mut labels: Vec<_> = pads.iter().map(|pad| pad.name.clone()).collect();
        let mut rows: std::collections::HashMap<_, _> = pads.iter().enumerate().filter_map(|(i, p)| Some((p.lane.as_ref().ok()?.clone(), i))).collect();
        let mut row = |lane: &SampleIdentity| {
            *rows.entry(lane.clone()).or_insert_with(|| {
                labels.push(lane_name(lane));
                labels.len() - 1
            })
        };
        let source_rows = keys.iter().map(|k| row(&k.lane)).collect();
        let mut neighbours = vec![Vec::new(); len];
        if gesture == Gesture::Fill {
            let at: std::collections::HashMap<_, _> = times.iter().enumerate().map(|(i, t)| (t.to_bits(), i)).collect();
            for (moment, m) in c.hitsounds().moments().iter().enumerate() {
                let Some(&i) = at.get(&m.time().ms().to_bits()) else { continue };
                for lane in m.hits() {
                    if !c.selected.contains(&HitKey { moment, lane: lane.clone() }) {
                        neighbours[i].push(row(lane));
                    }
                }
            }
        }
        Ok(Self {
            gesture,
            labels,
            source_rows,
            neighbours,
            generation: app.document_generation(),
            history: c.history.version(),
            selection: c.selected.version(),
            kit: drums.revision(),
            default_mode: c.default_hitsound_mode,
            protected: c.protect_normals,
            keys,
            times,
            projected: levels.clone(),
            levels,
            pads,
            choices: vec![],
            pinned: vec![false; len],
            later: 0,
        })
    }
    fn check<'a>(&self, app: &'a Application, drums: &DrumView) -> Result<&'a Composer, String> {
        stopped(app)?;
        let c = &app.document().ok_or(STALE)?.composer;
        if app.document_generation() != self.generation
            || c.history.version() != self.history
            || c.selected.version() != self.selection
            || drums.revision() != self.kit
            || c.default_hitsound_mode != self.default_mode
            || c.protect_normals != self.protected
        {
            return Err(STALE.into());
        }
        Ok(c)
    }
    pub fn gesture(&self) -> Gesture {
        self.gesture
    }
    pub fn times(&self) -> &[f64] {
        &self.times
    }
    pub fn row_name(&self, i: usize) -> &str {
        &self.labels[i]
    }
    pub fn source_row(&self, i: usize) -> usize {
        self.source_rows[i]
    }
    pub fn neighbours(&self, i: usize) -> &[usize] {
        &self.neighbours[i]
    }
    pub fn level(&self, i: usize) -> i32 {
        self.levels[i]
    }
    pub fn projected(&self, i: usize) -> i32 {
        self.projected[i]
    }
    pub fn pinned(&self, i: usize) -> bool {
        self.pinned[i]
    }
    pub fn offset(&self) -> i32 {
        self.later
    }
    pub fn toggle(&mut self, i: usize) {
        self.pinned[i] = !self.pinned[i];
        self.turn(0);
    }
    pub fn turn(&mut self, by: i32) {
        self.later = self.later.saturating_add(by);
        self.projected = rotated(&self.levels, &self.pinned, self.later);
    }
    pub fn pads(&self) -> &[Pad] {
        &self.pads
    }
    pub fn progress(&self) -> usize {
        self.choices.len()
    }
    pub fn target_row(&self, i: usize) -> usize {
        self.choices.get(i).copied().flatten().unwrap_or(self.source_rows[i])
    }
    pub fn reset(&mut self) {
        self.choices.clear();
        self.later = 0;
        self.projected.clone_from(&self.levels);
    }
    pub fn back(&mut self) {
        self.choices.pop();
    }
    fn changes(&self) -> Vec<Replacement> {
        self.keys.iter().zip(&self.choices).filter_map(|(k, i)| Some((k.clone(), self.pads[(*i)?].lane.as_ref().ok()?.clone()))).collect()
    }
    pub fn choose(&mut self, app: &Application, drums: &DrumView, index: Option<usize>) -> Result<(), String> {
        let c = self.check(app, drums)?;
        let i = self.progress();
        if self.gesture != Gesture::Fill || i >= self.keys.len() {
            return Err("All hits chosen.".into());
        }
        if let Some(index) = index {
            let pad = self.pads.get(index).ok_or("Choose an assigned row.")?;
            let lane = pad.lane.as_ref().map_err(|why| why.to_string())?;
            if !same_sample(app, pad, lane) {
                return Err(STALE.into());
            }
            let key = &self.keys[i];
            if routed(app, &key.lane) {
                return Err("This hit uses instrument velocity. Skip it.".into());
            }
            c.check_replacement(&self.changes(), key, lane).map_err(reason)?;
            if let (Some(audio), Some(clip)) = (&app.playback.audio, &pad.clip) {
                audio.audition(clip.clone(), preview_gain(app, lane, self.levels[i])?);
            }
        }
        self.choices.push(index);
        Ok(())
    }
    pub fn ready(&self, app: &Application, drums: &DrumView) -> Result<bool, String> {
        let c = self.check(app, drums)?;
        if self.gesture == Gesture::Fill {
            return Ok(self.progress() == self.keys.len());
        }
        for (i, key) in self.keys.iter().enumerate() {
            if self.levels[i] == self.projected[i] {
                continue;
            }
            if routed(app, &key.lane) {
                return Err("Instrument velocity may change with volume. Choose a sample lane.".into());
            }
            if c.check_own_volume(key).is_err() {
                let hits = c.hitsounds();
                let others = hits.moments()[key.moment]
                    .hits()
                    .filter(|l| **l != key.lane && dawsu_editor_composer::default_mode::is_default_skin_lane(hits, l))
                    .map(lane_name)
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(format!("Hit {} shares its volume with {others}. Pin it to keep those sounds unchanged.", i + 1));
            }
        }
        Ok(self.levels != self.projected)
    }
    pub fn apply(&self, app: &mut Application, drums: &DrumView) -> Result<(), String> {
        if !self.ready(app, drums)? {
            return Err("Finish the draft first.".into());
        }
        let c = self.check(app, drums)?;
        if self.keys != c.selection_in_time_order() {
            return Err(STALE.into());
        }
        let changed = match self.gesture {
            Gesture::Fill => {
                let current = pads(app, drums, c)?;
                for (key, index) in self.keys.iter().zip(&self.choices) {
                    if let Some(i) = *index {
                        let pad = &self.pads[i];
                        let lane = pad.lane.as_ref().map_err(|_| STALE)?;
                        if current.get(i).is_none_or(|p| p.lane != pad.lane || p.name != pad.name) || !same_sample(app, pad, lane) || routed(app, &key.lane) {
                            return Err(STALE.into());
                        }
                    }
                }
                app.doc_session.document.as_mut().ok_or(STALE)?.composer.replace_hits(&self.changes()).map_err(|(_, why)| reason(why))?
            }
            Gesture::Accents => {
                let edits: Vec<_> = self.keys.iter().cloned().zip(self.projected.iter().copied()).collect();
                app.doc_session.document.as_mut().ok_or(STALE)?.composer.set_own_volumes(ROTATE_STEP, &edits).map_err(|_| STALE)?
            }
        };
        if changed > 0 {
            app.record_shared_base_overrides_if_needed();
            app.sync_audio();
            app.refresh_recovery_edit();
            app.bump_view_revision();
        }
        Ok(())
    }
}
pub(crate) fn preview_gain(app: &Application, lane: &SampleIdentity, level: i32) -> Result<f32, String> {
    let played = app.document().and_then(|d| d.composer.hitsounds().lane(lane)).ok_or(STALE)?.plays_as();
    Ok(dawsu_hitsounding::listen::gain(lane, level) as f32 * app.lane_gain(&played))
}
fn same_sample(app: &Application, pad: &Pad, lane: &SampleIdentity) -> bool {
    !routed(app, lane) && pad.clip.as_ref().zip(app.listen_clip_for_lane(lane)).is_some_and(|(a, b)| Arc::ptr_eq(a, b))
}
fn reason(why: ReplaceRefusal) -> &'static str {
    match why {
        ReplaceRefusal::Gone => STALE,
        ReplaceRefusal::Occupied => "There’s already a hit here. Choose another row or Skip.",
        ReplaceRefusal::Linked => "A sound set controls this hit. Skip it to keep the link.",
        ReplaceRefusal::Protected => "This hitnormal is protected. Skip it.",
        ReplaceRefusal::DefaultMode => "Default mode would change another skin hit. Choose another row or Skip.",
    }
}
