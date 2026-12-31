//! The velocity parts of one MIDI note in Rebuild from Instrument: which strength is which sound.

use serde::Serialize;

/// The most parts one note can have.
pub const MAX_PARTS: usize = 8;
/// The velocity a sound plays at until the mapper picks another.
pub const DEFAULT_VELOCITY: u8 = 100;
/// The fewest velocities a part keeps when an edge moves.
const MIN_WIDTH: u8 = 2;
const LAST: u8 = 127;

/// One part: the played strengths `low..=high`, and the one its hits are drawn and rendered at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VelocityZone {
    pub name: String,
    pub low: u8,
    pub high: u8,
    pub velocity: u8,
    /// Hits play at `velocity`. Otherwise they go by their volume, as on a row nobody touched.
    pub fixed: bool,
    /// The id of the drum row this part is in the current map.
    pub row: Option<String>,
    /// Its row has hits in the open difficulty, so the part cannot be removed.
    pub has_hits: bool,
    /// The sound the note had before anyone split it.
    pub first: bool,
}

impl VelocityZone {
    fn width(&self) -> u8 {
        self.high - self.low + 1
    }
}

/// A drum row as [`VelocityZones::from_rows`] reads it.
pub struct ZoneRow {
    pub id: String,
    pub name: String,
    pub strength: Option<u8>,
    pub range: Option<[u8; 2]>,
    pub has_hits: bool,
}

/// The parts of one note, softest first. They always cover 1 to 127 without a gap or an overlap,
/// so a played note never matches two sounds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VelocityZones {
    zones: Vec<VelocityZone>,
    /// The instrument's name for the note; new parts are named after it.
    base: String,
    edited: bool,
    /// The rows of removed parts.
    removed: Vec<String>,
}

impl VelocityZones {
    pub fn new(base: &str) -> Self {
        let zone =
            VelocityZone { name: base.to_owned(), low: 1, high: LAST, velocity: DEFAULT_VELOCITY, fixed: false, row: None, has_hits: false, first: true };
        Self { zones: vec![zone], base: base.to_owned(), edited: false, removed: Vec::new() }
    }

    /// The parts that the current map's `rows` of one note are; `None` when their ranges overlap,
    /// because nothing tells such rows apart. A gap goes to the part under it.
    pub fn from_rows(base: &str, mut rows: Vec<ZoneRow>) -> Option<Self> {
        let range = |row: &ZoneRow| row.range.map_or((1, LAST), |[low, high]| (low.max(1), high.clamp(1, LAST)));
        rows.sort_by_key(range);
        if rows.is_empty() || rows.len() > MAX_PARTS || rows.windows(2).any(|pair| range(&pair[0]).1 >= range(&pair[1]).0) {
            return None;
        }
        let lows: Vec<u8> = rows.iter().enumerate().map(|(i, row)| if i == 0 { 1 } else { range(row).0 }).collect();
        let zones = rows.into_iter().enumerate().map(|(i, row)| {
            let (low, high) = (lows[i], lows.get(i + 1).map_or(LAST, |next| next - 1));
            let velocity = row.strength.unwrap_or(DEFAULT_VELOCITY).clamp(low, high);
            VelocityZone { name: row.name, low, high, velocity, fixed: row.strength.is_some(), row: Some(row.id), has_hits: row.has_hits, first: true }
        });
        Some(Self { zones: zones.collect(), base: base.to_owned(), edited: false, removed: Vec::new() })
    }

    /// Lets these remembered parts split the one `row` that the current map has for the note: the
    /// part with its name takes it. `false` when the map's own row counts: these are not several
    /// parts, none has its name, or the row is one of them and the mapper merged the others.
    pub fn follow(&mut self, row: ZoneRow) -> bool {
        if self.zones.len() < 2 || self.zones.iter().any(|z| z.row.as_ref() == Some(&row.id)) {
            return false;
        }
        let Some(zone) = self.zones.iter_mut().find(|z| z.name.eq_ignore_ascii_case(&row.name)) else { return false };
        (zone.row, zone.has_hits) = (Some(row.id), row.has_hits);
        self.edited = true;
        true
    }

    /// Makes the part on `row` the sound the note had before anyone split it.
    pub fn set_first(&mut self, row: &str) {
        self.zones.iter_mut().for_each(|zone| zone.first = zone.row.as_deref() == Some(row));
    }

    pub fn zones(&self) -> &[VelocityZone] {
        &self.zones
    }

    /// Whether the mapper changed anything. Until then the rows keep their own settings as they are.
    pub fn is_edited(&self) -> bool {
        self.edited
    }

    /// The rows of the parts that were removed.
    pub fn removed_rows(&self) -> &[String] {
        &self.removed
    }

