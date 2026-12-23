//! `F12` runtime debug drawer (`UI-INFRA-01`): egui `DebugOptions` toggles and
//! live `theme::Palette` token editor with `theme.ron` save/reload.

// GUI Test Helper (test builds only); mounted here so lib.rs stays unchanged (plan 3.2).
#[cfg(feature = "beta-helper")]
#[path = "test_helper/mod.rs"]
pub(crate) mod test_helper;

use crate::theme::{self, Palette};
use eframe::egui::{self, Color32};
use std::path::PathBuf;

#[derive(Default)]
pub struct DebugDrawer {
    pub open: bool,
    status: String,
    was_focused: Option<bool>,
}

/// Startup hook with the creation context: binds the main window and, in test builds, adds the
/// GUI Test Helper plugin (plan 3.2; mounted here so lib.rs stays unchanged).
pub(crate) fn bind_main_window_hwnd(cc: &eframe::CreationContext<'_>, app: &mut dawsu_application::Application) {
    #[cfg(feature = "beta-helper")]
    test_helper::install(&cc.egui_ctx, &test_helper::profile::helper_data_root(app.data_root()), app.preferences().helper);
    bind_hwnd(cc, app);
}

/// Retained startup hook for the Win32 main-window `HWND` (`set_owner_hwnd` is a no-op because
/// cross-process `GWLP_HWNDPARENT` links Win32 input queues and deadlocks synchronous commands).
#[cfg(target_os = "windows")]
fn bind_hwnd(cc: &eframe::CreationContext<'_>, app: &mut dawsu_application::Application) {
    use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
    if let Ok(handle) = cc.window_handle()
        && let RawWindowHandle::Win32(win32) = handle.as_raw()
    {
        app.set_main_window_hwnd(win32.hwnd.get() as usize as u64);
    }
}

