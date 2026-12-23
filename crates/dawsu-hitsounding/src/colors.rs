//! Lane (track) and per-hit (event) color helpers for [`Hitsounds`] and [`Moment`].
//!
//! Colors are stored as normalized lowercase `#rrggbb` hex strings, kept inside the
//! undoable `Hitsounds` model (`lane_colors` keyed by `visibility_key`; `hit_colors`
//! per-moment with invariant `hit_colors ⊆ hits`) without affecting `.osu` compile or
//! `Moment::is_changed()`.

use crate::drums::{DrumKind, DrumRow};
use crate::model::{Hitsounds, Moment, MomentId};
use dawsu_foundation::SampleIdentity;

/// The standard drum row colors, one hue family per instrument (docs/DESIGN.md "Drum kit
/// colors"). Each is at least 3:1 against every built-in scheme's lane background.
pub const DRUM_KIND_COLORS: [(DrumKind, &str); 17] = [
    (DrumKind::Kick, "#ff5a52"),
    (DrumKind::Snare, "#ff9f43"),
    (DrumKind::Clap, "#ffcc4d"),
    (DrumKind::Rim, "#d9a92e"),
    (DrumKind::HighTom, "#9be37a"),
    (DrumKind::MidTom, "#5cc46a"),
    (DrumKind::FloorTom, "#3d9a52"),
    (DrumKind::ClosedHat, "#3cc4d8"),
    (DrumKind::OpenHat, "#8fe8f2"),
    (DrumKind::PedalHat, "#2a9fb3"),
    (DrumKind::Ride, "#5b8cff"),
    (DrumKind::Crash, "#a67cff"),
    (DrumKind::China, "#e05fd0"),
    (DrumKind::Splash, "#f08ae6"),
    (DrumKind::Perc, "#7fa8a3"),
    (DrumKind::Fx, "#ff7aa8"),
    (DrumKind::Other, "#9e9e9e"),
];

/// The standard color of a drum row of `kind` ([`DRUM_KIND_COLORS`]).
pub fn drum_kind_color(kind: DrumKind) -> &'static str {
    DRUM_KIND_COLORS.iter().find(|(k, _)| *k == kind).map_or("#9e9e9e", |(_, hex)| hex)
}

impl DrumRow {
    /// The color the row shows: its own color, else its kind's standard color.
    pub fn shown_color(&self) -> &str {
        self.color.as_deref().unwrap_or_else(|| drum_kind_color(self.kind))
    }
}

/// Validates and normalizes a `#rrggbb` hex color string to lowercase `#rrggbb`.
pub fn normalize_hex_color(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.len() != 7 || !s.starts_with('#') || !s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    Some(s.to_ascii_lowercase())
}

/// Parses a `#rrggbb` hex color string into `[r, g, b]`.
pub fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let norm = normalize_hex_color(hex)?;
    let r = u8::from_str_radix(&norm[1..3], 16).ok()?;
    let g = u8::from_str_radix(&norm[3..5], 16).ok()?;
    let b = u8::from_str_radix(&norm[5..7], 16).ok()?;
    Some([r, g, b])
}

impl Moment {
    /// Explicit per-hit color override (`#rrggbb`), if set on `lane` at this moment.
    pub fn hit_color(&self, lane: &SampleIdentity) -> Option<&str> {
        self.hit_colors.get(lane).map(String::as_str)
    }

    /// Iterates `(lane, #rrggbb)` for every hit at this moment that has an explicit color override.
    pub fn hit_colors(&self) -> impl Iterator<Item = (&SampleIdentity, &str)> {
        self.hit_colors.iter().map(|(k, v)| (k, v.as_str()))
    }

    pub(crate) fn set_hit_color_normalized(&mut self, lane: &SampleIdentity, color: Option<String>) -> bool {
        match color {
            Some(hex) if self.has_hit(lane) => {
                if self.hit_colors.get(lane).map(String::as_str) == Some(hex.as_str()) {
                    return false;
                }
                self.hit_colors.insert(lane.clone(), hex);
                true
            }
            Some(_) => false,
            None => self.hit_colors.remove(lane).is_some(),
        }
    }

    pub(crate) fn retain_hit_colors(&mut self) {
        if self.strikes.keys().any(|lane| !self.has_hit(lane)) {
            let data = std::sync::Arc::make_mut(&mut self.0);
            data.strikes.retain(|lane, _| data.hits.contains(lane));
        }
        if !self.hit_colors.is_empty() {
            let hits = &self.0.hits;
            if self.0.hit_colors.keys().any(|k| !hits.contains(k)) {
                let data = std::sync::Arc::make_mut(&mut self.0);
                data.hit_colors.retain(|k, _| data.hits.contains(k));
            }
        }
    }
}

impl Hitsounds {
    /// Explicit track/lane color (`#rrggbb`), resolved through `visibility_key`.
    pub fn lane_color(&self, lane: &SampleIdentity) -> Option<&str> {
        if self.lane_colors.is_empty() {
            return None;
        }
        self.lane_colors.get(&self.visibility_key(lane)).map(String::as_str)
    }

    /// Iterates every canonical `(visibility_key, #rrggbb)` track color currently stored.
    pub fn lane_colors(&self) -> impl Iterator<Item = (&SampleIdentity, &str)> {
        self.lane_colors.iter().map(|(k, v)| (k, v.as_str()))
    }

