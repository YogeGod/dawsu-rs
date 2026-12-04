//! Playhead `FollowMode` UI controller and snapped ruler scrubbing (`FIX-04`).

use crate::timeline::{Action, View};
use dawsu_application::Application;
use dawsu_editor::{FollowMode, FollowStyle};
use eframe::egui::{self, Pos2, Rect};

/// Per-window playhead follow state backing the Playhead toolbar and timeline auto-scroll.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FollowState {
    pub mode: FollowMode,
    pub centre: bool,
    last_seek_revision: u64,
    pending_centre_snap: bool,
}

impl FollowState {
    pub fn style(&self) -> FollowStyle {
        if self.centre {
            FollowStyle::StationaryCursor
        } else {
            FollowStyle::PageScroll
        }
    }

    /// Resets explicit-seek tracking on map open so the initial first-object viewport is kept.
    pub fn reset_for_map(&mut self, seek_revision: u64) {
        self.last_seek_revision = seek_revision;
        self.pending_centre_snap = false;
    }

    /// Reconciles `FollowMode` with preferences & playback state, then returns any new
    /// `scroll_ms` (`view.start_ms`). `FollowMode::Off` never writes `scroll_ms` during playback;
    /// deliberate out-of-view navigation commands (`Go to Start`, bookmarks, `Go to Time`)
    /// reveal their target only when `seek_revision` advances.
    pub fn sync_and_scroll(
        &mut self,
        follow_pref: bool,
        playing: bool,
        seek_revision: u64,
        current_scroll_ms: f64,
        width_ms: f64,
        playhead_ms: f64,
    ) -> Option<f64> {
        let style = self.style();
        self.mode = self.mode.sync(follow_pref, style).on_playback_state(playing, style);
        let explicit_jump = seek_revision != self.last_seek_revision;
        self.last_seek_revision = seek_revision;

        if std::mem::take(&mut self.pending_centre_snap)
            && self.mode == FollowMode::Active(FollowStyle::StationaryCursor)
            && width_ms > 0.0
        {
            return Some(playhead_ms - width_ms * 0.5);
        }

        if let Some(scroll) = self.mode.scroll_ms(playing, current_scroll_ms, width_ms, playhead_ms) {
            return Some(scroll);
        }

        if explicit_jump
            && width_ms > 0.0
            && (playhead_ms < current_scroll_ms || playhead_ms > current_scroll_ms + width_ms)
        {
            return Some(match self.mode {
                FollowMode::Active(FollowStyle::StationaryCursor) => playhead_ms - width_ms * 0.5,
                _ => playhead_ms - width_ms * 0.1,
            });
        }
        None
    }

    /// Suspends `FollowMode::Active(_)` -> `FollowMode::Suspended` on timeline interaction
    /// during active playback.
    pub fn suspend_if_playing(&mut self, playing: bool) {
        self.mode = self.mode.on_timeline_interaction(playing);
    }

    /// Handles clicking the Follow button in the Playhead toolbar.
    pub fn on_follow_clicked(&mut self, app: &mut Application) {
        let style = self.style();
        let (next_mode, next_pref) = self.mode.on_toggle_button(style);
        self.mode = next_mode;
        if next_mode == FollowMode::Active(FollowStyle::StationaryCursor) {
            self.pending_centre_snap = true;
        }
        if crate::menus::toggle(app, "follow") != Some(next_pref) {
            crate::menus::set_toggle(app, "follow", next_pref);
        }
    }

    /// Handles clicking the Centre (`StationaryCursor`) button in the Playhead toolbar.
    pub fn on_centre_clicked(&mut self) {
        self.centre = !self.centre;
        let style = self.style();
        self.mode = match self.mode {
            FollowMode::Off => FollowMode::Off,
            FollowMode::Active(_) | FollowMode::Suspended => FollowMode::Active(style),
        };
        if self.centre {
            self.pending_centre_snap = true;
        }
    }
}

