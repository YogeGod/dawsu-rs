//! Logical sample slots and replacement of their backing lanes.
use super::{Hitsounds, SampleIdentity};

impl Hitsounds {
    /// Bindings from a sample's backing lane to its original logical slot.
    pub fn lane_slots(&self) -> impl Iterator<Item = (&SampleIdentity, &SampleIdentity)> {
        self.lane_slots.iter()
    }

    pub fn bind_lane_slot(&mut self, source: SampleIdentity, slot: SampleIdentity) {
        if source != slot && self.lane(&source).is_some() {
            self.ensure_lane(&slot);
            self.lane_slots.insert(source, slot);
        }
    }

    /// Puts these bindings in place of all there are.
    pub fn restore_lane_slots(&mut self, slots: impl IntoIterator<Item = (SampleIdentity, SampleIdentity)>) {
        self.lane_slots.clear();
        for (source, slot) in slots {
            self.bind_lane_slot(source, slot);
        }
    }

    /// Moves every editable hit without changing its position or gain.
    pub fn replace_lane(&mut self, source: &SampleIdentity, replacement: SampleIdentity) {
        if source == &replacement {
            return;
        }
        let slot = self.lane_slots.remove(source).unwrap_or_else(|| source.clone());
        self.bind_lane_slot(replacement.clone(), slot);
        for moment in &mut self.moments {
            if !moment.has_hit(source) {
                continue;
            }
            if moment.hits.remove(source) {
                let gain = moment.hit_volumes.remove(source).unwrap_or(moment.volume);
                let color = moment.hit_colors.remove(source);
                let strike = moment.strikes.remove(source);
                if moment.hits.insert(replacement.clone()) {
                    moment.set_hit_volume(&replacement, gain);
                    if let Some(strike) = strike {
                        moment.strikes.insert(replacement.clone(), strike);
                    }
                    if let Some(hex) = color {
                        moment.hit_colors.insert(replacement.clone(), hex);
                    }
                }
            }
        }
    }
}
