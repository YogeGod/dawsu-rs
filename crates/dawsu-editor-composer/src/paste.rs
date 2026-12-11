//! Copy and paste of hits.

use crate::{Composer, HitKey, default_mode, destination_at};
use dawsu_foundation::{SampleIdentity, SongTime};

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
                let before: Vec<SampleIdentity> = h.moment(moment).hits().cloned().collect();
                let vol = if default_mode { default_mode::insert_volume_for(h, Some(moment), v) } else { v };
                if let Some(placed) = default_mode::place_hit(h, moment, lane, vol, color.as_deref(), default_mode) {
                    let key = HitKey { moment: moment.0, lane: placed };
                    if before.contains(&key.lane) || added.contains(&key) {
                        skipped += 1;
                    } else {
                        added.push(key);
                    }
                }
            }
        });
        for key in &added {
            if !self.lanes.contains(&key.lane) {
                self.lanes.push(key.lane.clone());
            }
        }
        let report = PasteReport { added: added.len(), skipped };
        self.selected.replace(added);
        self.prune_selection();
        report
    }
}