fn pointer_on_background(ctx: &egui::Context, pos: Pos2) -> bool {
    ctx.layer_id_at(pos)
        .is_none_or(|l| l.order == egui::Order::Background)
}

/// Handles clicks and continuous drags across the ruler and song band (`pos.y < lanes_top`),
/// snapping to the active editor grid unless `Ctrl`/`Cmd` is held (`FIX-04`).
#[expect(clippy::too_many_arguments, reason = "pure hit-test over timeline band bounds")]
pub fn update_ruler_scrub(
    ui: &egui::Ui,
    app: &Application,
    view: &mut View,
    hovered: bool,
    blocked: bool,
    time_left: f32,
    main_right: f32,
    top: f32,
    lanes_top: f32,
    actions: &mut Vec<Action>,
) {
    if view.cycle_drag.is_some() {
        return; // the cycle strip owns this press (and `ruler_scrubbing`) until release
    }
    if blocked {
        view.ruler_scrubbing = false;
        view.last_scrub_ms = None;
        return;
    }
    let (pos, pressed_left, released_left, primary_down, bypass_snap) = ui.input(|i| {
        let ctrl_event = i.events.iter().any(|e| match e {
            egui::Event::PointerButton {
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers,
                ..
            } => modifiers.ctrl || modifiers.command,
            _ => false,
        });
        (
            i.pointer.interact_pos(),
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.primary_down(),
            i.modifiers.ctrl || i.modifiers.command || ctrl_event,
        )
    });

    if pressed_left
        && hovered
        && let Some(p) = pos
        && p.x >= time_left
        && p.x <= main_right
        && p.y >= top + crate::cycle_ruler::CYCLE_BAND_H
        && p.y < lanes_top
        && pointer_on_background(ui.ctx(), p)
    {
        // FIX-08: a press on a bookmark pin seeks to the bookmark's exact time, without snapping.
        let marks = app.document().map_or(&[][..], |d| d.bookmarks());
        if let Some(ms) = crate::bookmark_pins::pin_at(marks, p.x, |ms| time_left + view.x_of(ms)).filter(|_| p.y >= top + crate::timeline::RULER_H - 16.0 && p.y < top + crate::timeline::RULER_H) {
            actions.push(Action::Seek(ms));
            return;
        }
        view.ruler_scrubbing = true;
        view.last_scrub_ms = None;
    }

    if view.ruler_scrubbing {
        if let Some(p) = pos {
            let max_x = (main_right - time_left).max(0.0);
            let raw_ms = view.ms_of((p.x - time_left).clamp(0.0, max_x)).max(0.0);
            let snapped = app.snap_playhead_ms(raw_ms, bypass_snap);
            if pressed_left || view.last_scrub_ms.is_none_or(|prev| (prev - snapped).abs() > 1e-6) {
                view.last_scrub_ms = Some(snapped);
                actions.push(Action::Seek(snapped));
            }
        }
        if released_left || !primary_down {
            view.ruler_scrubbing = false;
            view.last_scrub_ms = None;
        }
    }
}

/// Emits [`Action::TimelineInteract`] when a primary or secondary press lands on the timeline's
/// time canvas (`pos.x >= time_left`), suspending active playhead follow during playback.
pub fn detect_timeline_canvas_press(
    ui: &egui::Ui,
    hovered: bool,
    timeline_rect: Rect,
    time_left: f32,
    actions: &mut Vec<Action>,
) {
    let (pressed, pos) = ui.input(|i| {
        (
            i.pointer.primary_pressed() || i.pointer.secondary_pressed(),
            i.pointer.interact_pos(),
        )
    });
    if pressed
        && hovered
        && let Some(p) = pos
        && p.x >= time_left
        && timeline_rect.contains(p)
        && pointer_on_background(ui.ctx(), p)
    {
        actions.push(Action::TimelineInteract);
    }
}
