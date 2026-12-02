//! View-only undoable color operations for [`Composer`] (`set_lanes_color`,
//! `set_selected_hit_colors`).
//!
//! Color edits push onto `EditHistory<Hitsounds>` with `affects_save = false` so
//! `Ctrl+Z` / `Ctrl+Y` undo and redo track and event colors cleanly without marking
//! the `.osu` beatmap dirty.

use crate::Composer;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Hitsounds, MomentId};
use std::convert::Infallible;

impl Composer {
    /// Applies a view-metadata edit onto `EditHistory` with `affects_save = false`.
    pub fn apply_view(&mut self, label: &str, edit: impl FnOnce(&mut Hitsounds)) {
        self.move_stroke = None;
        let _ = self.history.apply(label, false, |h| {
            edit(h);
            Ok::<_, Infallible>(())
        });
    }

    /// Sets or clears custom colors for one or more lanes as a single undoable step
    /// (`affects_save = false`). Returns `true` if at least one lane color changed.
    pub fn set_lanes_color(&mut self, lanes: &[SampleIdentity], color: Option<&str>) -> bool {
        if lanes.is_empty() {
            return false;
        }
        let normalized = match color {
            Some(raw) => match dawsu_hitsounding::colors::normalize_hex_color(raw) {
                Some(hex) => Some(hex),
                None => return false,
            },
            None => None,
        };
        let would_change = {
            let h = self.hitsounds();
            lanes
                .iter()
                .any(|lane| h.lane_color(lane) != normalized.as_deref())
        };
        if !would_change {
            return false;
        }
        let label = if normalized.is_some() {
            "Set track color"
        } else {
            "Reset track color"
        };
        self.apply_view(label, |h| {
            for lane in lanes {
                h.set_lane_color(lane, normalized.as_deref());
            }
        });
        true
    }

    /// Sets or clears explicit event-color overrides for all currently selected hits as one
    /// undoable step (`affects_save = false`). Returns `true` if at least one hit changed.
    pub fn set_selected_hit_colors(&mut self, color: Option<&str>) -> bool {
        let normalized = match color {
            Some(raw) => match dawsu_hitsounding::colors::normalize_hex_color(raw) {
                Some(hex) => Some(hex),
                None => return false,
            },
            None => None,
        };
        let keys = self.selected_keys_in_order();
        if keys.is_empty() {
            return false;
        }
        let targets: Vec<_> = {
            let h = self.hitsounds();
            keys.into_iter()
                .filter(|k| {
                    h.moments().get(k.moment).is_some_and(|m| {
                        m.has_hit(&k.lane) && m.hit_color(&k.lane) != normalized.as_deref()
                    })
                })
                .collect()
        };
        if targets.is_empty() {
            return false;
        }
        let label = if normalized.is_some() {
            "Color selected events"
        } else {
            "Reset event color"
        };
        self.apply_view(label, |h| {
            for k in &targets {
                h.set_hit_color(MomentId(k.moment), &k.lane, normalized.as_deref());
            }
        });
        true
    }
}
