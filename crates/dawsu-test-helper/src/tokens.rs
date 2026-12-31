//! Design tokens for UI mockups (plan 3.7): `design-tokens.json` and the CSS made from it.
//!
//! The test build writes `design-tokens.json` into the helper folder when the helper starts
//! (`apps/gui/src/test_helper/tokens.rs`): the default palette (`theme::DARK`, used by mockups,
//! owner decision), the live palette (for reference), the widget colours of each state, text
//! sizes, spacing, radii and fonts. `dawsu-helper tokens-css` turns it into `dawsu-tokens.css`:
//! CSS variables from the default palette plus `@font-face` rules with the fonts as base64
//! `data:` URIs, because Chromium does not load fonts from another folder over `file://`.
//!
//! A colour keeps both forms: `css` (`#rrggbb`, or `#rrggbbaa` with its alpha, unmultiplied as a
//! browser wants it) and `premultiplied`, the exact bytes the app holds (egui stores colours
//! premultiplied, so the unmultiplied form of a faint colour can round).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The `v` of `design-tokens.json`.
pub const TOKENS_VERSION: u32 = 1;
/// The file the test build writes in the helper folder.
pub const TOKENS_FILE: &str = "design-tokens.json";
/// The file `dawsu-helper tokens-css` writes by default.
pub const CSS_FILE: &str = "dawsu-tokens.css";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Colour {
    /// `#rrggbb`, or `#rrggbbaa` when not opaque (unmultiplied).
    pub css: String,
    /// The app's own bytes: premultiplied RGBA.
    pub premultiplied: [u8; 4],
}

/// A line: width in points and colour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub width: f32,
    pub colour: Colour,
}

/// The look of widgets in one state (egui `WidgetVisuals`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WidgetState {
    pub bg_fill: Colour,
    pub weak_bg_fill: Colour,
    pub bg_stroke: Stroke,
    pub fg_stroke: Stroke,
    pub corner_radius: u8,
}

