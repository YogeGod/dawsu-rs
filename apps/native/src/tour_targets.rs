//! Per-frame screen-rect registry for the dimmed spotlight tours (`quick_start.rs`).
//!
//! Each editor chrome group records its live `egui::Rect` as it renders; `quick_start::show` reads
//! the active step's rect to cut a bright spotlight hole out of the dimmed scrim and anchor its
//! pointer card beside the exact control.

use eframe::egui::{self, Pos2, Rect};
use std::collections::HashMap;

/// Every button group, mode strip, and screen region highlighted by the Guided and Extended tours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TourTarget {
    BrandMenus,
    Transport,
    HeaderActions,
    RibbonModes,
    RibbonColor,
    RibbonTools,
    RibbonVolume,
    RibbonAuditionPlayhead,
    RibbonSnap,
    RibbonPanels,
    RibbonDrumInstrument,
    RibbonKeysoundInstrument,
    RibbonKeysoundToggles,
    BaseDiffStrip,
    LanesHeader,
    SongObjectsWave,
    SliderSounds,
    FolderAndTimeline,
    KeysoundRoll,
    OverviewCanvas,
    /// The name and buttons of the selected difficulty on the Overview.
    OverviewSelected,
    /// Its Open in editor button.
    OverviewOpen,
    LeftInspector,
    BottomDrawer,
    RightBrowser,
    OverviewAndStatus,
    /// Fallback when a center ribbon group is collapsed into `…` on a very narrow window.
    RibbonCenter,
}

#[derive(Clone, Default)]
struct Registry {
    rects: HashMap<TourTarget, Rect>,
}

fn registry_id() -> egui::Id {
    egui::Id::unique("dawsu-tour-targets")
}

/// Clears last frame's recorded target rects at the start of each frame.
pub fn begin_frame(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.insert_temp(registry_id(), Registry::default());
    });
}

/// Records the exact screen rect for a tour target (replaces any previous rect this frame).
pub fn record(ctx: &egui::Context, target: TourTarget, rect: Rect) {
    if rect.width() <= 0.5 || rect.height() <= 0.5 {
        return;
    }
    ctx.data_mut(|d| {
        let reg = d.get_temp_mut_or_default::<Registry>(registry_id());
        reg.rects.insert(target, rect);
    });
}

/// Merges `rect` into the bounding box of `target` (for multi-button targets like Overview + Export + Save).
pub fn record_union(ctx: &egui::Context, target: TourTarget, rect: Rect) {
    if rect.width() <= 0.5 || rect.height() <= 0.5 {
        return;
    }
    ctx.data_mut(|d| {
        let reg = d.get_temp_mut_or_default::<Registry>(registry_id());
        reg.rects.entry(target).and_modify(|existing| *existing = existing.union(rect)).or_insert(rect);
    });
}

/// Looks up the recorded screen rect for `target`, falling back cleanly for transport or ribbon groups.
pub fn get(ctx: &egui::Context, target: TourTarget) -> Option<Rect> {
    if target == TourTarget::Transport
        && let Some(r) = crate::top_bar::last_transport_rect(ctx)
    {
        return Some(r);
    }
    ctx.data(|d| {
        let reg = d.get_temp::<Registry>(registry_id())?;
        if let Some(&r) = reg.rects.get(&target) {
            return Some(r);
        }
        // Narrow windows may collapse center ribbon groups into `…`; fall back to the center ribbon.
        match target {
            TourTarget::RibbonColor
            | TourTarget::RibbonTools
            | TourTarget::RibbonVolume
            | TourTarget::RibbonAuditionPlayhead
            | TourTarget::RibbonSnap
            | TourTarget::RibbonDrumInstrument
            | TourTarget::RibbonKeysoundInstrument
            | TourTarget::RibbonKeysoundToggles => reg.rects.get(&TourTarget::RibbonCenter).copied(),
            TourTarget::KeysoundRoll => reg.rects.get(&TourTarget::FolderAndTimeline).copied(),
            _ => None,
        }
    })
}

/// Records all timeline-owned spotlight regions in one call to keep `timeline.rs` lean.
#[expect(clippy::too_many_arguments, reason = "records the timeline layout rects already computed together in timeline::show")]
pub fn record_timeline(
    ctx: &egui::Context,
    rect: Rect,
    time_left: f32,
    song_top: f32,
    song_row: Rect,
    slider_drawer_rect: Rect,
    lanes: Rect,
    volume_lane: Rect,
    overview: Rect,
) {
    let lanes_header = Rect::from_min_max(rect.min, Pos2::new(time_left, song_top));
    let full_song = Rect::from_min_max(Pos2::new(rect.left(), song_row.top()), Pos2::new(song_row.right(), song_row.bottom()));
    let full_lanes = Rect::from_min_max(Pos2::new(rect.left(), lanes.top()), Pos2::new(lanes.right(), lanes.bottom()));
    record(ctx, TourTarget::LanesHeader, lanes_header);
    record(ctx, TourTarget::SongObjectsWave, full_song);
    record(ctx, TourTarget::SliderSounds, slider_drawer_rect);
    record(ctx, TourTarget::FolderAndTimeline, full_lanes);
    record(ctx, TourTarget::KeysoundRoll, full_lanes);
    if volume_lane.height() > 12.0 {
        let full_drawer = Rect::from_min_max(Pos2::new(rect.left(), volume_lane.top()), Pos2::new(rect.right(), overview.top()));
        record(ctx, TourTarget::BottomDrawer, full_drawer);
    }
    let full_overview = Rect::from_min_max(Pos2::new(rect.left(), overview.top()), Pos2::new(rect.right(), rect.bottom()));
    record_union(ctx, TourTarget::OverviewAndStatus, full_overview);
}
