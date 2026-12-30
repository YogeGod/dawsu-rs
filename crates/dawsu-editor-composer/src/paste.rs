use crate::{Composer, HitKey, default_mode, destination_at, nearest_moment};
use dawsu_editor::Clipboard;
use dawsu_foundation::{CustomIndex, SampleIdentity, SongTime, Sound};
use dawsu_hitsounding::{Hitsounds, MomentId, Place, model::DrumStrike};
use std::collections::{HashMap, HashSet};

/// Whether moment `id` already has the hit a paste of `lane` would place. In default mode a skin
/// lane is the canonical index-0 lane, and an index-1 skin hit of the same set and sound is the
/// same default hit.
pub(crate) fn already_there(h: &Hitsounds, id: MomentId, lane: &SampleIdentity, default_mode: bool) -> bool {
    let moment = h.moment(id);
    match *lane {
        SampleIdentity::Standard { set, sound: Sound::Hit(role), .. } if default_mode && default_mode::is_default_skin_lane(h, lane) => {
            let index_1 = SampleIdentity::Standard { set, sound: Sound::Hit(role), index: CustomIndex::new(1) };
            moment.has_hit(&default_mode::canonical_default_lane(set, role)) || (moment.has_hit(&index_1) && default_mode::is_default_skin_lane(h, &index_1))
        }
        _ => moment.has_hit(lane),
    }
}

/// Keep every fraction of a millisecond. Positive and negative zero are the same song time.
fn time_key(time: SongTime) -> u64 {
    if time.ms() == 0.0 { 0 } else { time.ms().to_bits() }
}

/// What a paste did: the hits it placed, and the hits it skipped because their lane already had a
/// hit at that moment, from before or from this paste (that hit keeps its volume and color).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PasteReport {
    pub added: usize,
    pub skipped: usize,
}

/// One copied hit with the exact song time it had.
#[derive(Debug, Clone)]
pub(crate) struct ClipboardHit {
    time: SongTime,
    lane: SampleIdentity,
    volume: i32,
    color: Option<String>,
    strike: Option<DrumStrike>,
}

/// What Copy or Cut took from one difficulty, for a paste in another one of the same song.
#[derive(Debug, Clone)]
pub struct CopiedHits(Clipboard<ClipboardHit>);

impl CopiedHits {
    /// The lane of each copied hit.
    pub fn lanes(&self) -> impl Iterator<Item = &SampleIdentity> {
        self.0.items().map(|hit| &hit.lane)
    }

    /// The lanes with a hit whose drum strength was recorded.
    pub fn struck_lanes(&self) -> impl Iterator<Item = &SampleIdentity> {
        self.0.items().filter(|hit| hit.strike.is_some()).map(|hit| &hit.lane)
    }
}

/// Where a paste puts the copied hits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PasteAt {
    /// The first hit at this time in ms, the others at their distance from it. A moment within 5 ms
    /// takes the hit.
    Playhead(f64),
    /// Each hit at the exact song time it was copied from, for another difficulty of the song.
    SongTimes,
}

impl Composer {
    /// Copies the selected hits. Returns `false` when none is selected, which keeps the clipboard.
    pub fn copy(&mut self) -> bool {
        let items: Vec<_> = self
            .selected_keys_in_order()
            .into_iter()
            .map(|k| {
                let m = &self.hitsounds().moments()[k.moment];
                let (volume, color, strike) = (m.hit_volume(&k.lane), m.hit_color(&k.lane).map(str::to_owned), m.strike(&k.lane).cloned());
                (m.time(), ClipboardHit { time: m.time(), lane: k.lane, volume, color, strike })
            })
            .collect();
        let copied = !items.is_empty();
        self.clipboard.copy(items);
        copied
    }

    /// The clipboard, for the difficulty that opens next. `None` when it is empty.
    pub fn copied_hits(&self) -> Option<CopiedHits> {
        (!self.clipboard.is_empty()).then(|| CopiedHits(self.clipboard.clone()))
    }

    /// Puts the clipboard of another difficulty in place of this one's.
    pub fn set_copied_hits(&mut self, copied: CopiedHits) {
        self.clipboard = copied.0;
    }

    /// Pastes the clipboard at `at` ms. A hit whose lane already has a hit at its moment is kept
    /// as it is and counted as skipped; the selection holds only the hits this paste placed.
    pub fn paste(&mut self, at: f64) -> PasteReport {
        self.paste_copied(PasteAt::Playhead(at), |_| true)
    }