/// One egui text style.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextStyleToken {
    /// Points (= CSS px at a scale of 1).
    pub size: f32,
    /// `proportional`, `monospace` or a named family.
    pub family: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spacing {
    pub item_spacing: [f32; 2],
    pub button_padding: [f32; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Radii {
    pub widget: u8,
    pub window: u8,
    pub modal: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModalTokens {
    pub backdrop: Colour,
    pub header_height: f32,
}

/// A font file the app embeds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FontToken {
    pub family: String,
    /// The file name in `apps/gui/assets/fonts/`.
    pub file: String,
    pub weights: Vec<u16>,
    /// `proportional` (UI text) or `monospace` (numbers, times) or `fallback` (symbols).
    pub role: String,
}

/// The whole `design-tokens.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesignTokens {
    pub v: u32,
    pub made_ms: u64,
    pub pixels_per_point: f32,
    /// `theme::DARK`, every field: what mockups use.
    pub default_palette: BTreeMap<String, Colour>,
    /// The palette in use when the helper started (a colour scheme can change it).
    pub live_palette: BTreeMap<String, Colour>,
    /// `noninteractive`, `inactive`, `hovered`, `active`, `open` from `visuals_for(&DARK)`.
    pub widgets: BTreeMap<String, WidgetState>,
    /// Other egui visuals from `visuals_for(&DARK)` (`window_fill`, `panel_fill` ...).
    pub visuals: BTreeMap<String, Colour>,
    /// `small`, `body`, `button`, `heading`, `monospace`.
    pub text_styles: BTreeMap<String, TextStyleToken>,
    pub spacing: Spacing,
    pub radii: Radii,
    pub modal: ModalTokens,
    pub fonts: Vec<FontToken>,
}

/// Parses `design-tokens.json`; refuses another version.
pub fn read_tokens(bytes: &[u8]) -> Result<DesignTokens, String> {
    let tokens: DesignTokens = serde_json::from_slice(bytes).map_err(|e| format!("{TOKENS_FILE}: {e}"))?;
    if tokens.v != TOKENS_VERSION {
        return Err(format!("{TOKENS_FILE}: version {} (this dawsu-helper reads {TOKENS_VERSION}); make a new test build", tokens.v));
    }
    Ok(tokens)
}

/// `grid_sub` -> `grid-sub`.
fn css_name(name: &str) -> String {
    name.replace('_', "-")
}

/// `13`, `1.25`: no trailing `.0`.
fn number(value: f32) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The CSS for mockups. `fonts` holds the bytes of each font file by its name.
pub fn tokens_css(tokens: &DesignTokens, fonts: &[(&str, &[u8])]) -> Result<String, String> {
    let mut faces = String::new();
    for font in &tokens.fonts {
        let Some((_, bytes)) = fonts.iter().find(|(name, _)| *name == font.file) else {
            return Err(format!("no font file {} for {}", font.file, font.family));
        };
        let min = font.weights.iter().min().copied().unwrap_or(400);
        let max = font.weights.iter().max().copied().unwrap_or(400);
        let weight = if min == max { min.to_string() } else { format!("{min} {max}") };
        let _ = write!(
            faces,
            "@font-face {{\n  font-family: \"{}\";\n  src: url(data:font/ttf;base64,{}) format(\"truetype\");\n  font-weight: {weight};\n  font-style: normal;\n}}\n",
            font.family,
            base64(bytes)
        );
    }
    let mut vars = String::new();
    let mut var = |name: &str, value: &str| {
        let _ = writeln!(vars, "  --dawsu-{name}: {value};");
    };
    for (name, colour) in &tokens.default_palette {
        var(&css_name(name), &colour.css);
    }
    for (state, w) in &tokens.widgets {
        var(&format!("widget-{state}-bg"), &w.bg_fill.css);
        var(&format!("widget-{state}-weak-bg"), &w.weak_bg_fill.css);
        var(&format!("widget-{state}-stroke"), &w.bg_stroke.colour.css);
        var(&format!("widget-{state}-stroke-width"), &format!("{}px", number(w.bg_stroke.width)));
        var(&format!("widget-{state}-fg"), &w.fg_stroke.colour.css);
        var(&format!("widget-{state}-radius"), &format!("{}px", w.corner_radius));
    }
    for (name, colour) in &tokens.visuals {
        var(&css_name(name), &colour.css);
    }
    for (name, style) in &tokens.text_styles {
        var(&format!("text-{}", css_name(name)), &format!("{}px", number(style.size)));
    }
    let s = &tokens.spacing;
    var("item-spacing-x", &format!("{}px", number(s.item_spacing[0])));
    var("item-spacing-y", &format!("{}px", number(s.item_spacing[1])));
    var("button-padding-x", &format!("{}px", number(s.button_padding[0])));
    var("button-padding-y", &format!("{}px", number(s.button_padding[1])));
    var("radius", &format!("{}px", tokens.radii.widget));
    var("radius-window", &format!("{}px", tokens.radii.window));
    var("radius-modal", &format!("{}px", tokens.radii.modal));
    var("modal-backdrop", &tokens.modal.backdrop.css);
    var("modal-header-height", &format!("{}px", number(tokens.modal.header_height)));
    var("pixels-per-point", &number(tokens.pixels_per_point));
    let family = |role: &str, generic: &str| {
        let mut names = Vec::new();
        for kind in [role, "fallback"] {
            if let Some(face) = tokens.fonts.iter().find(|f| f.role == kind) {
                names.push(format!("\"{}\"", face.family));
            }
        }
        names.push(generic.to_owned());
        names.join(", ")
    };
    var("font-ui", &family("proportional", "sans-serif"));
    var("font-mono", &family("monospace", "monospace"));
    Ok(format!(
        "/* dawsu! design tokens for mockups: the default palette (theme::DARK). Made by `dawsu-helper tokens-css` from {TOKENS_FILE}. */\n{faces}:root {{\n{vars}}}\n"
    ))
}

/// Standard base64 (RFC 4648, with `=` padding).
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A network URL form found in `text` (`http://`, `https://`, or a scheme-relative `//` after a
/// quote or a parenthesis). A mockup must not load anything from the network.
pub fn find_network_url(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    ["http://", "https://", "\"//", "'//", "(//"].into_iter().find(|form| lower.contains(form))
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-test-helper/unit/tokens/tests.rs"]
pub(crate) mod tests;
