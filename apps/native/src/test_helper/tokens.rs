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
    let Palette {
        canvas,
        panel,
        chrome,
        control,
        hover,
        selected,
        border,
        grid,
        grid_bg,
        major,
        ruler,
        ruler_bar,
        alternate_row,
        active_row,
        group,
        volume,
        overview,
        grid_sub,
        grid_beat,
        grid_bar,
        song_grid_sub,
        song_grid_beat,
        song_grid_bar,
        playhead,
        text,
        secondary,
        muted,
        disabled,
        outline,
        accent,
        accent_ink,
        focus,
        play,
        error,
        warning,
        kick,
        hat,
        percussion,
        clap,
        teal,
        locator,
        cycle,
        reverse,
        cycle_tint,
    } = *p;
    [
        ("canvas", canvas),
        ("panel", panel),
        ("chrome", chrome),
        ("control", control),
        ("hover", hover),
        ("selected", selected),
        ("border", border),
        ("grid", grid),
        ("grid_bg", grid_bg),
        ("major", major),
        ("ruler", ruler),
        ("ruler_bar", ruler_bar),
        ("alternate_row", alternate_row),
        ("active_row", active_row),
        ("group", group),
        ("volume", volume),
        ("overview", overview),
        ("grid_sub", grid_sub),
        ("grid_beat", grid_beat),
        ("grid_bar", grid_bar),
        ("song_grid_sub", song_grid_sub),
        ("song_grid_beat", song_grid_beat),
        ("song_grid_bar", song_grid_bar),
        ("playhead", playhead),
        ("text", text),
        ("secondary", secondary),
        ("muted", muted),
        ("disabled", disabled),
        ("outline", outline),
        ("accent", accent),
        ("accent_ink", accent_ink),
        ("focus", focus),
        ("play", play),
        ("error", error),
        ("warning", warning),
        ("kick", kick),
        ("hat", hat),
        ("percussion", percussion),
        ("clap", clap),
        ("teal", teal),
        ("locator", locator),
        ("cycle", cycle),
        ("reverse", reverse),
        ("cycle_tint", cycle_tint),
    ]
    .into_iter()
    .map(|(name, c)| (name.to_owned(), colour(c)))
    .collect()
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
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    fn ctx() -> egui::Context {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        ctx
    }

    /// Every `DARK` field by hand, so a name paired with the wrong field in `palette_tokens` fails.
    fn dark_fields() -> Vec<(&'static str, Color32)> {
        let d = theme::DARK;
        vec![
            ("canvas", d.canvas),
            ("panel", d.panel),
            ("chrome", d.chrome),
            ("control", d.control),
            ("hover", d.hover),
            ("selected", d.selected),
            ("border", d.border),
            ("grid", d.grid),
            ("grid_bg", d.grid_bg),
            ("major", d.major),
            ("ruler", d.ruler),
            ("ruler_bar", d.ruler_bar),
            ("alternate_row", d.alternate_row),
            ("active_row", d.active_row),
            ("group", d.group),
            ("volume", d.volume),
            ("overview", d.overview),
            ("grid_sub", d.grid_sub),
            ("grid_beat", d.grid_beat),
            ("grid_bar", d.grid_bar),
            ("song_grid_sub", d.song_grid_sub),
            ("song_grid_beat", d.song_grid_beat),
            ("song_grid_bar", d.song_grid_bar),
            ("playhead", d.playhead),
            ("text", d.text),
            ("secondary", d.secondary),
            ("muted", d.muted),
            ("disabled", d.disabled),
            ("outline", d.outline),
            ("accent", d.accent),
            ("accent_ink", d.accent_ink),
            ("focus", d.focus),
            ("play", d.play),
            ("error", d.error),
            ("warning", d.warning),
            ("kick", d.kick),
            ("hat", d.hat),
            ("percussion", d.percussion),
            ("clap", d.clap),
            ("teal", d.teal),
            ("locator", d.locator),
            ("cycle", d.cycle),
            ("reverse", d.reverse),
            ("cycle_tint", d.cycle_tint),
        ]
    }

    #[test]
    fn the_default_palette_matches_dark_field_by_field_with_alpha() {
        let other = Palette { accent: Color32::from_rgb(0xff, 0x00, 0xaa), ..theme::DARK };
        let tokens = design_tokens(&ctx(), &other);
        let fields = dark_fields();
        assert_eq!(fields.len(), 44, "Palette has 44 fields");
        assert_eq!(tokens.default_palette.len(), fields.len(), "every field, nothing more");
        for (name, c) in fields {
            let token = &tokens.default_palette[name];
            assert_eq!(token.premultiplied, c.to_array(), "{name}: the app's own bytes");
            let [r, g, b, a] = c.to_srgba_unmultiplied();
            assert_eq!(u8::from_str_radix(&token.css[1..3], 16).unwrap(), r, "{name} red");
            assert_eq!(u8::from_str_radix(&token.css[3..5], 16).unwrap(), g, "{name} green");
            assert_eq!(u8::from_str_radix(&token.css[5..7], 16).unwrap(), b, "{name} blue");
            let alpha = token.css.get(7..9).map_or(255, |hex| u8::from_str_radix(hex, 16).unwrap());
            assert_eq!(alpha, a, "{name} alpha");
        }
        // Literals from theme.rs, so the conversion itself is checked too.
        assert_eq!(tokens.default_palette["canvas"].css, "#0e0e10");
        assert_eq!(tokens.default_palette["accent"].css, "#5ac8fa");
        assert_eq!(tokens.default_palette["grid_sub"].css, "#ffffff0a", "white at alpha 10");
        assert_eq!(tokens.default_palette["grid_bar"].css, "#ffffff42", "white at alpha 66");
        let tint = &tokens.default_palette["cycle_tint"];
        assert!(tint.css.ends_with("14"), "cycle_tint keeps alpha 0x14: {}", tint.css);
        assert_eq!(tint.premultiplied, Color32::from_rgba_unmultiplied(0x5a, 0xc8, 0xfa, 0x14).to_array());
        assert_eq!(tokens.live_palette["accent"].css, "#ff00aa", "the live palette is the one passed in");
        assert_eq!(tokens.live_palette.len(), 44);
    }

    #[test]
    fn widget_states_sizes_and_radii_come_from_the_theme() {
        let tokens = design_tokens(&ctx(), &theme::DARK);
        let w = &tokens.widgets;
        assert_eq!(w["inactive"].bg_fill.css, "#242428", "inactive = control");
        assert_eq!(w["hovered"].bg_fill.css, "#303036", "hovered = hover");
        assert_eq!(w["hovered"].bg_stroke.colour.css, "#8ee0ff", "hovered stroke = focus text");
        assert_eq!(w["active"].bg_fill.css, "#3a3a41", "active = selected");
        assert_eq!(w["noninteractive"].fg_stroke.colour.css, "#c7c7cc", "labels = secondary");
        assert_eq!(w["inactive"].corner_radius, theme::RADIUS_SMALL);
        assert_eq!(tokens.visuals["window_fill"].css, "#151517", "window = panel (redesign)");
        assert_eq!((tokens.radii.widget, tokens.radii.modal), (theme::RADIUS_SMALL, theme::RADIUS_PANEL));
        let size = |s: &str| tokens.text_styles[s].size;
        assert_eq!((size("small"), size("body"), size("button"), size("heading"), size("monospace")), (11.0, 13.0, 13.0, 15.0, 12.0));
        assert_eq!(tokens.text_styles["monospace"].family, "monospace");
        assert_eq!(tokens.spacing, Spacing { item_spacing: [8.0, 6.0], button_padding: [8.0, 4.0] });
        assert_eq!(tokens.modal.header_height, 48.0);
        assert_eq!(tokens.modal.backdrop.css, super::colour(theme::scrim()).css, "backdrop = theme scrim");
        assert_eq!(tokens.pixels_per_point, 1.0);
        let files: Vec<&str> = tokens.fonts.iter().map(|f| f.file.as_str()).collect();
        assert_eq!(files, ["Lato-Regular.ttf", "Lato-Semibold.ttf", "Inter-Variable.ttf", "RobotoMono-Regular.ttf"]);
        for file in files {
            assert!(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts").join(file).is_file(), "{file} is a real font file");
        }
    }

    /// Writes the file the CLI reads. With `DAWSU_TOKENS_OUT` set, also writes a copy there (to
    /// try `dawsu-helper tokens-css` and a mockup render without starting the app).
    #[test]
    fn write_puts_a_readable_design_tokens_json_in_the_helper_folder() {
        let scratch = Scratch::new("helper-tokens");
        let root = scratch.path("test-helper");
        save(&root, &json(&ctx()).unwrap()).unwrap();
        let bytes = std::fs::read(root.join(TOKENS_FILE)).unwrap();
        let tokens = dawsu_test_helper::tokens::read_tokens(&bytes).unwrap();
        assert_eq!(tokens.default_palette.len(), 44);
        if let Some(out) = std::env::var_os("DAWSU_TOKENS_OUT") {
            save(Path::new(&out), &json(&ctx()).unwrap()).unwrap();
        }
    }
}
