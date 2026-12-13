//! `state.json` of a bug (plan 3.5, S4): the app's state when Record was pressed, built from
//! `Native` and `Application` getters only. The map is named by its path; nothing reads it.

use super::recorder::window;
use dawsu_test_helper::bug::{AppState, STATE_VERSION};
use dawsu_test_helper::protocol::Element;
use eframe::egui;

/// What the helper knows without the app: build, OS and window. `session` is filled in by the
/// worker, which owns the session id.
pub(crate) fn basic_state(ctx: &egui::Context, last_pick: Option<Element>) -> AppState {
    let (screen, ppp) = window(ctx);
    AppState {
        version: STATE_VERSION,
        app_version: env!("CARGO_PKG_VERSION").into(),
        build: super::build_id().into(),
        os: std::env::consts::OS.into(),
        window_points: [screen.width(), screen.height()],
        window_pixels: [(screen.width() * ppp).round() as u32, (screen.height() * ppp).round() as u32],
        pixels_per_point: ppp,
        zoom: ctx.zoom_factor(),
        last_pick,
        ..AppState::default()
    }
}

/// The app's state now.
pub(crate) fn app_state(ctx: &egui::Context, native: &crate::Native, last_pick: Option<Element>) -> AppState {
    let app = &native.app;
    let document = app.document();
    let showing_start = document.is_none() || native.start.home;
    let screen_name = if showing_start {
        "Start"
    } else if native.overview.is_editor() {
        "Editor"
    } else {
        "Overview"
    };
    let drums = native.drum_view.as_ref().is_some_and(|v| v.enabled);
    let mode = if native.keys_mode {
        "Keysounds"
    } else if drums {
        "Drums"
    } else {
        "Hitsounds"
    };
    AppState {
        screen: screen_name.into(),
        mode: mode.into(),
        map_path: document.map(|d| dawsu_foundation::display_path(&d.path)),
        unsaved_changes: app.is_dirty(),
        playing: app.is_playing(),
        playhead_ms: app.position_ms(),
        selection_count: native.scene.as_ref().and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count),
        colour_scheme: app.preferences().color_scheme.as_ref().and_then(|c| c.preset.clone()).unwrap_or_else(|| "default".into()),
        ..basic_state(ctx, last_pick)
    }
}
