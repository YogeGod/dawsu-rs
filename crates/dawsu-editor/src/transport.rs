//! Bookmarks as plain times and how the view follows the playhead, with no playback
//! (Responsibility 5). Starting, stopping and seeking audio belong to `dawsu-application`.

use dawsu_foundation::SongTime;

/// One bookmark: a time and an optional label.
#[derive(Debug, Clone, PartialEq)]
pub struct Bookmark {
    pub time: SongTime,
    pub label: Option<String>,
}

/// Bookmarks sorted by time, at most one per time.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BookmarkList {
    items: Vec<Bookmark>,
}

/// How close (in ms) a time must be to a bookmark to count as "at" it.
pub const BOOKMARK_TOLERANCE_MS: f64 = 1.0;

impl BookmarkList {
    pub fn new(times: impl IntoIterator<Item = SongTime>) -> BookmarkList {
        let mut list = BookmarkList::default();
        for t in times {
            list.add(t, None);
        }
        list
    }

    pub fn items(&self) -> &[Bookmark] {
        &self.items
    }

    /// Adds a bookmark at `time`, or relabels the one already there. Returns false when nothing changed.
    pub fn add(&mut self, time: SongTime, label: Option<String>) -> bool {
        if let Some(existing) = self.items.iter_mut().find(|b| (b.time.ms() - time.ms()).abs() < BOOKMARK_TOLERANCE_MS) {
            if label.is_some() && existing.label != label {
                existing.label = label;
                return true;
            }
            return false;
        }
        let at = self.items.partition_point(|b| b.time.ms() < time.ms());
        self.items.insert(at, Bookmark { time, label });
        true
    }

    /// Removes the bookmark at `time`. Returns false when there is none.
    pub fn remove_at(&mut self, time: SongTime) -> bool {
        let before = self.items.len();
        self.items.retain(|b| (b.time.ms() - time.ms()).abs() >= BOOKMARK_TOLERANCE_MS);
        self.items.len() != before
    }

    /// The last bookmark before `time`.
    pub fn previous(&self, time: SongTime) -> Option<SongTime> {
        self.items.iter().rev().find(|b| b.time.ms() < time.ms() - BOOKMARK_TOLERANCE_MS).map(|b| b.time)
    }

    /// The first bookmark after `time`.
    pub fn next(&self, time: SongTime) -> Option<SongTime> {
        self.items.iter().find(|b| b.time.ms() > time.ms() + BOOKMARK_TOLERANCE_MS).map(|b| b.time)
    }
}

/// How active playhead following scrolls the timeline viewport (`FIX-04`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FollowStyle {
    /// Pages the viewport (`playhead_ms - width_ms * 0.1`) once the playhead passes 90% width
    /// or lies left of `scroll_ms`.
    #[default]
    PageScroll,
    /// Keeps the playhead centered horizontally (`playhead_ms - width_ms * 0.5`) during playback.
    StationaryCursor,
}

/// 3-state playhead follow FSM (`FIX-04`).
///
/// - `Off`: Follow is disabled and never writes `scroll_ms`.
/// - `Active(style)`: Scrolls the viewport according to `style` during playback.
/// - `Suspended`: Temporarily paused after timeline click/drag/pan during playback; shows an
///   amber indicator on the Follow button, resumes on stop or when clicking Follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FollowMode {
    #[default]
    Off,
    Active(FollowStyle),
    Suspended,
}

impl FollowMode {
    pub fn is_off(self) -> bool {
        matches!(self, FollowMode::Off)
    }

    pub fn is_active(self) -> bool {
        matches!(self, FollowMode::Active(_))
    }

    pub fn is_suspended(self) -> bool {
        matches!(self, FollowMode::Suspended)
    }

    /// Reconciles the FSM with the persisted `follow` preference and current `style`.
    pub fn sync(self, follow_enabled: bool, style: FollowStyle) -> Self {
        if !follow_enabled {
            return FollowMode::Off;
        }
        match self {
            FollowMode::Off | FollowMode::Active(_) => FollowMode::Active(style),
            FollowMode::Suspended => FollowMode::Suspended,
        }
    }

    /// Updates the FSM for current playback state (`!playing` resumes `Suspended -> Active(style)`).
    pub fn on_playback_state(self, playing: bool, style: FollowStyle) -> Self {
        match (self, playing) {
            (FollowMode::Suspended, false) => FollowMode::Active(style),
            _ => self,
        }
    }

    /// Suspends `Active(_)` into `Suspended` when the user clicks, drags, or pans the timeline
    /// during active playback.
    pub fn on_timeline_interaction(self, playing: bool) -> Self {
        match (self, playing) {
            (FollowMode::Active(_), true) => FollowMode::Suspended,
            _ => self,
        }
    }

    /// Handles clicking the toolbar Follow button, returning `(next_mode, next_follow_pref)`.
    pub fn on_toggle_button(self, style: FollowStyle) -> (Self, bool) {
        match self {
            FollowMode::Off | FollowMode::Suspended => (FollowMode::Active(style), true),
            FollowMode::Active(_) => (FollowMode::Off, false),
        }
    }

    /// Computes the next `scroll_ms` (`start_ms`) for playback following, or `None` when the
    /// viewport must stay untouched (`Off` never writes `scroll_ms`).
    pub fn scroll_ms(self, playing: bool, current_scroll_ms: f64, width_ms: f64, playhead_ms: f64) -> Option<f64> {
        if !playing || width_ms <= 0.0 || !width_ms.is_finite() || !playhead_ms.is_finite() {
            return None;
        }
        match self {
            FollowMode::Off | FollowMode::Suspended => None,
            FollowMode::Active(FollowStyle::StationaryCursor) => Some(playhead_ms - width_ms * 0.5),
            FollowMode::Active(FollowStyle::PageScroll) => {
                if playhead_ms > current_scroll_ms + width_ms * 0.9 || playhead_ms < current_scroll_ms {
                    Some(playhead_ms - width_ms * 0.1)
                } else {
                    None
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-editor/unit/transport.rs"]
mod tests;