    /// [`Self::paste`] of the hits on the lanes that `may_paste` allows; the others are left out and
    /// not counted. [`PasteAt::SongTimes`] also takes nothing from the hits that are there: Default
    /// hitsounding swaps none of them, and each pasted hit keeps its own volume.
    pub fn paste_copied(&mut self, at: PasteAt, may_paste: impl Fn(&SampleIdentity) -> bool) -> PasteReport {
        let clipboard: Vec<(SongTime, ClipboardHit)> = match at {
            PasteAt::Playhead(at) => self.clipboard.paste_at(SongTime::from_ms(at)),
            PasteAt::SongTimes => self.clipboard.items().map(|hit| (hit.time, hit.clone())).collect(),
        };
        let clipboard: Vec<_> = clipboard.into_iter().filter(|(_, hit)| may_paste(&hit.lane)).collect();
        if clipboard.is_empty() {
            return PasteReport::default();
        }
        let exact = at == PasteAt::SongTimes;
        let default_mode = self.default_hitsound_mode;
        let mut added: Vec<HitKey> = Vec::new();
        let mut skipped = 0;
        self.move_stroke = None;
        // Without a new hit the edit is rolled back, so Redo stays. An open drag is not rolled back with it.
        let joins = self.history.is_transaction_open();
        let _ = self.history.apply("Paste hits", true, |h| {
            let mut items: Vec<(MomentId, SampleIdentity, i32, Option<String>)> = Vec::new();
            let mut strikes = Vec::new();
            // Loose hits may be out of order. Index once for an entire difficulty of copied notes.
            let mut by_time = HashMap::<u64, Vec<MomentId>>::new();
            if exact {
                for (i, moment) in h.moments().iter().enumerate() {
                    by_time.entry(time_key(moment.time())).or_default().push(MomentId(i));
                }
            }
            let mut pending = HashSet::new();
            for (time, ClipboardHit { lane, volume, color, mut strike, .. }) in clipboard {
                let taken = |id: MomentId| already_there(h, id, &lane, default_mode) || pending.contains(&(id, lane.clone()));
                // Decide the skip before placing: in default mode the smart-swap would otherwise
                // rewrite the existing hit's color and volume.
                let mut at_time = by_time.get(&time_key(time)).into_iter().flatten().copied();
                let there = if exact { at_time.clone().any(taken) } else { nearest_moment(h, time.ms(), 5.0).is_some_and(taken) };
                if there {
                    skipped += 1;
                    continue;
                }
                let moment = if exact {
                    // The row belongs to the drum map of the other difficulty.
                    strike = strike.map(|strike| DrumStrike { row_id: None, ..strike });
                    let on_object = at_time.clone().find(|&id| h.moment(id).place() != Place::NoObject);
                    let found = on_object.or_else(|| at_time.next());
                    found.unwrap_or_else(|| {
                        let moment = h.add_moment(time, volume);
                        by_time.insert(time_key(time), vec![moment]);
                        moment
                    })
                } else {
                    destination_at(h, time.ms(), volume, 5.0)
                };
                pending.insert((moment, lane.clone()));
                items.push((moment, lane, volume, color));
                strikes.push(strike);
            }
            let placed = default_mode::put_back_recorded(h, &items, default_mode && !exact, strikes);
            added = items.iter().zip(placed).filter_map(|((moment, ..), lane)| Some(HitKey { moment: moment.0, lane: lane? })).collect();
            // Count only hits that exist after the paste, so the report and the selection match.
            added.retain(|key| h.moment(MomentId(key.moment)).has_hit(&key.lane));
            if added.is_empty() && !joins { Err(()) } else { Ok(()) }
        });
        self.add_edit_lanes(added.iter().map(|key| key.lane.clone()).collect());
        let report = PasteReport { added: added.len(), skipped };
        self.selected.replace(added);
        self.prune_selection();
        report
    }

    /// Gives each lane of `placed` that has no row yet a row, and remembers that the edit added
    /// it, so undo can take the row away again.
    pub(crate) fn add_edit_lanes(&mut self, placed: Vec<SampleIdentity>) {
        for lane in placed {
            if !self.lanes.contains(&lane) {
                self.lanes.push(lane.clone());
                if !self.edit_lanes.contains(&lane) {
                    self.edit_lanes.push(lane);
                }
            }
        }
    }

    /// After undo or redo: a lane an edit added keeps its row only while it has hits (undo leaves
    /// no empty row behind; redo shows the row again).
    pub(crate) fn sync_edit_lanes(&mut self) {
        if self.edit_lanes.is_empty() {
            return;
        }
        let moments = self.history.document().moments();
        let used = |lane: &SampleIdentity| moments.iter().any(|m| m.has_hit(lane));
        let (edit_lanes, lanes) = (&self.edit_lanes, &mut self.lanes);
        lanes.retain(|lane| !edit_lanes.contains(lane) || used(lane));
        for lane in edit_lanes {
            if used(lane) && !lanes.contains(lane) {
                lanes.push(lane.clone());
            }
        }
    }
}