    /// Sets or clears a lane's custom color. Returns `true` when the stored value changed.
    /// Invalid hex strings are ignored (returns `false`).
    pub fn set_lane_color(&mut self, lane: &SampleIdentity, color: Option<&str>) -> bool {
        let key = self.visibility_key(lane);
        match color {
            Some(raw) => {
                let Some(hex) = normalize_hex_color(raw) else {
                    return false;
                };
                if self.lane_colors.get(&key).map(String::as_str) == Some(hex.as_str()) {
                    return false;
                }
                self.lane_colors.insert(key, hex);
                true
            }
            None => self.lane_colors.remove(&key).is_some(),
        }
    }

    /// Restores persisted lane colors on document open, silently skipping malformed hex values.
    pub fn restore_lane_colors(&mut self, colors: impl IntoIterator<Item = (SampleIdentity, String)>) {
        self.lane_colors.clear();
        for (lane, raw) in colors {
            if let Some(hex) = normalize_hex_color(&raw) {
                let key = self.visibility_key(&lane);
                self.lane_colors.insert(key, hex);
            }
        }
    }

    /// Returns the explicit per-hit color override (`#rrggbb`) at `(moment, lane)`, if any.
    pub fn hit_color(&self, moment: MomentId, lane: &SampleIdentity) -> Option<&str> {
        self.moments.get(moment.0)?.hit_color(lane)
    }

    /// Sets or clears an explicit per-hit color override on `(moment, lane)`.
    /// Returns `true` when the stored value changed; ignores missing hits or invalid hex strings.
    pub fn set_hit_color(&mut self, moment: MomentId, lane: &SampleIdentity, color: Option<&str>) -> bool {
        let Some(m) = self.moments.get_mut(moment.0) else {
            return false;
        };
        let normalized = match color {
            Some(raw) => match normalize_hex_color(raw) {
                Some(hex) => Some(hex),
                None => return false,
            },
            None => None,
        };
        m.set_hit_color_normalized(lane, normalized)
    }

    /// Adds a hit with stored volume and optional explicit color override.
    /// An existing hit at `(moment, lane)` keeps its volume and color untouched.
    pub fn add_hit_with_volume_and_color(&mut self, moment: MomentId, lane: SampleIdentity, volume: i32, color: Option<&str>) {
        if !self.moments[moment.0].has_hit(&lane) {
            self.add_hit_with_volume(moment, lane.clone(), volume);
            if let Some(hex) = color {
                self.set_hit_color(moment, &lane, Some(hex));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Hitsounds;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, SongTime, Sound};
    use std::collections::{BTreeMap, BTreeSet};

    fn std_lane(sound: Hitsound) -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
    }

    fn empty_hs() -> Hitsounds {
        Hitsounds {
            lanes: Vec::new(),
            moments: Vec::new(),
            bodies: Vec::new(),
            folder_files: Vec::new(),
            lane_slots: BTreeMap::new(),
            hidden_lanes: BTreeSet::new(),
            placements: Vec::new(),
            lane_colors: BTreeMap::new(),
            object_xs: Default::default(),
        }
    }

    #[test]
    fn hex_validation_and_rgb_parsing_reject_malformed_values() {
        assert_eq!(normalize_hex_color(" #5AC8FA "), Some("#5ac8fa".into()));
        assert_eq!(parse_hex_rgb("#5AC8FA"), Some([0x5a, 0xc8, 0xfa]));
        assert_eq!(normalize_hex_color("#fff"), None);
        assert_eq!(normalize_hex_color("5ac8fa"), None);
        assert_eq!(normalize_hex_color("#5ac8fg"), None);
        assert_eq!(normalize_hex_color(""), None);
    }

    #[test]
    fn hit_color_does_not_mark_moment_changed_and_respects_subset_invariant() {
        let mut hs = empty_hs();
        let clap = std_lane(Hitsound::Clap);
        let whistle = std_lane(Hitsound::Whistle);
        let m0 = hs.add_moment(SongTime::from_ms(1000.0), 80);
        hs.restore_moment_hits(m0, 80, [(clap.clone(), 80)]);
        assert!(!hs.moment(m0).is_changed());

        assert!(hs.set_hit_color(m0, &clap, Some("#E04545")));
        assert_eq!(hs.hit_color(m0, &clap), Some("#e04545"));
        assert!(!hs.moment(m0).is_changed(), "color override must not dirty .osu moment baseline");
        assert!(!hs.set_hit_color(m0, &whistle, Some("#e04545")), "cannot color non-existent hit");

        // replace_lane migrates color; remove_hit drops it; reset_moment prunes non-baseline hits.
        hs.replace_lane(&clap, whistle.clone());
        assert_eq!(hs.hit_color(m0, &clap), None);
        assert_eq!(hs.hit_color(m0, &whistle), Some("#e04545"));

        hs.remove_hit(m0, &whistle);
        assert_eq!(hs.hit_color(m0, &whistle), None);

        hs.add_hit(m0, whistle.clone());
        hs.set_hit_color(m0, &whistle, Some("#38c2b4"));
        hs.reset_moment(m0);
        assert_eq!(hs.hit_color(m0, &whistle), None);
    }

    #[test]
    fn lane_color_uses_canonical_case_insensitive_file_key() {
        let mut hs = empty_hs();
        let upper = SampleIdentity::File("Samples\\Kick_Hard.WAV".into());
        let lower = SampleIdentity::File("samples/kick_hard.wav".into());
        assert!(hs.set_lane_color(&upper, Some("#38C2B4")));
        assert_eq!(hs.lane_color(&lower), Some("#38c2b4"));
        assert!(!hs.set_lane_color(&lower, Some("#38c2b4")), "idempotent set returns false");
        assert!(hs.set_lane_color(&lower, None));
        assert_eq!(hs.lane_color(&upper), None);
    }
}
