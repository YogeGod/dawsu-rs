//! Copy and paste of hits.

use crate::{Composer, HitKey, default_mode, destination_at};
use dawsu_foundation::{SampleIdentity, SongTime, Sound};

/// What a paste did: the hits it placed, and the hits it skipped because their lane already had a
/// hit at that moment (the existing hit keeps its volume and color).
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
                (m.time(), (k.lane.clone(), m.hit_volume(&k.lane), m.hit_color(&k.lane).map(str::to_owned)))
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
        self.apply("Paste hits", |h| {
            for (time, (lane, v, color)) in clipboard {
                let moment = destination_at(h, time.ms(), v, 5.0);
                // Decide the skip before placing: in default mode the smart-swap would otherwise
                // rewrite the existing hit's color and volume.
                let target = match lane {
                    SampleIdentity::Standard { set, sound: Sound::Hit(role), .. } if default_mode && default_mode::is_default_skin_lane(h, &lane) => {
                        default_mode::canonical_default_lane(set, role)
                    }
                    _ => lane.clone(),
                };
                if h.moment(moment).has_hit(&target) {
                    skipped += 1;
                    continue;
                }
                let vol = if default_mode { default_mode::insert_volume_for(h, Some(moment), v) } else { v };
                if let Some(placed) = default_mode::place_hit(h, moment, lane, vol, color.as_deref(), default_mode) {
                    added.push(HitKey { moment: moment.0, lane: placed });
                }
            }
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
