//! The moments Save left out of the `.osu`, kept in dawsu!'s project so they come back on reopen
//! (F052; Yoge, 2026-11-19/20). Like gain recovery, a record is staged before the `.osu` write and
//! promoted after it, and names each part by its object's ordinal in the written file.

use super::Document;
use super::gain_recovery::follow::{Key, Plays, Point, hit_points, matched, numbers, times_now};
use super::project::{lane_identity, lane_key};
use super::roll_back::{Held, LeftOut, MomentState, Part};
use dawsu_foundation::{SampleIdentity, SampleSet, digest::sha256_hex};
use dawsu_hitsounding::{BodyState, Decompiled, Hitsounds, MomentId, Place, SliderBody, decompile};
use dawsu_osu_format::{LineId, OsuFile};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Unwritten {
    current: Option<Record>,
    pending: Option<Record>,
    before: Option<String>,
    /// The record of the opened map when osu! saved it since, made out of `current`. Never stored.
    #[serde(skip)]
    followed: Option<Record>,
}

/// The left-out parts of one written file, by that file's digest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Record {
    pub(super) map_digest: String,
    moments: Vec<MomentRecord>,
    #[serde(default)]
    bodies: Vec<BodyRecord>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct MomentRecord {
    object: usize,
    node: Option<usize>,
    time_bits: u64,
    default_volume: i32,
    hits: Vec<HitRecord>,
    /// What the written file plays there, to tell later whether osu! changed the hit. Older builds
    /// ignore the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plays: Option<Vec<HitRecord>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct HitRecord {
    lane: String,
    volume: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct BodyRecord {
    object: usize,
    volume: i32,
    whistle: bool,
    set: Option<String>,
    whistle_set: Option<String>,
    whistle_lane: String,
    /// When the slider starts, and what the written file plays along it. Older builds ignore both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    time_bits: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plays: Option<Vec<HitRecord>>,
}

impl Unwritten {
    fn for_digest(&self, digest: &str) -> Option<&Record> {
        self.stored(digest).or_else(|| self.followed.as_ref().filter(|record| record.map_digest == digest))
    }

    fn stored(&self, digest: &str) -> Option<&Record> {
        self.pending
            .as_ref()
            .filter(|record| record.map_digest == digest && self.before.as_deref() != Some(digest))
            .or_else(|| self.current.as_ref().filter(|record| record.map_digest == digest))
    }

    /// True when no revision holds a left-out part.
    pub(crate) fn is_empty(&self) -> bool {
        self.current.iter().chain(self.pending.iter()).all(Record::is_empty)
    }

    /// Before writing `before`'s replacement: the record for the new file waits until it is written.
    pub(crate) fn stage(&mut self, before: &[u8], after: Record) {
        let digest = sha256_hex(before);
        if let Some(current) = self.for_digest(&digest) {
            self.current = Some(current.clone());
        }
        self.before = Some(digest);
        self.pending = Some(after);
        self.followed = None;
    }

    /// After the write: the staged record is the current one when it names the written bytes.
    pub(crate) fn promote(&mut self, written: &[u8]) {
        let digest = sha256_hex(written);
        if self.pending.as_ref().is_some_and(|pending| pending.map_digest == digest) {
            self.current = self.pending.take();
            self.before = None;
        }
    }

    /// When the map bytes are unchanged there is nothing to wait for.
    pub(crate) fn set_current(&mut self, record: Record) {
        self.current = Some(record);
        self.pending = None;
        self.before = None;
        self.followed = None;
    }

    /// True when the stored left-out parts belong to other contents than `digest`.
    pub(crate) fn is_elsewhere(&self, digest: &str) -> bool {
        self.stored(digest).is_none() && !self.is_empty()
    }

    /// Where the left-out hits were, to tell how far the map moved.
    pub(crate) fn points(&self) -> Vec<Point> {
        self.current.iter().flat_map(|record| &record.moments).filter_map(MomentRecord::point).collect()
    }

    /// Makes the record of the opened map, which osu! saved since and moved by `step` ms, out of
    /// the stored one: each part whose spot still plays what this program wrote there. Names the
    /// others, when there are both. `document` holds the hits as the map plays them.
    pub(crate) fn follow(&mut self, document: &Document, step: i64) -> Option<String> {
        let digest = sha256_hex(document.file.original_bytes());
        self.followed = None;
        if self.before.is_some() || !self.is_elsewhere(&digest) {
            return None;
        }
        let current = self.current.as_ref()?;
        let hits = document.composer.hitsounds();
        let numbers = numbers(&document.file);
        let (mut record, mut missed) = (Record { map_digest: digest, ..Record::default() }, Record::default());

        let now = hit_points(hits, &numbers);
        let (known, unknown): (Vec<_>, Vec<_>) = current.moments.iter().partition(|saved| saved.plays.is_some());
        missed.moments.extend(unknown.into_iter().cloned());
        let points: Vec<_> = known.iter().filter_map(|saved| saved.point()).collect();
        let matches = matched(&points, &now, step);
        let times = times_now(&points, &now, &matches, step);
        for ((saved, found), time) in known.into_iter().zip(matches).zip(times) {
            match found.map(|found| &now[found]) {
                Some(found) => record.moments.push(MomentRecord { object: found.object, time_bits: found.time.to_bits(), ..saved.clone() }),
                None => missed.moments.push(MomentRecord { time_bits: time.to_bits(), ..saved.clone() }),
            }
        }

        let slider = |body: &SliderBody| {
            let object = *numbers.get(&body.object().line())?;
            Some(Point { time: body.start().ms(), object, key: Key::SliderBody(plays_of(&body_plays(body))) })
        };
        let sliders: Vec<_> = hits.bodies().iter().filter_map(slider).collect();
        let (known, unknown): (Vec<_>, Vec<_>) = current.bodies.iter().partition(|saved| saved.point().is_some());
        missed.bodies.extend(unknown.into_iter().cloned());
        let points: Vec<_> = known.iter().filter_map(|saved| saved.point()).collect();
        for (saved, found) in known.into_iter().zip(matched(&points, &sliders, step)) {
            match found.map(|found| &sliders[found]) {
                Some(found) => record.bodies.push(BodyRecord { object: found.object, time_bits: Some(found.time.to_bits()), ..saved.clone() }),
                None => missed.bodies.push(saved.clone()),
            }
        }
        if record.is_empty() {
            return None;
        }
        self.followed = Some(record);
        (!missed.is_empty()).then(|| not_put_back(&[&missed]))
    }
}

/// The times of the moments these records hold, and how many slider bodies, for a warning.
fn times(records: &[&Record]) -> (Vec<f64>, usize) {
    let mut times: Vec<f64> = records.iter().flat_map(|record| record.moments.iter().map(|m| f64::from_bits(m.time_bits))).collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    let bodies = records.iter().map(|record| record.bodies.len()).max().unwrap_or(0);
    (times, bodies)
}

fn not_put_back(records: &[&Record]) -> String {
    let (times, bodies) = times(records);
    let mut named: Vec<_> = times.into_iter().map(clock).collect();
    match bodies {
        0 => {}
        1 => named.push("slider body volume".into()),
        n => named.push(format!("{n} slider body volumes")),
    }
    format!(
        "The difficulty changed outside dawsu!, so the moments the last Save left out were not put back ({}). The project keeps them until the next Save.",
        named.join(", ")
    )
}

fn plays_of(hits: &[HitRecord]) -> Plays {
    hits.iter().map(|hit| (hit.lane.clone(), hit.volume)).collect()
}

impl MomentRecord {
    fn point(&self) -> Option<Point> {
        Some(Point { time: f64::from_bits(self.time_bits), object: self.object, key: Key::Hit(self.node, plays_of(self.plays.as_ref()?)) })
    }
}

impl BodyRecord {
    fn point(&self) -> Option<Point> {
        Some(Point { time: f64::from_bits(self.time_bits?), object: self.object, key: Key::SliderBody(plays_of(self.plays.as_ref()?)) })
    }
}

/// What a slider plays between its ends: its slide, its whistle, and its ticks at each volume.
fn body_plays(body: &SliderBody) -> Vec<HitRecord> {
    let whistle = body.whistle().then(|| body.whistle_lane());
    let ticks: BTreeSet<_> = body.tick_events().map(|(_, lane, volume)| (lane.clone(), volume)).collect();
    let plays: Vec<_> = std::iter::once(body.slide().clone()).chain(whistle).map(|lane| (lane, body.volume())).chain(ticks).collect();
    hit_records(&plays)
}

impl Record {
    pub(crate) fn is_empty(&self) -> bool {
        self.moments.is_empty() && self.bodies.is_empty()
    }
}

fn location(place: Place) -> Option<(LineId, Option<usize>)> {
    match place {
        Place::Circle(id) | Place::SpinnerEnd(id) => Some((id.line(), None)),
        Place::SliderNode { object, node } => Some((object.line(), Some(node))),
        Place::NoObject => None,
    }
}

fn set_name(set: Option<SampleSet>) -> Option<String> {
    set.map(|set| {
        match set {
            SampleSet::Normal => "normal",
            SampleSet::Soft => "soft",
            SampleSet::Drum => "drum",
        }
        .to_string()
    })
}

fn set_of(name: &Option<String>) -> Result<Option<SampleSet>, String> {
    match name.as_deref() {
        None => Ok(None),
        Some("normal") => Ok(Some(SampleSet::Normal)),
        Some("soft") => Ok(Some(SampleSet::Soft)),
        Some("drum") => Ok(Some(SampleSet::Drum)),
        Some(other) => Err(format!("unknown sample set {other}")),
    }
}

fn hit_records(hits: &[(SampleIdentity, i32)]) -> Vec<HitRecord> {
    hits.iter().map(|(lane, volume)| HitRecord { lane: lane_key(lane), volume: *volume }).collect()
}

/// What a Save keeps of its left-out parts: the record for the written file, and the loose
/// moments of HS groups that never became a circle, which go to the project's loose hits.
pub(crate) struct Built {
    pub record: Record,
    pub loose: Vec<MomentState>,
}

/// Builds the record of `left_out` for `out`, the file this Save writes. `circles` names the
/// circle each HS group became, if any. `files` are the mapset's files with the mixes this Save adds.
pub(crate) fn build(left_out: &[LeftOut], out: &OsuFile, files: &[String], circles: &BTreeMap<i64, LineId>) -> Result<Built, String> {
    let bytes = out.to_bytes();
    let ordinals: HashMap<LineId, usize> = out.hit_objects().iter().enumerate().map(|(i, o)| (o.line(), i)).collect();
    let ordinal = |line: LineId| ordinals.get(&line).copied().ok_or("A left-out part has no object in the written file.");
    let mut record = Record { map_digest: sha256_hex(&bytes), moments: Vec::new(), bodies: Vec::new() };
    let mut loose = Vec::new();
    if left_out.is_empty() {
        return Ok(Built { record, loose });
    }
    let written = read_back(out, files)?;
    let at: HashMap<_, _> = written.moments().iter().filter_map(|moment| Some((location(moment.place())?, moment))).collect();
    let plays = |line: LineId, node: Option<usize>| at.get(&(line, node)).map(|moment| hit_records(&MomentState::of(moment).hits));
    for entry in left_out {
        match (entry.part, &entry.held) {
            (Part::Moment(place), Held::Moment(state)) => {
                let (line, node) = location(place).ok_or("A left-out moment has no object.")?;
                record.moments.push(MomentRecord {
                    object: ordinal(line)?,
                    node,
                    time_bits: state.time_bits,
                    default_volume: state.volume,
                    hits: hit_records(&state.hits),
                    plays: plays(line, node),
                });
            }
            (Part::Body(object), Held::Body(state)) => {
                let body = written.bodies().iter().find(|body| body.object().line() == object.line());
                record.bodies.push(BodyRecord {
                    object: ordinal(object.line())?,
                    volume: state.volume,
                    whistle: state.whistle,
                    set: set_name(state.set),
                    whistle_set: set_name(state.whistle_set),
                    whistle_lane: lane_key(&state.whistle_lane),
                    time_bits: body.map(|body| body.start().ms().to_bits()),
                    plays: body.map(body_plays),
                });
            }
            (Part::Group(time), Held::Group(states)) => match circles.get(&time) {
                // Written before: the circle keeps its last written hits, and reopening puts the
                // drawn ones back on it.
                Some(&line) => {
                    let mut lanes = BTreeSet::new();
                    let mut hits = Vec::new();
                    for (lane, volume) in states.iter().flat_map(|state| state.hits.iter()) {
                        if !lanes.insert(lane.clone()) {
                            return Err("Save can't keep a left-out HS circle that holds one sample twice. Undo the last change there and save again.".into());
                        }
                        hits.push((lane.clone(), *volume));
                    }
                    let time_bits = at.get(&(line, None)).ok_or("A left-out HS circle is missing.")?.time().ms().to_bits();
                    record.moments.push(MomentRecord {
                        object: ordinal(line)?,
                        node: None,
                        time_bits,
                        default_volume: states.first().map_or(100, |state| state.volume),
                        hits: hit_records(&hits),
                        plays: plays(line, None),
                    });
                }
                None => loose.extend(states.iter().cloned()),
            },
            _ => return Err("A left-out part does not match what it held.".into()),
        }
    }
    Ok(Built { record, loose })
}

/// The hits of `out` as reopening it reads them.
fn read_back(out: &OsuFile, files: &[String]) -> Result<Hitsounds, String> {
    match decompile(out, files, &|| false, &mut |_, _| {}) {
        Decompiled::Done(decoded) => Ok(decoded),
        _ => Err("Could not read back the written difficulty.".into()),
    }
}

fn clock(ms: f64) -> String {
    let rounded = ms.round().max(0.0) as u64;
    format!("{:02}:{:02}.{:03}", rounded / 60_000, rounded % 60_000 / 1000, rounded % 1000)
}

/// Puts the drawn hits of the record for the opened file back, without making them the
/// baseline, so each part still counts as changed. Returns whether anything was put back, or a
/// warning when the record is kept but not applied.
pub(crate) fn restore(document: &mut Document, unwritten: &Unwritten) -> Result<bool, String> {
    let digest = sha256_hex(document.file.original_bytes());
    let Some(record) = unwritten.for_digest(&digest) else {
        if unwritten.is_empty() {
            return Ok(false);
        }
        return Err(not_put_back(&unwritten.current.iter().chain(&unwritten.pending).collect::<Vec<_>>()));
    };
    if record.is_empty() {
        return Ok(false);
    }
    // The hits of a followed record were found by what the map plays, not by the exact time.
    let checked = check(document, record, unwritten.stored(&digest).is_some())
        .map_err(|error| format!("The moments the last Save left out could not be put back: {error}. The project keeps them until the next Save."))?;
    let (moments, bodies) = checked;
    let composer = &mut document.composer;
    composer.history.update_external(|hits| {
        for (id, volume, lanes) in &moments {
            hits.set_moment_state(*id, *volume, lanes.clone());
        }
        for (index, state) in &bodies {
            hits.set_body_state(*index, state.clone());
        }
    });
    for lane in composer.hitsounds().lanes().iter().map(|lane| lane.identity.clone()).collect::<Vec<_>>() {
        if !composer.lanes.contains(&lane) {
            composer.lanes.push(lane);
        }
    }
    Ok(true)
}

type Checked = (Vec<(MomentId, i32, Vec<(SampleIdentity, i32)>)>, Vec<(usize, BodyState)>);

/// Each record entry matched to the opened difficulty, or why one does not match.
fn check(document: &Document, record: &Record, same_times: bool) -> Result<Checked, String> {
    let objects = document.file.hit_objects();
    let hits = document.composer.hitsounds();
    let volume = |v: i32| if (0..=100).contains(&v) { Ok(v) } else { Err(format!("volume {v} is out of range")) };
    let mut moments = Vec::new();
    for saved in &record.moments {
        let object = objects.get(saved.object).ok_or("an object is missing")?;
        let id = hits.moments().iter().position(|m| location(m.place()) == Some((object.line(), saved.node))).ok_or("a moment is missing")?;
        if same_times && hits.moment(MomentId(id)).time().ms().to_bits() != saved.time_bits {
            return Err("a moment moved".into());
        }
        let lanes = saved
            .hits
            .iter()
            .map(|hit| Ok((lane_identity(&hit.lane).ok_or_else(|| format!("unknown lane {}", hit.lane))?, volume(hit.volume)?)))
            .collect::<Result<Vec<_>, String>>()?;
        moments.push((MomentId(id), volume(saved.default_volume)?, lanes));
    }
    let mut bodies = Vec::new();
    for saved in &record.bodies {
        let object = objects.get(saved.object).ok_or("a slider is missing")?;
        let index = hits.bodies().iter().position(|b| b.object().line() == object.line()).ok_or("a slider body is missing")?;
        let whistle_lane = lane_identity(&saved.whistle_lane).ok_or_else(|| format!("unknown lane {}", saved.whistle_lane))?;
        bodies.push((
            index,
            BodyState {
                set: set_of(&saved.set)?,
                volume: volume(saved.volume)?,
                whistle: saved.whistle,
                whistle_set: set_of(&saved.whistle_set)?,
                whistle_lane,
            },
        ));
    }
    Ok((moments, bodies))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(digest: &[u8], object: usize) -> Record {
        Record {
            map_digest: sha256_hex(digest),
            moments: vec![MomentRecord {
                object,
                node: Some(1),
                time_bits: 2500f64.to_bits(),
                default_volume: 80,
                hits: vec![HitRecord { lane: "Skin|soft-hitclap".into(), volume: 80 }, HitRecord { lane: "Skin|drum-hitclap".into(), volume: 60 }],
                plays: None,
            }],
            bodies: Vec::new(),
        }
    }

    #[test]
    fn a_staged_record_counts_for_the_new_file_only_once_promoted_or_after_a_crash() {
        let (old, new) = (b"old".as_slice(), b"new".as_slice());
        let mut unwritten = Unwritten::default();
        unwritten.set_current(record(old, 0));
        unwritten.stage(old, record(new, 1));
        // A crash between the `.osu` write and the promote: the new file finds its pending record.
        assert_eq!(unwritten.for_digest(&sha256_hex(new)).map(|r| r.moments[0].object), Some(1));
        assert_eq!(unwritten.for_digest(&sha256_hex(old)).map(|r| r.moments[0].object), Some(0));
        unwritten.promote(new);
        assert_eq!(unwritten.current.as_ref().map(|r| r.moments[0].object), Some(1));
        assert!(unwritten.pending.is_none() && unwritten.before.is_none());
        unwritten.stage(new, Record { map_digest: sha256_hex(new), ..Record::default() });
        assert!(unwritten.for_digest(&sha256_hex(new)).is_some_and(|r| r.moments[0].object == 1), "the same bytes keep the old record until promoted");
        unwritten.promote(new);
        assert!(unwritten.is_empty());
        assert_eq!(times(&unwritten.current.iter().collect::<Vec<_>>()), (Vec::<f64>::new(), 0));
    }

    #[test]
    fn the_record_round_trips_and_a_body_list_may_be_missing() {
        let mut unwritten = Unwritten::default();
        unwritten.set_current(record(b"map", 41));
        let json = serde_json::to_value(&unwritten).unwrap();
        assert_eq!(json["current"]["moments"][0]["hits"][1]["lane"], "Skin|drum-hitclap");
        assert_eq!(serde_json::from_value::<Unwritten>(json).unwrap(), unwritten);
        let old: Unwritten = serde_json::from_str(r#"{"current":{"map_digest":"x","moments":[]}}"#).unwrap();
        assert!(old.is_empty());
        assert_eq!(clock(62_500.4), "01:02.500");
    }
}