    /// The fixed velocity a row of part `index` gets.
    pub fn strength(&self, index: usize) -> Option<u8> {
        self.zones[index].fixed.then_some(self.zones[index].velocity)
    }

    /// The part that a note played at `velocity` belongs to.
    pub fn at(&self, velocity: u8) -> usize {
        self.zones.iter().position(|z| velocity <= z.high).unwrap_or(self.zones.len() - 1)
    }

    /// The velocities a row of part `index` answers to; `None` for all of them.
    pub fn input_range(&self, index: usize) -> Option<[u8; 2]> {
        let zone = &self.zones[index];
        (zone.width() < LAST).then_some([zone.low, zone.high])
    }

    pub fn can_split(&self) -> bool {
        self.zones.len() < MAX_PARTS && self.zones.iter().any(|z| z.width() >= 2 * MIN_WIDTH)
    }

    /// Halves the widest part. The half with its velocity keeps its row, name and hits; the other
    /// is a new sound. Its index, or `None` when nothing is left to halve. `soft` names a new
    /// softest part ("Ghost", "Soft").
    pub fn split(&mut self, soft: &str) -> Option<usize> {
        if !self.can_split() {
            return None;
        }
        let widest = (0..self.zones.len()).max_by_key(|&i| (self.zones[i].width(), std::cmp::Reverse(i)))?;
        let kept = &mut self.zones[widest];
        let (low, high) = (kept.low, kept.high);
        let middle = low + (high - low) / 2;
        let below = kept.velocity > middle;
        let (new_low, new_high) = if below { (low, middle) } else { (middle + 1, high) };
        (kept.low, kept.high) = if below { (middle + 1, high) } else { (low, middle) };
        let index = widest + usize::from(!below);
        let word = if index == 0 {
            soft
        } else if index == self.zones.len() {
            "Hard"
        } else {
            "Medium"
        };
        let name = self.free_name(word);
        let velocity = new_low + (new_high - new_low) / 2;
        self.zones.insert(index, VelocityZone { name, low: new_low, high: new_high, velocity, fixed: true, row: None, has_hits: false, first: false });
        self.fix_all();
        Some(index)
    }

    /// With several parts each needs its own velocity, or its hits would play another part's sound.
    fn fix_all(&mut self) {
        self.zones.iter_mut().for_each(|zone| zone.fixed = true);
        self.edited = true;
    }

    fn free_name(&self, word: &str) -> String {
        let free = |name: &String| !self.zones.iter().any(|z| z.name.eq_ignore_ascii_case(name));
        let base: String = self.base.chars().take(60).collect();
        let first = format!("{base} {word}");
        std::iter::once(first.clone()).chain((2..).map(|n| format!("{first} {n}"))).find(free).expect("numbers never run out")
    }

    /// Moves the edge above part `index` so that the part ends at `high`.
    pub fn move_edge(&mut self, index: usize, high: u8) {
        let Some([under, over]) = self.zones.get_mut(index..index + 2) else { return };
        let (least, most) = (under.low + MIN_WIDTH - 1, over.high.saturating_sub(MIN_WIDTH));
        if least > most || high.clamp(least, most) == under.high {
            return;
        }
        under.high = high.clamp(least, most);
        over.low = under.high + 1;
        for zone in [under, over] {
            zone.velocity = zone.velocity.clamp(zone.low, zone.high);
        }
        self.fix_all();
    }

    /// Sets the velocity the hits of part `index` play at, inside the part.
    pub fn set_velocity(&mut self, index: usize, velocity: u8) {
        let Some(zone) = self.zones.get_mut(index) else { return };
        let velocity = velocity.clamp(zone.low, zone.high);
        if velocity != zone.velocity {
            zone.velocity = velocity;
            zone.fixed = true;
            self.edited = true;
        }
    }

    pub fn rename(&mut self, index: usize, name: &str) {
        if let Some(zone) = self.zones.get_mut(index).filter(|z| z.name != name) {
            zone.name = name.to_owned();
            self.edited = true;
        }
    }

    /// A part with hits stays, and so does the only part.
    pub fn can_remove(&self, index: usize) -> bool {
        self.zones.len() > 1 && self.zones.get(index).is_some_and(|z| !z.has_hits)
    }

    /// Gives the velocities of part `index` to the part under it, or over it for the softest one.
    pub fn remove(&mut self, index: usize) -> bool {
        if !self.can_remove(index) {
            return false;
        }
        let gone = self.zones.remove(index);
        let neighbor = &mut self.zones[index.saturating_sub(1)];
        self.removed.extend(gone.row);
        (neighbor.low, neighbor.high) = (neighbor.low.min(gone.low), neighbor.high.max(gone.high));
        self.edited = true;
        true
    }
}

#[cfg(test)]
#[path = "../../../../tests/crates/dawsu-application/unit/drum_view/velocity_zones.rs"]
mod tests;
