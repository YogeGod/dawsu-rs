use super::*;

pub(super) fn volume(note: &RecordedMidiNote) -> i32 {
    (f64::from(note.velocity) * 100.0 / 127.0).round().clamp(5.0, 100.0) as i32
}

type InputRow = (SampleIdentity, String, Option<u8>, Option<[u8; 2]>);
pub(crate) type Defaults = std::sync::Arc<HashMap<SampleIdentity, DrumStrike>>;

pub(crate) struct Routes {
    pub(crate) defaults: Defaults,
    pub(crate) grids: HashMap<SampleIdentity, u32>,
    fallback: HashMap<u8, SampleIdentity>,
    rows: HashMap<u8, Vec<InputRow>>,
}

impl Routes {
    pub(crate) fn new(composer: &Composer, map: Option<&DrumMap>) -> Self {
        let mut routes = Self { defaults: Default::default(), grids: HashMap::new(), fallback: build_pitch_to_lane_map(composer, map), rows: HashMap::new() };
        let model = composer.hitsounds();
        let lanes = model.lanes();
        for row in map.into_iter().flat_map(|kit| &kit.rows) {
            let Some(i) = row.lane.as_deref().and_then(|key| crate::drum_view_snapshot::resolve_row_lane_index(lanes, model, key)) else { continue };
            if let Some(divisor) = row.snap_divisor {
                routes.grids.insert(lanes[i].identity.clone(), divisor);
            }
            let Some(pitch) = row.input_note.or(row.midi_note) else { continue };
            routes.fallback.retain(|_, lane| lane != &lanes[i].identity);
            if let Some(velocity) = row.strength {
                std::sync::Arc::make_mut(&mut routes.defaults).insert(lanes[i].identity.clone(), DrumStrike { velocity, row_id: Some(row.id.clone()) });
            }
            routes.rows.entry(pitch).or_default().push((lanes[i].identity.clone(), row.id.clone(), row.midi_channel, row.input_velocity));
        }
        routes
    }

    /// The lanes that are one part of a note's velocities. A hit there plays its part, never what
    /// its volume would give, because that can be another sound.
    pub(crate) fn parts(composer: &Composer, map: &DrumMap) -> HashMap<SampleIdentity, DrumStrike> {
        let model = composer.hitsounds();
        let part = |row: &dawsu_hitsounding::drums::DrumRow| {
            let velocity = row.strength.filter(|_| row.input_velocity.is_some() && row.midi_note.is_some())?;
            let lane = crate::drum_view_snapshot::resolve_row_lane_index(model.lanes(), model, row.lane.as_deref()?)?;
            Some((model.lanes()[lane].identity.clone(), DrumStrike { velocity, row_id: Some(row.id.clone()) }))
        };
        map.rows.iter().filter_map(part).collect()
    }

    pub(crate) fn has_input(&self, pitch: u8) -> bool {
        self.rows.contains_key(&pitch)
    }

    pub(crate) fn resolve(&self, note: &RecordedMidiNote, selected: Option<&SampleIdentity>) -> Result<Option<(SampleIdentity, DrumStrike)>, String> {
        if note.velocity == 0 {
            return Ok(None);
        }
        let strength = |row_id| DrumStrike { velocity: note.velocity.min(127), row_id };
        let Some(rows) = self.rows.get(&note.pitch) else {
            return Ok(map_pitch_to_lane(note.pitch, &self.fallback).map(|lane| (lane, strength(None))));
        };
        let matches =
            |row: &&InputRow| row.2.is_none_or(|ch| ch == note.channel.saturating_add(1)) && row.3.is_none_or(|[lo, hi]| (lo..=hi).contains(&note.velocity));
        let mut candidates = rows.iter().filter(matches);
        let Some(first) = candidates.next() else { return Ok(None) };
        let row = if candidates.next().is_none() {
            first
        } else {
            let mut selected_rows = rows.iter().filter(matches).filter(|r| selected == Some(&r.0));
            let row = selected_rows.next().ok_or_else(|| format!("Select a drum row for shared MIDI note {} before recording.", note.pitch))?;
            if selected_rows.next().is_some() {
                return Err(format!("Separate the overlapping velocity ranges for MIDI note {} before recording.", note.pitch));
            }
            row
        };
        Ok(Some((row.0.clone(), strength(Some(row.1.clone())))))
    }
}

#[test]
fn overlapping_shared_lane_requires_distinct_ranges() {
    let lane = SampleIdentity::File("snare.wav".into());
    let row = |id: &str| (lane.clone(), id.to_owned(), None, Some([60, 90]));
    let routes =
        Routes { defaults: Default::default(), grids: HashMap::new(), fallback: HashMap::new(), rows: [(38, vec![row("ghost"), row("accent")])].into() };
    let note = RecordedMidiNote { time_ms: 0., pitch: 38, velocity: 72, channel: 0, duration_ms: None };
    assert!(routes.resolve(&note, Some(&lane)).is_err());
}
