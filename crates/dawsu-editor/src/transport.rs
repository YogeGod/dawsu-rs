//! Locators, the cycle switch and bookmarks as plain times, with no playback (Responsibility 5).
//! Starting, stopping and seeking audio belong to `dawsu-application`.

use dawsu_foundation::SongTime;

/// The left and right locators and the cycle switch.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Locators {
    pub left: Option<SongTime>,
    pub right: Option<SongTime>,
    pub cycle_on: bool,
}

impl Locators {
    pub fn set_left(&mut self, at: SongTime) {
        self.left = Some(at);
    }

    pub fn set_right(&mut self, at: SongTime) {
        self.right = Some(at);
    }

    pub fn toggle_cycle(&mut self) {
        self.cycle_on = !self.cycle_on;
    }

    /// Locators to a range (the selected hits, or the Range tool's range): left at its start, right at its end.
    pub fn to_range(&mut self, from: SongTime, to: SongTime) {
        let (a, b) = if to.ms() < from.ms() {
            (to, from)
        } else {
            (from, to)
        };
        self.left = Some(a);
        self.right = Some(b);
    }

    /// "Play locator range": locators to the range and cycle on. Returns where playback starts (L).
    pub fn loop_range(&mut self, from: SongTime, to: SongTime) -> SongTime {
        self.to_range(from, to);
        self.cycle_on = true;
        self.left.expect("just set")
    }

    /// True when the right locator lies before the left one; the old arrange view draws this as a
    /// different band. What playback does then is decided by `dawsu-application`, not here.
    pub fn is_reversed(&self) -> bool {
        matches!((self.left, self.right), (Some(l), Some(r)) if r.ms() < l.ms())
    }
}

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
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|b| (b.time.ms() - time.ms()).abs() < BOOKMARK_TOLERANCE_MS)
        {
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
        self.items
            .retain(|b| (b.time.ms() - time.ms()).abs() >= BOOKMARK_TOLERANCE_MS);
        self.items.len() != before
    }

    /// The last bookmark before `time`.
    pub fn previous(&self, time: SongTime) -> Option<SongTime> {
        self.items
            .iter()
            .rev()
            .find(|b| b.time.ms() < time.ms() - BOOKMARK_TOLERANCE_MS)
            .map(|b| b.time)
    }

    /// The first bookmark after `time`.
    pub fn next(&self, time: SongTime) -> Option<SongTime> {
        self.items
            .iter()
            .find(|b| b.time.ms() > time.ms() + BOOKMARK_TOLERANCE_MS)
            .map(|b| b.time)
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
    pub fn scroll_ms(
        self,
        playing: bool,
        current_scroll_ms: f64,
        width_ms: f64,
        playhead_ms: f64,
    ) -> Option<f64> {
        if !playing || width_ms <= 0.0 || !width_ms.is_finite() || !playhead_ms.is_finite() {
            return None;
        }
        match self {
            FollowMode::Off | FollowMode::Suspended => None,
            FollowMode::Active(FollowStyle::StationaryCursor) => {
                Some(playhead_ms - width_ms * 0.5)
            }
            FollowMode::Active(FollowStyle::PageScroll) => {
                if playhead_ms > current_scroll_ms + width_ms * 0.9
                    || playhead_ms < current_scroll_ms
                {
                    Some(playhead_ms - width_ms * 0.1)
                } else {
                    None
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follow_mode_fsm_transitions_and_scroll_invariants() {
        let page = FollowStyle::PageScroll;
        let stationary = FollowStyle::StationaryCursor;

        // 1. Off never writes scroll_ms, playing or stopped, inside or outside the viewport.
        assert_eq!(FollowMode::Off.scroll_ms(true, 0.0, 1000.0, 950.0), None);
        assert_eq!(FollowMode::Off.scroll_ms(true, 0.0, 1000.0, 1500.0), None);
        assert_eq!(FollowMode::Off.scroll_ms(true, 500.0, 1000.0, 100.0), None);
        assert_eq!(FollowMode::Off.scroll_ms(false, 0.0, 1000.0, 1500.0), None);
        assert_eq!(FollowMode::Off.on_timeline_interaction(true), FollowMode::Off);

        // 2. Enabling follow enters Active(PageScroll); PageScroll pages at >90% or <start_ms while playing.
        let mode = FollowMode::Off.sync(true, page);
        assert_eq!(mode, FollowMode::Active(page));
        assert_eq!(mode.scroll_ms(true, 0.0, 1000.0, 890.0), None);
        assert_eq!(mode.scroll_ms(true, 0.0, 1000.0, 910.0), Some(810.0));
        assert_eq!(mode.scroll_ms(true, 500.0, 1000.0, 400.0), Some(300.0));
        assert_eq!(mode.scroll_ms(false, 0.0, 1000.0, 950.0), None);

        // 3. Switching style updates Active(PageScroll) -> Active(StationaryCursor).
        let mode = mode.sync(true, stationary);
        assert_eq!(mode, FollowMode::Active(stationary));
        assert_eq!(mode.scroll_ms(true, 0.0, 1000.0, 1200.0), Some(700.0));
        assert_eq!(mode.scroll_ms(false, 0.0, 1000.0, 1200.0), None);

        // 4. Timeline interaction while stopped keeps Active; during playback suspends to Suspended.
        assert_eq!(mode.on_timeline_interaction(false), FollowMode::Active(stationary));
        let suspended = mode.on_timeline_interaction(true);
        assert_eq!(suspended, FollowMode::Suspended);
        assert!(suspended.is_suspended());
        assert_eq!(suspended.scroll_ms(true, 0.0, 1000.0, 2500.0), None);
        assert_eq!(suspended.sync(true, stationary), FollowMode::Suspended);

        // 5. Clicking Follow while Suspended re-engages Active(style); clicking while Active turns Off.
        let (reengaged, pref_on) = suspended.on_toggle_button(page);
        assert_eq!((reengaged, pref_on), (FollowMode::Active(page), true));
        let (turned_off, pref_off) = reengaged.on_toggle_button(page);
        assert_eq!((turned_off, pref_off), (FollowMode::Off, false));

        // 6. Stopping playback automatically resumes Suspended -> Active(style).
        assert_eq!(
            FollowMode::Suspended.on_playback_state(true, page),
            FollowMode::Suspended
        );
        assert_eq!(
            FollowMode::Suspended.on_playback_state(false, page),
            FollowMode::Active(page)
        );
        // Turning follow off in menu clears Suspended -> Off.
        assert_eq!(FollowMode::Suspended.sync(false, page), FollowMode::Off);
    }
}
