use crate::{Composer, HitKey, default_mode, destination_at};
use dawsu_foundation::{CustomIndex, SampleIdentity, SongTime, Sound};
use dawsu_hitsounding::{Hitsounds, MomentId};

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

/// What a paste did: the hits it placed, and the hits it skipped because their lane already had a
/// hit at that moment, from before or from this paste (that hit keeps its volume and color).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PasteReport {
    pub added: usize,
    pub skipped: usize,
}

impl Composer {
    pub fn copy(&mut self) {
        let items: Vec<_> = self
            .selected_keys_in_order()
            .into_iter()
            .map(|k| {
                let m = &self.hitsounds().moments()[k.moment];
                (m.time(), (k.lane.clone(), m.hit_volume(&k.lane), m.hit_color(&k.lane).map(str::to_owned), m.strike(&k.lane).cloned()))
            })
            .collect();
        self.clipboard.copy(items);
    }

    /// Pastes the clipboard at `at` ms. A hit whose lane already has a hit at its moment is kept
    /// as it is and counted as skipped; the selection holds only the hits this paste placed.
    pub fn paste(&mut self, at: f64) -> PasteReport {
        if self.clipboard.is_empty() {
            return PasteReport::default();
        }
        let default_mode = self.default_hitsound_mode;
        let clipboard = self.clipboard.paste_at(SongTime::from_ms(at));
        let mut added: Vec<HitKey> = Vec::new();
        let mut skipped = 0;
        self.move_stroke = None;
        // Without a new hit the edit is rolled back, so Redo stays. An open drag is not rolled back with it.
        let joins = self.history.is_transaction_open();
        let _ = self.history.apply("Paste hits", true, |h| {
            let mut items: Vec<(MomentId, SampleIdentity, i32, Option<String>)> = Vec::new();
            let mut strikes = Vec::new();
            for (time, (lane, v, color, strike)) in clipboard {
                let moment = destination_at(h, time.ms(), v, 5.0);
                // Decide the skip before placing: in default mode the smart-swap would otherwise
                // rewrite the existing hit's color and volume.
                if already_there(h, moment, &lane, default_mode) || items.iter().any(|(id, placed, ..)| *id == moment && *placed == lane) {
                    skipped += 1;
                    continue;
                }
                items.push((moment, lane, v, color));
                strikes.push(strike);
            }
            let placed = default_mode::put_back_recorded(h, &items, default_mode, strikes);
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
