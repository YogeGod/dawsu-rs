//! `design-tokens.json` for UI mockups (plan 3.7, S7). Built once, on the helper's first ROOT
//! pass (when `pixels_per_point` is final), and written into the helper folder by the worker.
//! `dawsu-helper tokens-css` makes the mockup CSS from it.
//!
//! Mockups use the default palette (`theme::DARK`, owner decision); the live palette is in the
//! file for reference. Each palette is read by destructuring `Palette` with no `..`, so a new
//! palette field stops the build until it is added here. Alpha is kept.

use crate::theme::{self, Palette};
use dawsu_test_helper::tokens::{
    Colour, DesignTokens, FontToken, ModalTokens, Radii, Spacing, Stroke, TOKENS_FILE, TOKENS_VERSION, TextStyleToken, WidgetState,
};
use eframe::egui::{self, Color32};
use std::collections::BTreeMap;
use std::path::Path;

fn colour(c: Color32) -> Colour {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    let css = if a == 255 { format!("#{r:02x}{g:02x}{b:02x}") } else { format!("#{r:02x}{g:02x}{b:02x}{a:02x}") };
    Colour { css, premultiplied: c.to_array() }
}

fn stroke(s: egui::Stroke) -> Stroke {
    Stroke { width: s.width, colour: colour(s.color) }
}

/// Every field of `p`, by its name in `theme.rs`.
fn palette_tokens(p: &Palette) -> BTreeMap<String, Colour> {
    // The named fields as (name, colour) pairs. No `..`: a field left out stops the build.
    macro_rules! named_fields {
        ($palette:expr, $($field:ident),+ $(,)?) => {{
            let Palette { $($field),+ } = $palette;
            [$((stringify!($field), $field)),+]
        }};
    }
    let fields = named_fields! {
        *p,
        canvas, panel, chrome, control, hover, selected, border,
        grid, grid_bg, editor_grid_ink, major, ruler, ruler_bar, alternate_row, active_row, group, volume, overview,
        grid_sub, grid_beat, grid_bar, song_grid_sub, song_grid_beat, song_grid_bar, playhead,
        text, secondary, muted, disabled, outline, accent, accent_ink, focus, play, error, warning,
        kick, hat, percussion, clap, teal, locator, cycle, reverse, cycle_tint,
    };
    fields.into_iter().map(|(name, c)| (name.to_owned(), colour(c))).collect()
}

fn family_name(family: &egui::FontFamily) -> String {
    match family {
        egui::FontFamily::Proportional => "proportional".into(),
        egui::FontFamily::Monospace => "monospace".into(),
        egui::FontFamily::Name(name) => name.to_string(),
    }
}

fn style_name(style: &egui::TextStyle) -> String {
    match style {
        egui::TextStyle::Small => "small".into(),
        egui::TextStyle::Body => "body".into(),
        egui::TextStyle::Monospace => "monospace".into(),
        egui::TextStyle::Button => "button".into(),
        egui::TextStyle::Heading => "heading".into(),
        egui::TextStyle::Name(name) => name.to_lowercase(),
    }
}

/// The tokens: widget looks from `visuals_for(&DARK)`, sizes and spacing from `ctx.global_style()`,
/// `live` as the live palette.
pub(crate) fn design_tokens(ctx: &egui::Context, live: &Palette) -> DesignTokens {
    let v = theme::visuals_for(&theme::DARK);
    let w = &v.widgets;
    let widgets = [("noninteractive", &w.noninteractive), ("inactive", &w.inactive), ("hovered", &w.hovered), ("active", &w.active), ("open", &w.open)]
        .into_iter()
        .map(|(name, s)| {
            let state = WidgetState {
                bg_fill: colour(s.bg_fill),
                weak_bg_fill: colour(s.weak_bg_fill),
                bg_stroke: stroke(s.bg_stroke),
                fg_stroke: stroke(s.fg_stroke),
                corner_radius: s.corner_radius.nw,
            };
            (name.to_owned(), state)
        })
        .collect();
    let text = v.override_text_color.unwrap_or(theme::DARK.text);
    let visuals = [
        ("panel_fill", v.panel_fill),
        ("window_fill", v.window_fill),
        ("window_stroke", v.window_stroke.color),
        ("extreme_bg", v.extreme_bg_color),
        ("faint_bg", v.faint_bg_color),
        ("code_bg", v.code_bg_color),
        ("hyperlink", v.hyperlink_color),
        ("error_fg", v.error_fg_color),
        ("warn_fg", v.warn_fg_color),
        ("selection_bg", v.selection.bg_fill),
        ("selection_stroke", v.selection.stroke.color),
        ("text_colour", text),
    ]
    .into_iter()
    .map(|(name, c)| (name.to_owned(), colour(c)))
    .collect();
    let style = ctx.global_style();
    let text_styles =
        style.text_styles.iter().map(|(s, font)| (style_name(s), TextStyleToken { size: font.size, family: family_name(&font.family) })).collect();
    let spacing = Spacing { item_spacing: style.spacing.item_spacing.into(), button_padding: style.spacing.button_padding.into() };
    let modal = crate::chrome::ModalSpec::new("", "", 0.0);
    // The backdrop colour of `chrome.rs` (`modal_frame` uses `theme::scrim()`).
    let backdrop = theme::scrim();
    DesignTokens {
        v: TOKENS_VERSION,
        made_ms: dawsu_test_helper::utc_now_ms(),
        pixels_per_point: ctx.pixels_per_point(),
        default_palette: palette_tokens(&theme::DARK),
        live_palette: palette_tokens(live),
        widgets,
        visuals,
        text_styles,
        spacing,
        radii: Radii { widget: w.inactive.corner_radius.nw, window: v.window_corner_radius.nw, modal: theme::RADIUS_PANEL },
        modal: ModalTokens { backdrop: colour(backdrop), header_height: modal.header_h },
        // The same font faces and fallback order as theme::apply.
        fonts: vec![
            FontToken { family: "Lato".into(), file: "Lato-Regular.ttf".into(), weights: vec![400, 500], role: "proportional".into() },
            FontToken { family: "Lato".into(), file: "Lato-Semibold.ttf".into(), weights: vec![600, 700, 800, 900], role: "proportional".into() },
            FontToken { family: "Inter".into(), file: "Inter-Variable.ttf".into(), weights: vec![400, 500, 600], role: "fallback".into() },
            FontToken { family: "Roboto Mono".into(), file: "RobotoMono-Regular.ttf".into(), weights: vec![400], role: "monospace".into() },
        ],
    }
}

/// The bytes of `design-tokens.json` (a few KB), built on the egui thread from its context.
pub(crate) fn json(ctx: &egui::Context) -> Result<Vec<u8>, String> {
    serde_json::to_vec_pretty(&design_tokens(ctx, &theme::palette())).map_err(|e| e.to_string())
}

/// Writes `json` as `design-tokens.json` in the helper folder `root`. On the worker only: it
/// fsyncs and may wait for a reader. A failure only means no mockup tokens; `dawsu-helper
/// tokens-css` then says the file is missing.
pub(crate) fn save(root: &Path, json: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    dawsu_foundation::safe_write::write_new(&root.join(TOKENS_FILE), json).map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/test_helper/tokens.rs"]
mod tests;