#[cfg(not(target_os = "windows"))]
fn bind_hwnd(_cc: &eframe::CreationContext<'_>, _app: &mut dawsu_application::Application) {}

impl crate::Native {
    /// Creates a `Native` shell for `apps/ui-workbench` with zero network/audio overhead.
    pub fn new_workbench(mut app: dawsu_application::Application) -> Self {
        app.update_preferences(|p| p.auto_check_updates = false);
        let mut native = Self::new(app, std::sync::Arc::new(dawsu_updater::StagedUpdate::default()), 1.0);
        native.start.home = false;
        native
    }

    /// Switches the shell into Keysounds mode (used by `apps/ui-workbench` fixtures).
    pub fn open_keysounds_mode(&mut self) {
        self.keys_mode = true;
        self.start.home = false;
    }

    /// Opens the docked Mixer strip panel (used by `apps/ui-workbench` fixtures).
    pub fn open_mixer(&mut self) {
        self.app.update_preferences(|pr| pr.show_controller = true);
        self.mixer.open = true;
        self.view.mixer = true;
        self.start.home = false;
    }

    /// Toggles the `F12` debug drawer programmatically.
    pub fn toggle_debug_drawer(&mut self) {
        self.debug_drawer.toggle();
    }

    /// Captures the active UI mode tuple for frame-boundary transition detection (`FIX-03`).
    pub(crate) fn mode_tuple(&self) -> (bool, bool) {
        (self.keys_mode, self.start.home)
    }

    /// Rebuilds lane buffers & requests an immediate repaint on mode switch (`FIX-03`),
    /// then schedules active vs. idle repaints (`FIX-11`).
    pub(crate) fn finish_frame(&mut self, ctx: &egui::Context, prev_mode: (bool, bool)) {
        let focused = ctx.input(|i| i.viewport().focused);
        if focused == Some(false) && self.debug_drawer.was_focused != Some(false) {
            self.app.on_window_focus_changed(false);
        }
        if focused == Some(true) && self.debug_drawer.was_focused != Some(true) {
            self.app.on_window_focus_changed(true);
        }
        self.debug_drawer.was_focused = focused;
        if self.mode_tuple() != prev_mode || self.drum_rev != self.drums.revision() {
            self.token = None;
            self.view.clear_cache();
            ctx.request_repaint();
        }
        let peaks = self.view.mixer && {
            let (m, s, h) = self.app.audio_peaks();
            m > 0.001 || s > 0.001 || h > 0.001
        };
        let state = crate::repaint::RepaintState {
            playing: self.app.is_playing() || self.app.live_sync_is_playing(),
            recording: self.app.midi_recorder_armed(),
            meters_live: peaks,
            stroke: self.stroke,
            animating: self.view.motion.is_active(),
            focused: focused != Some(false),
            midi_connected: self.app.midi_input_connected(),
            background_jobs: self.app.has_active_background_jobs(),
            osu_link: self.osu_link_rx.is_some(),
            live_sync_enabled: self.app.preferences().live_sync_enabled,
            spectrum_open: self.view.mixer && self.mixer.spectrum.open,
            document_open: self.app.document().is_some(),
        };
        if let Some(delay) = crate::repaint::repaint_policy(state) {
            ctx.request_repaint_after(delay);
        }
        #[cfg(feature = "beta-helper")]
        test_helper::publish_state(ctx, self);
        #[cfg(feature = "beta-helper")]
        test_helper::end_frame(ctx);
    }
}

impl DebugDrawer {
    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(egui::Key::F12)) {
            self.open = !self.open;
        }
        if !self.open {
            return;
        }

        let mut open = self.open;
        egui::Window::new("Debug & Theme Tokens (F12)").id(egui::Id::unique("dawsu-debug-drawer")).open(&mut open).default_width(340.0).resizable(true).show(
            ctx,
            |ui| {
                crate::gpu_memory::allocator_ui(ui);
                // egui only has `Style::debug` in debug builds (`#[cfg(debug_assertions)]`).
                #[cfg(debug_assertions)]
                {
                    ui.separator();
                    ui.heading("egui DebugOptions");
                    let mut debug = ui.style().debug;
                    let mut changed = false;
                    changed |= crate::chrome::switch_row(ui, &mut debug.debug_on_hover, "Debug on hover", true).changed();
                    changed |= crate::chrome::switch_row(ui, &mut debug.show_expand_width, "Show expand width", true).changed();
                    changed |= crate::chrome::switch_row(ui, &mut debug.show_expand_height, "Show expand height", true).changed();
                    changed |= crate::chrome::switch_row(ui, &mut debug.show_resize, "Show resize", true).changed();
                    changed |= crate::chrome::switch_row(ui, &mut debug.show_interactive_widgets, "Show interactive widgets", true).changed();
                    changed |= crate::chrome::switch_row(ui, &mut debug.show_widget_hits, "Show widget hits", true).changed();
                    if changed {
                        ctx.all_styles_mut(|s| s.debug = debug);
                    }
                }

                ui.separator();
                ui.heading("Theme Tokens (live)");
                let mut pal = theme::palette();
                let mut pal_changed = false;
                egui::Grid::new("debug-palette-grid").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                    pal_changed |= color_row(ui, "canvas", &mut pal.canvas);
                    pal_changed |= color_row(ui, "panel", &mut pal.panel);
                    pal_changed |= color_row(ui, "chrome", &mut pal.chrome);
                    pal_changed |= color_row(ui, "control", &mut pal.control);
                    pal_changed |= color_row(ui, "border", &mut pal.border);
                    pal_changed |= color_row(ui, "text", &mut pal.text);
                    pal_changed |= color_row(ui, "secondary", &mut pal.secondary);
                    pal_changed |= color_row(ui, "muted", &mut pal.muted);
                    pal_changed |= color_row(ui, "disabled", &mut pal.disabled);
                    pal_changed |= color_row(ui, "accent", &mut pal.accent);
                    pal_changed |= color_row(ui, "accent_ink", &mut pal.accent_ink);
                    pal_changed |= color_row(ui, "error", &mut pal.error);
                    pal_changed |= color_row(ui, "warning", &mut pal.warning);
                });
                if pal_changed {
                    theme::set_palette(ctx, pal);
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Save theme.ron").clicked() {
                        let path = theme_ron_path();
                        let text = serialize_theme_ron(&pal);
                        self.status = match path
                            .parent()
                            .map(std::fs::create_dir_all)
                            .transpose()
                            .map_err(|err| err.to_string())
                            .and_then(|_| dawsu_foundation::safe_write::write_new(&path, text.as_bytes()).map_err(|err| err.to_string()))
                        {
                            Ok(()) => format!("Saved {}", dawsu_foundation::display_path(&path)),
                            Err(err) => format!("Save failed: {err}"),
                        };
                    }
                    if ui.button("Load theme.ron").clicked() {
                        let path = theme_ron_path();
                        self.status = match std::fs::read_to_string(&path) {
                            Ok(text) => {
                                let loaded = parse_theme_ron(&text, pal);
                                theme::set_palette(ctx, loaded);
                                format!("Loaded {}", dawsu_foundation::display_path(&path))
                            }
                            Err(err) => format!("Load failed: {err}"),
                        };
                    }
                    if ui.button("Reset").clicked() {
                        theme::set_palette(ctx, theme::DARK);
                        self.status = "Reset palette to DARK.".into();
                    }
                });
                if !self.status.is_empty() {
                    ui.label(egui::RichText::new(&self.status).small().color(theme::palette().muted));
                }
            },
        );
        self.open = open;
    }
}

