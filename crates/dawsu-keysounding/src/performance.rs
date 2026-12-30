//! Manual voice assignments are resolved against musical object identity before
//! the automatic matcher sees the remaining keys. No source index is persisted.
use crate::generate::{MapSlot, SyncTarget, extract_map_slots};
use crate::model::{KeysoundDocument, KeysoundTrack};
use dawsu_osu_format::{ObjectKind, OsuFile};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reference {
    pub name: String,
    pub sha256: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assignment {
    pub track_id: u64,
    pub target: Target,
    pub voices: Vec<u64>,
    pub keep_timing: bool,
    pub anchor_ms: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub difficulty: String,
    pub x: f32,
    pub column: u8,
    pub y: f32,
    pub time_ms: f64,
    pub end_ms: Option<f64>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StyleSpan {
    pub track_id: u64,
    pub start_ms: f64,
    pub end_ms: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Voice {
    pub pitch: u8,
    pub velocity: u8,
    pub offset_ms: f64,
    pub duration_ms: f64,
    pub pizzicato: bool,
}
impl KeysoundDocument {
    pub fn has_performance_edits(&self) -> bool {
        self.reference.is_some()
            || !self.assignments.is_empty()
            || !self.styles.is_empty()
            || self.tracks.iter().any(|t| t.notes.iter().any(|n| n.voice_id.is_some()))
    }
}

pub fn supported(t: &KeysoundTrack) -> bool {
    !t.is_drum && !t.instrument.is_drum && t.instrument.soundfont_path.is_none() && t.instrument.vst3_plugin_uid.is_none()
}
pub fn can_assign(t: &KeysoundTrack) -> bool {
    supported(t)
        || (!t.is_drum
            && !t.instrument.is_drum
            && t.instrument.vst3_plugin_uid.is_none()
            && t.instrument
                .soundfont_path
                .as_deref()
                .and_then(|p| std::path::Path::new(p).extension())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("sfz") || ext.eq_ignore_ascii_case("sf2")))
}
impl Target {
    pub fn identity(&self) -> (&str, u64, u32, u32, u8, Option<u64>) {
        (&self.difficulty, self.time_ms.to_bits(), self.x.to_bits(), self.y.to_bits(), self.column, self.end_ms.map(f64::to_bits))
    }
}
pub fn targets(map: &OsuFile) -> Vec<Target> {
    let count = map.value("Difficulty", "CircleSize").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(4.).round().clamp(1., 18.);
    let difficulty = map.value("General", "Mode").unwrap_or_default()
        + "\n"
        + &["Artist", "Title", "Creator", "Version", "BeatmapID"].map(|k| map.value("Metadata", k).unwrap_or_default()).join("\n")
        + "\n"
        + &map.value("Difficulty", "CircleSize").unwrap_or_default();
    let difficulty = dawsu_foundation::digest::sha256_hex(difficulty.as_bytes());
    map.hit_objects_shared()
        .iter()
        .filter_map(|o| {
            let end_ms = match o.kind() {
                ObjectKind::Circle => None,
                ObjectKind::Hold { end } => Some(*end),
                _ => return None,
            };
            Some(Target {
                column: (o.x() * count / 512.).floor().clamp(0., count - 1.) as u8 + 1,
                y: o.y(),
                difficulty: difficulty.clone(),
                x: o.x(),
                time_ms: o.time(),
                end_ms,
            })
        })
        .collect()
}
type Reservations = BTreeMap<(u64, usize), usize>;
impl KeysoundDocument {
    pub fn pizzicato(&self, id: u64, time: f64) -> bool {
        self.styles.iter().any(|s| s.track_id == id && time >= s.start_ms && time < s.end_ms)
    }
    pub fn paint_style(&mut self, id: u64, start: f64, end: f64, pluck: bool) -> Result<(), String> {
        if !start.is_finite() || !end.is_finite() || end <= start {
            return Err("Select a note range.".into());
        }
        if pluck && !self.tracks.iter().any(|t| t.id == id && supported(t)) {
            return Err("Playing styles require the built-in synth.".into());
        }
        let mut next = vec![];
        for s in self.styles.drain(..) {
            if s.track_id != id || s.end_ms <= start || s.start_ms >= end {
                next.push(s);
                continue;
            }
            if s.start_ms < start {
                next.push(StyleSpan { end_ms: start, ..s });
            }
            if s.end_ms > end {
                next.push(StyleSpan { start_ms: end, ..s });
            }
        }
        if pluck {
            next.push(StyleSpan { track_id: id, start_ms: start, end_ms: end });
        }
        self.styles = next;
        Ok(())
    }
    pub fn reset_chord(&mut self, id: u64, at: f64) {
        self.assignments.retain(|a| a.track_id != id || a.target.time_ms != at);
        let active = self.assignments.iter().filter(|a| a.track_id == id).flat_map(|a| a.voices.iter().copied()).collect::<HashSet<_>>();
        if let Some(t) = self.tracks.iter_mut().find(|t| t.id == id) {
            for n in &mut t.notes {
                if n.voice_id.is_some_and(|v| !active.contains(&v)) {
                    n.voice_id = None;
                }
            }
        }
    }
    pub fn clear_assignments(&mut self, id: u64) {
        self.assignments.retain(|a| a.track_id != id);
        if let Some(t) = self.tracks.iter_mut().find(|t| t.id == id) {
            for n in &mut t.notes {
                n.voice_id = None;
            }
        }
    }
    pub fn assign(&mut self, map: &OsuFile, id: u64, indices: &[usize], columns: &[usize], keep_timing: bool) -> Result<(), String> {
        if indices.is_empty() || indices.len() != columns.len() || indices.iter().collect::<HashSet<_>>().len() != indices.len() {
            return Err("Choose each voice once.".into());
        }
        let mut next = self.clone();
        let mut uid = next
            .tracks
            .iter()
            .flat_map(|t| &t.notes)
            .filter_map(|n| n.voice_id)
            .chain(next.assignments.iter().flat_map(|a| a.voices.iter().copied()))
            .max()
            .unwrap_or(0);
        let t = next.tracks.iter_mut().find(|t| t.id == id).ok_or("Track missing.")?;
        let keys = targets(map);
        let mut groups = BTreeMap::<usize, Vec<u64>>::new();
        let mut anchor = f64::INFINITY;
        let mut selected = HashSet::new();
        for (&i, &c) in indices.iter().zip(columns) {
            let n = t.notes.get_mut(i).ok_or("Note missing.")?;
            let key = keys.get(c).ok_or("Key missing.")?;
            if n.voice_id.is_none() {
                uid = uid.checked_add(1).ok_or("No voice IDs left.")?;
                n.voice_id = Some(uid)
            }
            let v = n.voice_id.unwrap();
            selected.insert(v);
            anchor = anchor.min(n.start_ms);
            if key.time_ms != keys[columns[0]].time_ms {
                return Err("Choose keys at the same time.".into());
            }
            groups.entry(c).or_default().push(v);
        }
        for a in next.assignments.iter_mut().filter(|a| a.track_id == id) {
            a.voices.retain(|v| !selected.contains(v));
        }
        next.assignments.retain(|a| !a.voices.is_empty());
        for (c, voices) in groups {
            if let Some(existing) = next.assignments.iter_mut().find(|a| a.track_id == id && a.target.identity() == keys[c].identity()) {
                if existing.keep_timing != keep_timing || (keep_timing && anchor < existing.anchor_ms) {
                    return Err("Select all notes on this key together to change their timing or start the strum earlier.".into());
                }
                existing.anchor_ms = existing.anchor_ms.min(anchor);
                existing.voices.extend(voices);
            } else {
                next.assignments.push(Assignment { track_id: id, target: keys[c].clone(), voices, keep_timing, anchor_ms: anchor });
            }
        }
        next.validate_performance(map)?;
        *self = next;
        Ok(())
    }
    pub fn validate_performance(&self, map: &OsuFile) -> Result<(), String> {
        if !self.has_performance_edits() {
            return Ok(());
        }
        self.reservations(map, &extract_map_slots(map)).map(|_| ())
    }
    pub(crate) fn reservations(&self, map: &OsuFile, slots: &[MapSlot]) -> Result<Reservations, String> {
        let mut out = Reservations::new();
        if self.assignments.is_empty() && self.styles.is_empty() {
            return Ok(out);
        }
        let keys = targets(map);
        let mut keys_at = BTreeMap::new();
        for (i, key) in keys.iter().enumerate() {
            keys_at.entry(key.identity()).and_modify(|slot| *slot = None).or_insert(Some(i));
        }
        let mut by_id = BTreeMap::new();
        for track in &self.tracks {
            for (i, n) in track.notes.iter().enumerate() {
                if let Some(id) = n.voice_id
                    && by_id.insert((track.id, id), (i, n)).is_some()
                {
                    return Err("Assignment suspended. Duplicate voice identity.".into());
                }
            }
        }
        let positions = slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| matches!(s.target, SyncTarget::Circle { .. } | SyncTarget::HoldHead { .. }).then_some(i))
            .collect::<Vec<_>>();
        let mut claimed = HashSet::new();
        let solo = self.tracks.iter().any(|t| t.solo);
        for s in &self.styles {
            if s.end_ms <= s.start_ms || !self.tracks.iter().any(|t| t.id == s.track_id) {
                return Err("Styles suspended. Check the style span and its track.".into());
            }
        }
        for a in &self.assignments {
            let &candidate = keys_at.get(&a.target.identity()).ok_or("Assignment suspended. The original key is missing.")?;
            let c = candidate.ok_or("Assignment suspended. Multiple objects match the same key.")?;
            if !claimed.insert(c) || a.voices.is_empty() {
                return Err("Assignment suspended. This key is ambiguous or already in use.".into());
            }
            let t = self.tracks.iter().find(|t| t.id == a.track_id).ok_or("Assigned track missing.")?;
            if !can_assign(t) {
                return Err("Assignments require the built-in synth or a sample instrument.".into());
            }
            if t.muted || (solo && !t.solo) {
                return Err("Assignment suspended. Unmute the assigned track.".into());
            }
            let &slot = positions.get(c).ok_or("Assignment suspended. The original slot is missing.")?;
            for v in &a.voices {
                let &(i, n) = by_id.get(&(t.id, *v)).ok_or("Assignment suspended. A voice was deleted.")?;
                if n.muted || out.insert((t.id, i), slot).is_some() {
                    return Err("Assignment suspended. A voice is muted or ambiguous.".into());
                }
                if !(0.0..=10000.).contains(&(n.start_ms - a.anchor_ms))
                    || (!a.keep_timing && (n.start_ms - a.target.time_ms).abs() > 100.)
                    || (a.anchor_ms - a.target.time_ms).abs() > 100.
                {
                    return Err("Assignment suspended. Reassign moved notes.".into());
                }
            }
        }
        Ok(out)
    }
}
