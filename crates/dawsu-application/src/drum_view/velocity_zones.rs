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

    /// Lets these remembered parts continue the current map's `rows` of the same note: a part takes
    /// the row with its name. `false` when a row fits no part; the map's own parts count then.
    pub fn follow(&mut self, rows: Vec<ZoneRow>) -> bool {
        let part_of = |row: &ZoneRow| match &self.zones[..] {
            [_] if rows.len() == 1 => Some(0),
            zones => zones.iter().position(|z| z.name.eq_ignore_ascii_case(&row.name)),
        };
        let parts: Vec<Option<usize>> = rows.iter().map(part_of).collect();
        if parts.iter().enumerate().any(|(i, part)| part.is_none() || parts[..i].contains(part)) {
            return false;
        }
        let several = self.zones.len() > 1;
        for (row, part) in rows.into_iter().zip(parts) {
            let part = part.expect("checked above");
            let (range, strength) = (self.input_range(part), self.strength(part));
            let zone = &mut self.zones[part];
            if several {
                self.edited |= row.range != range || row.strength != strength;
            } else {
                // One sound keeps what the mapper set on its row.
                (zone.name, zone.fixed) = (row.name, row.strength.is_some());
                zone.velocity = row.strength.unwrap_or(DEFAULT_VELOCITY);
            }
            (zone.row, zone.has_hits) = (Some(row.id), row.has_hits);
        }
        true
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
mod tests {
    use super::*;

    fn row(id: &str, range: Option<[u8; 2]>, strength: Option<u8>) -> ZoneRow {
        ZoneRow { id: id.into(), name: id.into(), strength, range, has_hits: false }
    }

    fn shape(zones: &VelocityZones) -> Vec<(&str, u8, u8, u8)> {
        zones.zones().iter().map(|z| (z.name.as_str(), z.low, z.high, z.velocity)).collect()
    }

    fn assert_covers(zones: &VelocityZones) {
        let parts = zones.zones();
        assert!((1..=MAX_PARTS).contains(&parts.len()));
        assert_eq!((parts[0].low, parts[parts.len() - 1].high), (1, 127));
        assert!(parts.windows(2).all(|p| p[0].high + 1 == p[1].low), "{parts:?}");
        assert!(parts.iter().all(|z| z.low <= z.velocity && z.velocity <= z.high), "{parts:?}");
        for velocity in 1..=127 {
            let zone = &parts[zones.at(velocity)];
            assert!((zone.low..=zone.high).contains(&velocity));
        }
    }

    #[test]
    fn a_split_keeps_the_sound_that_plays_now_and_adds_softer_and_harder_ones() {
        let mut zones = VelocityZones::from_rows("Snare", vec![row("Snare", None, None)]).unwrap();
        assert_eq!((zones.is_edited(), zones.strength(0)), (false, None), "a sound nobody touched plays by volume");
        assert_eq!(zones.split("Ghost"), Some(0));
        assert_eq!((zones.strength(0), zones.strength(1)), (Some(32), Some(100)));
        assert_eq!(shape(&zones), [("Snare Ghost", 1, 64, 32), ("Snare", 65, 127, 100)]);
        assert_eq!(zones.zones()[1].row.as_deref(), Some("Snare"), "the old row stays with its velocity");
        zones.move_edge(0, 45);
        assert_eq!(zones.split("Ghost"), Some(1));
        assert_eq!(shape(&zones), [("Snare Ghost", 1, 45, 32), ("Snare Medium", 46, 86, 66), ("Snare", 87, 127, 100)]);
        zones.set_velocity(2, 90);
        zones.move_edge(1, 60);
        assert_eq!(zones.split("Ghost"), Some(3));
        assert_eq!(zones.zones()[3].name, "Snare Hard", "a part over the old sound is a harder one");
    }

    #[test]
    fn an_edge_and_a_velocity_stay_inside_their_parts() {
        let mut zones = VelocityZones::new("Ride");
        zones.split("Soft");
        zones.move_edge(0, 127);
        assert_eq!(shape(&zones), [("Ride Soft", 1, 125, 32), ("Ride", 126, 127, 126)]);
        zones.move_edge(0, 0);
        assert_eq!(shape(&zones), [("Ride Soft", 1, 2, 2), ("Ride", 3, 127, 126)]);
        zones.set_velocity(1, 1);
        assert_eq!(zones.zones()[1].velocity, 3);
        let before = zones.clone();
        zones.move_edge(1, 60);
        zones.set_velocity(9, 60);
        assert_eq!(zones, before, "there is no edge above the hardest part");
    }

    #[test]
    fn a_removed_part_goes_to_its_neighbor_unless_it_has_hits() {
        let rows = vec![row("soft", Some([1, 40]), Some(20)), row("mid", Some([41, 90]), Some(70)), row("hard", Some([91, 127]), Some(120))];
        let mut zones = VelocityZones::from_rows("Snare", rows).unwrap();
        zones.zones[1].has_hits = true;
        assert!(!zones.remove(1) && !zones.is_edited());
        assert!(zones.remove(2) && zones.remove(0));
        assert_eq!(shape(&zones), [("mid", 1, 127, 70)]);
        assert_eq!((zones.input_range(0), zones.can_remove(0)), (None, false));
        assert_eq!(zones.removed_rows(), ["hard", "soft"]);
    }

    #[test]
    fn rows_that_overlap_are_no_parts_and_a_gap_is_filled() {
        assert_eq!(VelocityZones::from_rows("Snare", vec![row("a", None, None), row("b", None, None)]), None);
        assert_eq!(VelocityZones::from_rows("Snare", vec![row("a", Some([1, 60]), None), row("b", Some([60, 127]), None)]), None);
        assert_eq!(VelocityZones::from_rows("Snare", Vec::new()), None);
        let zones = VelocityZones::from_rows("Snare", vec![row("b", Some([70, 120]), Some(75)), row("a", Some([5, 50]), Some(9))]).unwrap();
        assert_eq!(shape(&zones), [("a", 1, 69, 9), ("b", 70, 127, 75)]);
        assert!(!zones.is_edited(), "reading a map changes nothing in it");
    }

    #[test]
    fn remembered_parts_take_the_rows_with_their_names() {
        let kit = || VelocityZones::from_rows("Snare", vec![row("Ghost", Some([1, 50]), Some(30)), row("Snare", Some([51, 127]), Some(100))]).unwrap();
        let current = |id: &str, name: &str, range, strength| ZoneRow { name: name.into(), ..row(id, range, strength) };
        let mut zones = kit();
        assert!(zones.follow(vec![current("now", "snare", None, None)]) && zones.is_edited(), "the snare gives up its soft half");
        assert_eq!(zones.zones().iter().map(|z| z.row.as_deref().unwrap()).collect::<Vec<_>>(), ["Ghost", "now"]);
        let mut zones = kit();
        assert!(zones.follow(vec![current("a", "Ghost", Some([1, 50]), Some(30)), current("b", "Snare", Some([51, 127]), Some(100))]));
        assert!(!zones.is_edited(), "the map has these parts already");
        assert!(!kit().follow(vec![current("a", "Rimshot", None, None)]));
    }

    #[test]
    fn any_edits_leave_every_velocity_with_one_sound() {
        let mut seed = 7u32;
        let mut next = |below: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) % below
        };
        let mut zones = VelocityZones::new("Snare");
        for _ in 0..20_000 {
            let index = next(9) as usize;
            match next(4) {
                0 => {
                    zones.split("Ghost");
                }
                1 => zones.move_edge(index, next(256) as u8),
                2 => zones.set_velocity(index, next(256) as u8),
                _ => {
                    zones.remove(index);
                }
            }
            assert_covers(&zones);
            let mut names: Vec<_> = zones.zones().iter().map(|z| z.name.to_lowercase()).collect();
            names.sort();
            names.dedup();
            assert_eq!(names.len(), zones.zones().len(), "two parts of one note with one name");
        }
    }
}