fn color_row(ui: &mut egui::Ui, label: &str, color: &mut Color32) -> bool {
    ui.label(label);
    let changed = ui.color_edit_button_srgba(color).changed();
    ui.end_row();
    changed
}

fn theme_ron_path() -> PathBuf {
    crate::prefs::data::folder().join("theme.ron")
}

fn hex_of(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn parse_hex(raw: &str) -> Option<Color32> {
    let hex = raw.trim().trim_matches('"').trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

pub fn serialize_theme_ron(p: &Palette) -> String {
    format!(
        "(\n\
         \x20\x20canvas: \"{}\",\n\
         \x20\x20panel: \"{}\",\n\
         \x20\x20chrome: \"{}\",\n\
         \x20\x20control: \"{}\",\n\
         \x20\x20border: \"{}\",\n\
         \x20\x20text: \"{}\",\n\
         \x20\x20secondary: \"{}\",\n\
         \x20\x20muted: \"{}\",\n\
         \x20\x20disabled: \"{}\",\n\
         \x20\x20accent: \"{}\",\n\
         \x20\x20accent_ink: \"{}\",\n\
         \x20\x20error: \"{}\",\n\
         \x20\x20warning: \"{}\",\n\
         )\n",
        hex_of(p.canvas),
        hex_of(p.panel),
        hex_of(p.chrome),
        hex_of(p.control),
        hex_of(p.border),
        hex_of(p.text),
        hex_of(p.secondary),
        hex_of(p.muted),
        hex_of(p.disabled),
        hex_of(p.accent),
        hex_of(p.accent_ink),
        hex_of(p.error),
        hex_of(p.warning),
    )
}

pub fn parse_theme_ron(text: &str, base: Palette) -> Palette {
    let mut out = base;
    for line in text.lines() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim().trim_end_matches(',');
        let Some(c) = parse_hex(val) else {
            continue;
        };
        match key {
            "canvas" => out.canvas = c,
            "panel" => out.panel = c,
            "chrome" => out.chrome = c,
            "control" => out.control = c,
            "border" => out.border = c,
            "text" => out.text = c,
            "secondary" => out.secondary = c,
            "muted" => out.muted = c,
            "disabled" => out.disabled = c,
            "accent" => out.accent = c,
            "accent_ink" => out.accent_ink = c,
            "error" => out.error = c,
            "warning" => out.warning = c,
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_ron_roundtrips_edited_palette_tokens() {
        let mut custom = theme::DARK;
        custom.canvas = Color32::from_rgb(0x11, 0x12, 0x13);
        custom.accent = Color32::from_rgb(0xaa, 0xbb, 0xcc);
        custom.border = Color32::from_rgb(0x3f, 0x3f, 0x48);
        let ron = serialize_theme_ron(&custom);
        let parsed = parse_theme_ron(&ron, theme::DARK);
        assert_eq!(parsed.canvas, custom.canvas);
        assert_eq!(parsed.accent, custom.accent);
        assert_eq!(parsed.border, custom.border);
        assert_eq!(parsed.text, custom.text);
    }

    #[test]
    fn parse_theme_ron_ignores_non_ascii_six_byte_values_without_panicking() {
        let malformed = "(\n  canvas: \"音楽\",\n  accent: \"#123456\",\n)\n";
        let parsed = parse_theme_ron(malformed, theme::DARK);
        assert_eq!(parsed.canvas, theme::DARK.canvas);
        assert_eq!(parsed.accent, Color32::from_rgb(0x12, 0x34, 0x56));
    }
}
