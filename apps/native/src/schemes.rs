//! Colour schemes (Preferences › Colours): six built-in schemes and the nine Custom Colors rows on
//! top of them, kept in `colour-scheme.json` in the data folder as `{scheme, rows}`.
//!
//! The ruler's cycle strip uses `locator` for the flags and an inactive range, `cycle` for a loop
//! and `reverse` for a skip range (also the error colour); `loop` is the faint band over the lanes.

use crate::theme::{DARK, Palette};
use eframe::egui::{self, Color32, RichText};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A colour as hue (0–360), saturation and brightness (0–1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hsb {
    pub h: f64,
    pub s: f64,
    #[serde(default)]
    pub b: f64,
}

/// The saved choice: a built-in scheme and the Custom Colors rows that are on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorConfig {
    #[serde(default = "obsidian")]
    pub scheme: String,
    #[serde(default)]
    pub rows: BTreeMap<String, Hsb>,
}

fn obsidian() -> String {
    "obsidian".into()
}

impl Default for ColorConfig {
    fn default() -> Self {
        ColorConfig { scheme: obsidian(), rows: BTreeMap::new() }
    }
}

/// A resolved palette: key to `#rrggbb` (or `#rrggbbaa`, or the `rgba(…)` grid lines of Obsidian).
pub type Resolved = BTreeMap<&'static str, String>;

use crate::colour::js_round;

/// Parses CSS hex (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`) and `rgb(...)` / `rgba(...)` strings
/// into unpremultiplied `(r, g, b, a)` bytes losslessly without rounding through premultiplication.
pub fn parse_css_rgba(value: &str) -> Option<(u8, u8, u8, u8)> {
    let s = value.trim();
    if let Some(inner) = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb(")).and_then(|rest| rest.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() != 3 && parts.len() != 4 {
            return None;
        }
        let r = parts[0].parse::<f64>().ok()?.round().clamp(0.0, 255.0) as u8;
        let g = parts[1].parse::<f64>().ok()?.round().clamp(0.0, 255.0) as u8;
        let b = parts[2].parse::<f64>().ok()?.round().clamp(0.0, 255.0) as u8;
        let a = if let Some(alpha_str) = parts.get(3) {
            let alpha = alpha_str.parse::<f64>().ok()?;
            if !alpha.is_finite() {
                return None;
            }
            (alpha.clamp(0.0, 1.0) * 255.0).round() as u8
        } else {
            255
        };
        return Some((r, g, b, a));
    }
    let hex = s.strip_prefix('#').unwrap_or(s);
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let hex_byte = |pair: &str| u8::from_str_radix(pair, 16).ok();
    match hex.len() {
        3 => Some((
            u8::from_str_radix(&hex[0..1], 16).ok()? * 17,
            u8::from_str_radix(&hex[1..2], 16).ok()? * 17,
            u8::from_str_radix(&hex[2..3], 16).ok()? * 17,
            255,
        )),
        4 => Some((
            u8::from_str_radix(&hex[0..1], 16).ok()? * 17,
            u8::from_str_radix(&hex[1..2], 16).ok()? * 17,
            u8::from_str_radix(&hex[2..3], 16).ok()? * 17,
            u8::from_str_radix(&hex[3..4], 16).ok()? * 17,
        )),
        6 => Some((hex_byte(&hex[0..2])?, hex_byte(&hex[2..4])?, hex_byte(&hex[4..6])?, 255)),
        8 => Some((hex_byte(&hex[0..2])?, hex_byte(&hex[2..4])?, hex_byte(&hex[4..6])?, hex_byte(&hex[6..8])?)),
        _ => None,
    }
}

/// Parses CSS hex / `rgb(...)` / `rgba(...)` strings into an egui `Color32`.
pub fn parse_css_color(value: &str) -> Option<Color32> {
    let (r, g, b, a) = parse_css_rgba(value)?;
    Some(Color32::from_rgba_unmultiplied(r, g, b, a))
}

/// Serializes a `Color32` back to `#rrggbb` (opaque) or `#rrggbbaa` (translucent) losslessly.
#[cfg(test)]
pub fn color_to_css(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    if a == 255 { format!("#{r:02x}{g:02x}{b:02x}") } else { format!("#{r:02x}{g:02x}{b:02x}{a:02x}") }
}

/// `hexToRgb`: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, or `rgb(...)`/`rgba(...)`; invalid is black.
pub fn hex_to_rgb(hex: &str) -> (u8, u8, u8) {
    parse_css_rgba(hex).map_or((0, 0, 0), |(r, g, b, _)| (r, g, b))
}

/// `rgbToHex`: each channel rounded and kept within 0–255, the alpha byte after when given.
pub fn rgb_to_hex(r: f64, g: f64, b: f64, alpha: Option<f64>) -> String {
    let byte = |v: f64| format!("{:02x}", js_round(v).clamp(0.0, 255.0) as u8);
    let base = format!("#{}{}{}", byte(r), byte(g), byte(b));
    match alpha {
        Some(a) => base + &byte(a),
        None => base,
    }
}

pub fn hex_to_hsb(hex: &str) -> Hsb {
    let (r8, g8, b8) = hex_to_rgb(hex);
    let (r, g, b) = (f64::from(r8) / 255.0, f64::from(g8) / 255.0, f64::from(b8) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let mut h = 0.0;
    if d != 0.0 {
        h = if max == r {
            60.0 * (((g - b) / d) % 6.0)
        } else if max == g {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        };
    }
    Hsb { h: if h < 0.0 { h + 360.0 } else { h }, s: if max == 0.0 { 0.0 } else { d / max }, b: max }
}

pub fn hsb_to_hex(c: Hsb, alpha: Option<f64>) -> String {
    let hn = (((c.h % 360.0) + 360.0) % 360.0) / 60.0;
    let (sn, vn) = (c.s.clamp(0.0, 1.0), c.b.clamp(0.0, 1.0));
    let chroma = vn * sn;
    let x = chroma * (1.0 - ((hn % 2.0) - 1.0).abs());
    let m = vn - chroma;
    let (r, g, b) = match hn.floor() as i32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    rgb_to_hex((r + m) * 255.0, (g + m) * 255.0, (b + m) * 255.0, alpha)
}

fn mix_hex(a: &str, b: &str, t: f64) -> String {
    let ((ar, ag, ab), (br, bg, bb)) = (hex_to_rgb(a), hex_to_rgb(b));
    let mix = |x: u8, y: u8| f64::from(x) + (f64::from(y) - f64::from(x)) * t;
    rgb_to_hex(mix(ar, br), mix(ag, bg), mix(ab, bb), None)
}

/// WCAG 2 relative luminance.
fn luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

fn contrast(a: &str, b: &str) -> f64 {
    contrast_rgb(hex_to_rgb(a), hex_to_rgb(b))
}

fn contrast_rgb(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

const LIGHT_INK: &str = "#f5f5f7";
const DARK_INK: [(&str, &str); 3] = [("text", "#141416"), ("secondary", "#3c3c42"), ("muted", "#4a4a50")];

/// `inkFor`: the light or dark ink that reads better on `bg`.
pub fn ink_for(bg: &str) -> &'static str {
    if contrast(LIGHT_INK, bg) >= contrast(DARK_INK[0].1, bg) { LIGHT_INK } else { DARK_INK[0].1 }
}

const CHROME_KEYS: [&str; 16] = [
    "canvas",
    "panel",
    "chrome",
    "control",
    "hover",
    "selected",
    "border",
    "grid",
    "ruler",
    "major",
    "overview",
    "alternateRow",
    "activeRow",
    "group",
    "volume",
    "barLine",
];

type Table = [(&'static str, &'static str); 25];

const OBSIDIAN: Table = [
    ("canvas", "#0e0e10"),
    ("panel", "#151517"),
    ("chrome", "#1c1c1f"),
    ("control", "#242428"),
    ("hover", "#303036"),
    ("selected", "#3a3a41"),
    ("border", "#2b2b30"),
    ("grid", "#1a1a1d"),
    ("ruler", "#08080a"),
    ("major", "#34343a"),
    ("overview", "#151517"),
    ("alternateRow", "#151517"),
    ("activeRow", "#26262a"),
    ("group", "#1c1c1f"),
    ("volume", "#0e0e10"),
    ("barLine", "#44444c"),
    ("text", "#f5f5f7"),
    ("secondary", "#c7c7cc"),
    ("muted", "#98989f"),
    ("accent", "#5ac8fa"),
    ("focus", "#8ee0ff"),
    ("cycle", "#ffd60a"),
    ("locator", "#8e8e96"),
    ("reverse", "#ff453a"),
    ("loop", "#5ac8fa14"),
];

const GREY: Table = [
    ("canvas", "#383838"),
    ("panel", "#383838"),
    ("chrome", "#494949"),
    ("control", "#4d4d4d"),
    ("hover", "#5a5a5a"),
    ("selected", "#656565"),
    ("border", "#171a1c"),
    ("grid", "#424242"),
    ("ruler", "#2e2e2e"),
    ("major", "#5e5e5e"),
    ("overview", "#2b2b2b"),
    ("alternateRow", "#424242"),
    ("activeRow", "#515151"),
    ("group", "#424242"),
    ("volume", "#2e2e2e"),
    ("barLine", "#5e5e5e"),
    ("text", "#edf0f1"),
    ("secondary", "#c1c7cc"),
    ("muted", "#bdbdbd"),
    ("accent", "#287ac3"),
    ("focus", "#5ca8ee"),
    ("cycle", "#2f6fd0"),
    ("locator", "#8e8e93"),
    ("reverse", "#ff453a"),
    ("loop", "#2f6fd024"),
];

const DARK_SCHEME: Table = [
    ("canvas", "#111113"),
    ("panel", "#1b1b1e"),
    ("chrome", "#27272b"),
    ("control", "#27272b"),
    ("hover", "#333338"),
    ("selected", "#3e3e44"),
    ("border", "#333338"),
    ("grid", "#242427"),
    ("ruler", "#27272b"),
    ("major", "#414147"),
    ("overview", "#1b1b1e"),
    ("alternateRow", "#18181b"),
    ("activeRow", "#2a2a30"),
    ("group", "#27272b"),
    ("volume", "#111113"),
    ("barLine", "#414147"),
    ("text", "#f4f4f6"),
    ("secondary", "#b8b8c0"),
    ("muted", "#9999a2"),
    ("accent", "#0787f8"),
    ("focus", "#5cb2ff"),
    ("cycle", "#2f6fd0"),
    ("locator", "#8e8e93"),
    ("reverse", "#ff453a"),
    ("loop", "#0787f824"),
];

const SLATE: Table = [
    ("canvas", "#13161b"),
    ("panel", "#272c35"),
    ("chrome", "#2e343f"),
    ("control", "#3c4553"),
    ("hover", "#46505e"),
    ("selected", "#505b6a"),
    ("border", "#363d48"),
    ("grid", "#1f232a"),
    ("ruler", "#232831"),
    ("major", "#434c5a"),
    ("overview", "#1f232a"),
    ("alternateRow", "#1c2027"),
    ("activeRow", "#2c313b"),
    ("group", "#2a3039"),
    ("volume", "#13161b"),
    ("barLine", "#6f7b8c"),
    ("text", "#f4f4f6"),
    ("secondary", "#a9b4c2"),
    ("muted", "#93a0b1"),
    ("accent", "#3d9bff"),
    ("focus", "#7cbcff"),
    ("cycle", "#2fbf4a"),
    ("locator", "#8e8e93"),
    ("reverse", "#ff453a"),
    ("loop", "#2fbf4a24"),
];

/// `SCHEMES`: id, name and swatch, in the picker's order.
pub const SCHEMES: [(&str, &str, &str); 6] = [
    ("obsidian", "Obsidian (Default)", "#1c1c1f"),
    ("grey", "Grey", "#515151"),
    ("dark", "Dark", "#27272b"),
    ("blue-grey", "Blue-grey dark", "#273137"),
    ("teal", "Teal dark", "#284c5a"),
    ("slate", "Slate", "#2c313b"),
];

fn table(t: &Table) -> Resolved {
    t.iter().map(|(k, v)| (*k, (*v).to_string())).collect()
}

/// `tintDarkPalette`: the near-grey chrome keys take `hue` and `sat`, brightened by `lift`.
fn tint_dark(base: &Table, hue: f64, sat: f64, lift: f64) -> Resolved {
    let mut out = table(base);
    for key in CHROME_KEYS {
        let c = hex_to_hsb(&out[key]);
        if c.s < 0.14 {
            out.insert(key, hsb_to_hex(Hsb { h: hue, s: sat, b: (c.b + lift).min(1.0) }, None));
        }
    }
    out
}

/// `basePalette`: an unknown id is Obsidian.
pub fn base_palette(scheme: &str) -> Resolved {
    match scheme {
        "grey" => table(&GREY),
        "dark" => table(&DARK_SCHEME),
        "blue-grey" => tint_dark(&DARK_SCHEME, 202.0, 0.29, 0.05),
        "teal" => tint_dark(&DARK_SCHEME, 197.0, 0.56, 0.18),
        "slate" => table(&SLATE),
        _ => table(&OBSIDIAN),
    }
}

/// One Custom Colors row (`COLOR_ROWS`).
pub struct Row {
    pub id: &'static str,
    pub group: &'static str,
    pub label: &'static str,
    pub main_key: &'static str,
    pub has_hue: bool,
    pub no_brightness: bool,
    /// Whether the native app draws with what the row changes.
    pub native: bool,
}

const fn row(id: &'static str, group: &'static str, label: &'static str, main_key: &'static str, has_hue: bool, no_brightness: bool, native: bool) -> Row {
    Row { id, group, label, main_key, has_hue, no_brightness, native }
}

pub const COLOR_ROWS: [Row; 9] = [
    row("scheme", "Custom Colors", "User Color Scheme", "panel", true, true, true),
    row("accent", "Custom Colors", "Accent Color", "accent", true, false, true),
    row("gridBg", "Grid Colors", "Background", "canvas", false, false, true),
    row("gridLines", "Grid Colors", "Grid Lines", "barLine", true, false, true),
    row("gridCycle", "Grid Colors", "Cycle Region", "cycle", false, false, true),
    row("rulerBg", "Ruler Colors", "Background", "ruler", false, false, true),
    row("rulerInactive", "Ruler Colors", "Inactive Cycle", "locator", true, false, true),
    row("rulerActive", "Ruler Colors", "Active Cycle", "cycle", true, false, true),
    row("rulerReverse", "Ruler Colors", "Reverse Cycle (also error text)", "reverse", true, false, true),
];

/// `rowStartHsb`: a row turned on starts from its scheme's colour.
pub fn row_start_hsb(row: &Row, scheme: &str) -> Hsb {
    hex_to_hsb(base_palette(scheme).get(row.main_key).map_or("#383838", String::as_str))
}

/// `resolvePalette`: the scheme with the Custom Colors rows on top.
pub fn resolve_palette(config: &ColorConfig) -> Resolved {
    let mut base = base_palette(&config.scheme);
    let rows = &config.rows;
    let scheme_hue = rows.get("scheme").map_or_else(|| hex_to_hsb(&base["panel"]).h, |s| s.h);
    let tinted = |c: &Hsb| Hsb { h: scheme_hue, s: c.s, b: c.b };

    // The User Color Scheme tints hue and saturation only; brightness stays the scheme's.
    if let Some(sc) = rows.get("scheme") {
        for key in CHROME_KEYS {
            let b = hex_to_hsb(&base[key]).b;
            base.insert(key, hsb_to_hex(Hsb { h: sc.h, s: sc.s, b }, None));
        }
    }

    // Keep a scheme's hand-tuned inks while they read on its panel; a bright panel takes dark ink.
    if ink_for(&base["panel"]) != LIGHT_INK {
        for (k, v) in DARK_INK {
            base.insert(k, v.into());
        }
    } else if contrast(&base["text"], &base["panel"]) < 4.5 {
        base.insert("text", LIGHT_INK.into());
    }

    if let Some(a) = rows.get("accent") {
        base.insert("accent", hsb_to_hex(*a, None));
        base.insert("focus", hsb_to_hex(Hsb { h: a.h, s: (a.s * 0.7).max(0.0), b: (a.b + 0.15).min(1.0) }, None));
    }

    if let Some(g) = rows.get("gridBg") {
        let bg = tinted(g);
        let canvas = hsb_to_hex(bg, None);
        base.insert("alternateRow", hsb_to_hex(Hsb { b: (bg.b + 0.03).min(1.0), ..bg }, None));
        base.insert("activeRow", hsb_to_hex(Hsb { b: (bg.b + 0.09).min(1.0), ..bg }, None));
        base.insert("volume", canvas.clone());
        base.insert("canvas", canvas);
    }

    let lines = if let Some(l) = rows.get("gridLines") {
        let line = hsb_to_hex(*l, None);
        base.insert("barLine", line.clone());
        Some(line)
    } else if config.scheme == "obsidian" && !rows.contains_key("scheme") && !rows.contains_key("gridBg") {
        base.insert("gridSub", "rgba(255,255,255,.04)".into());
        base.insert("gridBeat", "rgba(255,255,255,.07)".into());
        base.insert("gridBar", "rgba(255,255,255,.26)".into());
        None
    } else {
        Some(base["barLine"].clone())
    };
    if let Some(line) = lines {
        base.insert("gridBeat", mix_hex(&line, &base["canvas"], 0.45));
        base.insert("gridSub", mix_hex(&line, &base["canvas"], 0.72));
        if rows.contains_key("gridLines") {
            base.insert("grid", base["gridSub"].clone());
        }
        base.insert("gridBar", line);
    }

    if let Some(c) = rows.get("gridCycle") {
        base.insert("loop", hsb_to_hex(tinted(c), Some(64.0)));
    }
    if let Some(c) = rows.get("rulerBg") {
        base.insert("ruler", hsb_to_hex(tinted(c), None));
    }
    for (id, key) in [("rulerInactive", "locator"), ("rulerActive", "cycle"), ("rulerReverse", "reverse")] {
        if let Some(c) = rows.get(id) {
            base.insert(key, hsb_to_hex(*c, None));
        }
    }

    base.insert("rulerBar", ink_for(&base["ruler"]).into());
    base.insert("playhead", ink_for(&base["canvas"]).into());
    base
}

/// The native palette for `config`. The `gridBg` row changes only the timeline surfaces, so
/// everything else is resolved without it.
pub fn native_palette(config: &ColorConfig) -> Palette {
    let r = resolve_palette(config);
    let chrome_r = if config.rows.contains_key("gridBg") {
        let mut chrome_cfg = config.clone();
        chrome_cfg.rows.remove("gridBg");
        Some(resolve_palette(&chrome_cfg))
    } else {
        None
    };
    let chrome_src = chrome_r.as_ref().unwrap_or(&r);
    let c = |src: &Resolved, key: &str, fallback: Color32| src.get(key).and_then(|value| parse_css_color(value)).unwrap_or(fallback);
    let mut palette = Palette {
        canvas: c(chrome_src, "canvas", DARK.canvas),
        panel: c(chrome_src, "panel", DARK.panel),
        chrome: c(chrome_src, "chrome", DARK.chrome),
        control: c(chrome_src, "control", DARK.control),
        hover: c(chrome_src, "hover", DARK.hover),
        selected: c(chrome_src, "selected", DARK.selected),
        border: c(chrome_src, "border", DARK.border),
        grid: c(chrome_src, "grid", DARK.grid),
        grid_bg: c(&r, "canvas", DARK.grid_bg),
        major: c(chrome_src, "major", DARK.major),
        ruler: c(chrome_src, "ruler", DARK.ruler),
        ruler_bar: c(chrome_src, "rulerBar", DARK.ruler_bar),
        alternate_row: c(&r, "alternateRow", DARK.alternate_row),
        active_row: c(&r, "activeRow", DARK.active_row),
        group: c(chrome_src, "group", DARK.group),
        volume: c(&r, "volume", DARK.volume),
        overview: c(chrome_src, "overview", DARK.overview),
        grid_sub: c(&r, "gridSub", DARK.grid_sub),
        grid_beat: c(&r, "gridBeat", DARK.grid_beat),
        grid_bar: c(&r, "gridBar", DARK.grid_bar),
        song_grid_sub: c(chrome_src, "gridSub", DARK.song_grid_sub),
        song_grid_beat: c(chrome_src, "gridBeat", DARK.song_grid_beat),
        song_grid_bar: c(chrome_src, "gridBar", DARK.song_grid_bar),
        playhead: c(&r, "playhead", DARK.playhead),
        text: c(chrome_src, "text", DARK.text),
        secondary: c(chrome_src, "secondary", DARK.secondary),
        muted: c(chrome_src, "muted", DARK.muted),
        accent: c(chrome_src, "accent", DARK.accent),
        focus: c(chrome_src, "focus", DARK.focus),
        error: c(chrome_src, "reverse", DARK.error),
        locator: c(&r, "locator", DARK.locator),
        cycle: c(&r, "cycle", DARK.cycle),
        reverse: c(&r, "reverse", DARK.reverse),
        cycle_tint: c(&r, "loop", DARK.cycle_tint),
        ..DARK
    };
    // A custom Accent stays the fill the user picked; its ink is black or white, whichever reads
    // better, and the hover fill moves away from that ink so the label stays readable.
    if config.rows.contains_key("accent") {
        let accent = palette.accent;
        palette.accent_ink = if contrast32(Color32::BLACK, accent) >= contrast32(Color32::WHITE, accent) { Color32::BLACK } else { Color32::WHITE };
        palette.focus = accent.lerp_to_gamma(if palette.accent_ink == Color32::BLACK { Color32::WHITE } else { Color32::BLACK }, 0.15);
    }
    // In every scheme you can read an error and the side text, and see what is switched off or
    // not ticked. The ruler keeps the picked red. Obsidian meets all four as it is.
    palette.error = text_on(palette.error, palette.chrome);
    palette.muted = text_on(palette.muted, palette.toolbar_bg());
    palette.disabled = lifted(palette.disabled, palette.control, 3.0);
    palette.outline = lifted(palette.outline, palette.chrome, 3.0);
    palette
}

/// WCAG contrast of two opaque colors.
pub(crate) fn contrast32(a: Color32, b: Color32) -> f64 {
    contrast_rgb((a.r(), a.g(), a.b()), (b.r(), b.g(), b.b()))
}

/// `fg` as text on `bg`: moved toward `bg`'s ink just far enough to read at 4.5:1.
pub(crate) fn text_on(fg: Color32, bg: Color32) -> Color32 {
    lifted(fg, bg, 4.5)
}

/// `fg` moved toward `bg`'s ink just far enough for a contrast of `least` on `bg`.
pub(crate) fn lifted(fg: Color32, bg: Color32, least: f64) -> Color32 {
    let (light, dark) = (Color32::from_rgb(0xf5, 0xf5, 0xf7), Color32::from_rgb(0x14, 0x14, 0x16));
    let ink = if contrast32(light, bg) >= contrast32(dark, bg) { light } else { dark };
    let mix = |t: f64| {
        let part = |x: u8, y: u8| js_round(f64::from(x) + (f64::from(y) - f64::from(x)) * t) as u8;
        Color32::from_rgb(part(fg.r(), ink.r()), part(fg.g(), ink.g()), part(fg.b(), ink.b()))
    };
    (0..=20).map(|step| mix(f64::from(step) / 20.0)).find(|c| contrast32(*c, bg) >= least).unwrap_or(ink)
}

/// The first of `inks` that reads at 4.5:1 on `bg`, else the one with the most contrast.
pub(crate) fn readable_ink(bg: Color32, inks: &[Color32]) -> Color32 {
    let score = |c: Color32| contrast32(c, bg);
    inks.iter().copied().find(|c| score(*c) >= 4.5).or_else(|| inks.iter().copied().max_by(|a, b| score(*a).total_cmp(&score(*b)))).unwrap_or(bg)
}

fn sanitize_config(mut config: ColorConfig) -> ColorConfig {
    if !SCHEMES.iter().any(|s| s.0 == config.scheme) {
        config.scheme = obsidian();
    }
    config.rows.retain(|k, v| COLOR_ROWS.iter().any(|r| r.id == k) && v.h.is_finite() && v.s.is_finite() && v.b.is_finite());
    for hsb in config.rows.values_mut() {
        hsb.h = hsb.h.rem_euclid(360.0);
        hsb.s = hsb.s.clamp(0.0, 1.0);
        hsb.b = hsb.b.clamp(0.0, 1.0);
    }
    config
}

/// Reads the persisted colour scheme from `<data_root>/colour-scheme.json`, defaulting to Obsidian.
pub fn read_in(data_root: &std::path::Path) -> ColorConfig {
    let file = data_root.join("colour-scheme.json");
    let config = std::fs::read_to_string(file).ok().and_then(|s| serde_json::from_str::<ColorConfig>(&s).ok()).unwrap_or_default();
    sanitize_config(config)
}

/// Persists `config` atomically to `<data_root>/colour-scheme.json` via `safe_write`.
pub fn write_in(data_root: &std::path::Path, config: &ColorConfig) -> Result<(), String> {
    let clean = sanitize_config(config.clone());
    std::fs::create_dir_all(data_root).map_err(|e| e.to_string())?;
    let json = serde_json::to_vec_pretty(&clean).map_err(|e| e.to_string())?;
    dawsu_foundation::safe_write::write_new(&data_root.join("colour-scheme.json"), &json).map_err(|e| e.to_string())
}

/// Applies `config`'s palette immediately to `ctx`, then persists it into `data_root`.
/// The palette applies even when the save fails; the save error is returned.
pub fn apply_in(ctx: &egui::Context, data_root: &std::path::Path, config: &ColorConfig) -> Result<(), String> {
    crate::theme::set_palette(ctx, native_palette(config));
    write_in(data_root, config)
}

/// A theme to share: what the Colors tab holds, under a name of its own.
#[derive(Serialize, Deserialize)]
struct ThemeFile {
    /// The format's version, so that a newer theme is refused and not half read.
    dawsu_theme: u32,
    #[serde(flatten)]
    colors: ColorConfig,
}

const THEME_VERSION: u32 = 1;

/// Writes `config` as a theme file for others.
fn save_theme(path: &std::path::Path, config: &ColorConfig) -> Result<(), String> {
    let file = ThemeFile { dawsu_theme: THEME_VERSION, colors: sanitize_config(config.clone()) };
    let json = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    dawsu_foundation::safe_write::write_new(path, &json).map_err(|e| e.to_string())
}

/// Reads a theme file. Colors that make no sense are left out, as in the saved settings.
fn load_theme(path: &std::path::Path) -> Result<ColorConfig, String> {
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 64 * 1024 {
        return Err("This is not a dawsu! theme.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    // Some editors put a byte order mark in front of the text.
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| "This is not a dawsu! theme.")?;
    match value["dawsu_theme"].as_u64() {
        Some(version) if version > u64::from(THEME_VERSION) => return Err("This theme needs a newer dawsu!.".into()),
        None | Some(0) => return Err("This is not a dawsu! theme.".into()),
        Some(_) => {}
    }
    let file: ThemeFile = serde_json::from_value(value).map_err(|_| "This is not a dawsu! theme.")?;
    Ok(sanitize_config(file.colors))
}

/// The colors that "Back to my colors" brings back.
#[derive(Clone, Default)]
struct EarlierColors(Vec<ColorConfig>);

impl EarlierColors {
    fn load(&mut self, now: &ColorConfig, _theme: &ColorConfig) {
        self.0 = vec![now.clone()];
    }

    fn back(&mut self) -> Option<ColorConfig> {
        self.0.pop()
    }
}

/// The buttons to share the colors as a file, and to get the own ones back after loading one.
fn theme_buttons(ui: &mut egui::Ui, config: &ColorConfig) -> Option<ColorConfig> {
    let before = egui::Id::unique("colors-before-theme");
    let mut next = None;
    ui.horizontal(|ui| {
        let dialog = || rfd::FileDialog::new().add_filter("dawsu! theme", &["dawsutheme"]);
        if ui.button("Save theme…").on_hover_text("Saves these colors as a file that others can load").clicked()
            && let Some(path) = dialog().set_title("Save theme").set_file_name("My theme.dawsutheme").save_file()
        {
            match save_theme(&path, config) {
                Ok(()) => theme_toast("success", "Theme saved", path.display().to_string()),
                Err(why) => theme_toast("error", "Theme not saved", why),
            }
        }
        if ui.button("Load theme…").on_hover_text("Uses the colors of a theme file").clicked()
            && let Some(path) = dialog().set_title("Load theme").pick_file()
        {
            match load_theme(&path) {
                Ok(theme) => {
                    ui.data_mut(|d| d.get_temp_mut_or_default::<EarlierColors>(before).load(config, &theme));
                    next = Some(theme);
                }
                Err(why) => theme_toast("error", "Theme not loaded", why),
            }
        }
        if ui.data(|d| d.get_temp::<EarlierColors>(before)).is_some_and(|earlier| !earlier.0.is_empty())
            && ui.button("Back to my colors").on_hover_text("The colors you had before you loaded the theme").clicked()
        {
            next = ui.data_mut(|d| d.get_temp_mut_or_default::<EarlierColors>(before).back());
        }
    });
    next
}

fn theme_toast(tone: &'static str, title: &str, body: String) {
    crate::toasts::show(crate::toasts::Input { tone, title: title.into(), body, ..Default::default() });
}

/// `readColorConfig`: the saved choice in the default data folder, Obsidian when missing/unreadable.
pub fn read() -> ColorConfig {
    read_in(&dawsu_application::data_folder())
}

fn swatch(css: &str) -> Color32 {
    parse_css_color(css).unwrap_or(Color32::BLACK)
}

/// `shownRowHex`: the colour a row's swatch shows, none while the row is off.
fn shown_row_hex(row: &Row, config: &ColorConfig) -> Option<String> {
    let hsb = *config.rows.get(row.id)?;
    Some(if row.no_brightness {
        hsb_to_hex(Hsb { b: row_start_hsb(row, &config.scheme).b, ..hsb }, None)
    } else if row.has_hue {
        hsb_to_hex(hsb, None)
    } else {
        let hue = config.rows.get("scheme").map_or_else(|| hex_to_hsb(&base_palette(&config.scheme)["panel"]).h, |s| s.h);
        hsb_to_hex(Hsb { h: hue, ..hsb }, None)
    })
}

/// The Colours tab: the scheme swatches, then each Custom Colors row with its sliders.
/// Returns the new choice when one changed.
pub fn tab(ui: &mut egui::Ui, config: &ColorConfig, expanded: &mut Option<&'static str>) -> Option<ColorConfig> {
    let mut next = None;
    ui.label(RichText::new("Default Color Schemes").strong());
    ui.horizontal(|ui| {
        for (id, name, hex) in SCHEMES {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(34.0, 24.0), egui::Sense::click());
            let active = config.scheme == id;
            let p = crate::theme::palette();
            ui.painter().rect_filled(rect.shrink(3.0), crate::theme::RADIUS_SMALL, swatch(hex));
            let ring = if active {
                egui::Stroke::new(2.0, p.accent)
            } else if response.hovered() {
                egui::Stroke::new(1.0, p.text)
            } else {
                egui::Stroke::new(1.0, p.border)
            };
            ui.painter().rect_stroke(rect.shrink(1.0), crate::theme::RADIUS_SMALL, ring, egui::StrokeKind::Inside);
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, name));
            if response.on_hover_text(name).clicked() && !active {
                next = Some(ColorConfig { scheme: id.into(), ..config.clone() });
            }
        }
    });
    ui.label(
        RichText::new("Changes show immediately across the editor and timeline. Press Defaults to restore Obsidian.")
            .small()
            .color(crate::theme::palette().secondary),
    );
    if let Some(theme) = theme_buttons(ui, config) {
        next = Some(theme);
    }
    for group in ["Custom Colors", "Grid Colors", "Ruler Colors"] {
        ui.add_space(8.0);
        ui.label(RichText::new(group).strong());
        for row in COLOR_ROWS.iter().filter(|r| r.group == group) {
            let mut enabled = config.rows.contains_key(row.id);
            crate::controls::enabled_ui(ui, row.native, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let check = crate::chrome::switch_row(ui, &mut enabled, row.label, true);
                    let check = if row.native { check } else { check.on_disabled_hover_text("The native app does not draw this color yet.") };
                    if check.changed() {
                        let mut rows = config.rows.clone();
                        if enabled {
                            rows.insert(row.id.into(), row_start_hsb(row, &config.scheme));
                        } else {
                            rows.remove(row.id);
                            if *expanded == Some(row.id) {
                                *expanded = None;
                            }
                        }
                        next = Some(ColorConfig { rows, ..config.clone() });
                    }
                    let hex = shown_row_hex(row, config);
                    let fill = hex.as_deref().map_or(Color32::TRANSPARENT, swatch);
                    let arrow_ink = hex.as_deref().map_or(crate::theme::palette().text, |h| swatch(ink_for(h)));
                    let button = egui::Button::new(crate::controls::arrow(crate::controls::Way::Down, arrow_ink)).fill(fill).min_size(egui::vec2(44.0, 18.0));
                    let button = crate::controls::add_enabled(ui, enabled, button);
                    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, format!("Edit {}", row.label)));
                    if button.clicked() {
                        *expanded = if *expanded == Some(row.id) { None } else { Some(row.id) };
                    }
                });
            });
            if enabled && *expanded == Some(row.id) {
                let mut current = config.rows.get(row.id).copied().unwrap_or_else(|| row_start_hsb(row, &config.scheme));
                let mut changed = false;
                ui.indent(row.id, |ui| {
                    let mut slider = |ui: &mut egui::Ui, label: &str, value: &mut f64, max: f64, scale: f64| {
                        let mut shown = js_round(*value * scale);
                        ui.horizontal(|ui| {
                            ui.add_sized([72.0, 18.0], egui::Label::new(label));
                            if crate::controls::slider(ui, &mut shown, 0.0..=max, |s| s.step_by(1.0).fixed_decimals(0)).changed() {
                                *value = shown / scale;
                                changed = true;
                            }
                        });
                    };
                    if row.has_hue {
                        slider(ui, "Hue", &mut current.h, 360.0, 1.0);
                    }
                    slider(ui, "Saturation", &mut current.s, 100.0, 100.0);
                    if !row.no_brightness {
                        slider(ui, "Brightness", &mut current.b, 100.0, 100.0);
                    }
                });
                if changed {
                    let mut rows = config.rows.clone();
                    rows.insert(row.id.into(), current);
                    next = Some(ColorConfig { rows, ..config.clone() });
                }
            }
        }
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn hsb_of(v: &Value) -> Hsb {
        serde_json::from_value(v.clone()).unwrap()
    }

    /// Recorded with Node from Tauri's `theme.js` (`cases/theme.json`).
    #[test]
    fn the_schemes_equal_the_recorded_js() {
        let cases: Value = serde_json::from_str(include_str!("cases/theme.json")).unwrap();
        for case in cases["hsb"].as_array().unwrap() {
            assert_eq!(hex_to_hsb(case[0].as_str().unwrap()), hsb_of(&case[1]), "{case}");
        }
        for case in cases["hsbHex"].as_array().unwrap() {
            assert_eq!(hsb_to_hex(hsb_of(&case[0]), case[1].as_f64()), case[2].as_str().unwrap(), "{case}");
        }
        for case in cases["ink"].as_array().unwrap() {
            assert_eq!(ink_for(case[0].as_str().unwrap()), case[1].as_str().unwrap(), "{case}");
        }
        for case in cases["resolved"].as_array().unwrap() {
            let config: ColorConfig = serde_json::from_value(case[0].clone()).unwrap();
            let got: BTreeMap<String, String> = resolve_palette(&config).into_iter().map(|(k, v)| (k.to_string(), v)).collect();
            let want: BTreeMap<String, String> = serde_json::from_value(case[1].clone()).unwrap();
            assert_eq!(got, want, "{}", case[0]);
        }
        for case in cases["rowStart"].as_array().unwrap() {
            let row = COLOR_ROWS.iter().find(|r| r.id == case[0].as_str().unwrap()).unwrap();
            assert_eq!(row_start_hsb(row, case[1].as_str().unwrap()), hsb_of(&case[2]), "{case}");
        }
        let swatches: Vec<(String, String, String)> = serde_json::from_value(cases["swatches"].clone()).unwrap();
        assert_eq!(swatches, SCHEMES.map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string())));
    }

    #[test]
    fn a_theme_file_brings_the_colors_over_and_other_files_are_refused() {
        let scratch = dawsu_test_support::Scratch::new("theme-file");
        let mut mine = ColorConfig { scheme: "slate".into(), rows: BTreeMap::new() };
        mine.rows.insert("accent".into(), Hsb { h: 300.0, s: 0.5, b: 0.9 });
        let path = scratch.path("Night.dawsutheme");
        save_theme(&path, &mine).unwrap();
        assert_eq!(load_theme(&path).unwrap(), mine);

        let load = |text: &str| {
            std::fs::write(&path, text).unwrap();
            load_theme(&path)
        };
        let odd = load(r#"{"dawsu_theme":1,"scheme":"no such scheme","rows":{"accent":{"h":720.5,"s":3,"b":0.5},"unknown":{"h":1,"s":1}}}"#).unwrap();
        assert_eq!((odd.scheme.as_str(), odd.rows.len(), odd.rows["accent"].s), ("obsidian", 1, 1.0));
        assert_eq!(load(r#"{"dawsu_theme":2,"scheme":"slate"}"#), Err("This theme needs a newer dawsu!.".into()));
        assert_eq!(load("\u{feff}{\"dawsu_theme\":1,\"scheme\":\"slate\"}").unwrap().scheme, "slate", "an editor may add a byte order mark");
        for other in
            ["", "{}", r#"{"dawsu_theme":0,"scheme":"slate"}"#, r#"{"scheme":"slate","rows":{}}"#, r#"{"dawsu_theme":1,"rows":7}"#, " ".repeat(70_000).as_str()]
        {
            assert_eq!(load(other), Err("This is not a dawsu! theme.".into()));
        }
    }

    fn colors(scheme: &str) -> ColorConfig {
        ColorConfig { scheme: scheme.into(), ..Default::default() }
    }

    #[test]
    fn back_to_my_colors_brings_the_own_colors_back_after_two_themes() {
        let (own, a, b) = (colors("obsidian"), colors("slate"), colors("teal"));
        let mut earlier = EarlierColors::default();
        earlier.load(&own, &a);
        earlier.load(&a, &b);
        assert_eq!(earlier.back(), Some(own));
        assert_eq!(earlier.back(), None, "nothing left");
    }

    #[test]
    fn back_to_my_colors_also_keeps_a_theme_that_was_changed_by_hand() {
        let (own, a, b) = (colors("obsidian"), colors("slate"), colors("teal"));
        let mut changed = a.clone();
        changed.rows.insert("accent".into(), Hsb { h: 300.0, s: 0.5, b: 0.9 });
        let mut earlier = EarlierColors::default();
        earlier.load(&own, &a);
        earlier.load(&changed, &b);
        assert_eq!(earlier.back(), Some(changed));
        assert_eq!(earlier.back(), Some(own), "the own colors are one step further back");
        assert_eq!(earlier.back(), None, "nothing left");
    }

    fn css(c: Color32) -> String {
        format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
    }

    /// A dark custom Accent keeps the picked fill and still gets readable ink, on hover too;
    /// drawn as text on the panel it reads at 4.5:1.
    #[test]
    fn a_dark_custom_accent_gets_readable_ink_and_text() {
        for (scheme, _, _) in SCHEMES {
            for b in [0.05, 0.2, 0.35, 0.6, 0.8, 1.0] {
                let picked = Hsb { h: 220.0, s: 0.9, b };
                let mut config = ColorConfig { scheme: scheme.into(), ..ColorConfig::default() };
                config.rows.insert("accent".into(), picked);
                let p = native_palette(&config);
                assert_eq!(css(p.accent), hsb_to_hex(picked, None), "{scheme} b={b}: the fill is the picked color");
                let (black, white) = (contrast32(Color32::BLACK, p.accent), contrast32(Color32::WHITE, p.accent));
                assert_eq!(p.accent_ink, if black >= white { Color32::BLACK } else { Color32::WHITE }, "{scheme} b={b}: the better of black and white");
                assert!(contrast32(p.accent_ink, p.accent) >= 4.5, "{scheme} b={b}: ink {:?} on {:?}", p.accent_ink, p.accent);
                assert!(contrast32(p.accent_ink, p.focus) >= 4.5, "{scheme} b={b}: hover ink {:?} on {:?}", p.accent_ink, p.focus);
                assert!(contrast32(p.accent_ink, p.focus) >= contrast32(p.accent_ink, p.accent), "{scheme} b={b}: hover moves away from the ink");
                let text = text_on(p.accent, p.panel);
                assert!(contrast32(text, p.panel) >= 4.5, "{scheme} b={b}: accent text {text:?} on panel {:?}", p.panel);
            }
        }
    }

    /// The Reverse Cycle row also sets the error text: a dark pick still reads on the panel.
    #[test]
    fn a_dark_custom_reverse_keeps_error_text_readable() {
        for (scheme, _, _) in SCHEMES {
            let mut config = ColorConfig { scheme: scheme.into(), ..ColorConfig::default() };
            config.rows.insert("rulerReverse".into(), Hsb { h: 0.0, s: 1.0, b: 0.2 });
            let p = native_palette(&config);
            assert!(contrast(&css(p.error), &css(p.panel)) >= 4.5, "{scheme}: error {:?} on panel {:?}", p.error, p.panel);
            assert_eq!(css(p.reverse), hsb_to_hex(Hsb { h: 0.0, s: 1.0, b: 0.2 }, None), "the ruler keeps the picked color");
        }
    }

    /// Built-in schemes without custom rows keep their hand-tuned accent and its ink. Error text,
    /// side text and what is switched off read in each of them.
    #[test]
    fn built_in_schemes_keep_their_accent_and_show_errors_and_what_is_off() {
        for (scheme, _, _) in SCHEMES {
            let config = ColorConfig { scheme: scheme.into(), ..ColorConfig::default() };
            let p = native_palette(&config);
            assert_eq!(p.accent_ink, DARK.accent_ink, "{scheme}");
            assert_eq!(Some(p.accent), parse_css_color(&resolve_palette(&config)["accent"]), "{scheme}");
            assert_eq!(Some(p.reverse), parse_css_color(&resolve_palette(&config)["reverse"]), "{scheme}: the ruler keeps its red");
            for (what, ink, back, least) in [
                ("error text", p.error, p.panel, 4.5),
                ("error text on a card", p.error, p.chrome, 4.5),
                ("side text", p.muted, p.panel, 4.5),
                ("side text on a card", p.muted, p.chrome, 4.5),
                ("side text on the toolbar", p.muted, p.toolbar_bg(), 4.5),
                ("a switched-off button", p.disabled, p.control, 3.0),
                ("the outline of an empty box", p.outline, p.panel, 3.0),
                ("the outline of an empty box on a bar", p.outline, p.chrome, 3.0),
            ] {
                assert!(contrast32(ink, back) >= least, "{scheme}: {what} has {:.2}:1", contrast32(ink, back));
            }
            assert!(contrast32(p.disabled, p.control) < contrast32(p.muted, p.control), "{scheme}: switched off stays the weakest");
        }
    }

    /// The default choice draws exactly the tokens.css palette the app drew before schemes.
    #[test]
    fn obsidian_is_the_palette_the_app_had() {
        assert_eq!(native_palette(&ColorConfig::default()), DARK);
    }

    #[test]
    fn parse_css_color_handles_hex_and_rgba_losslessly() {
        assert_eq!(parse_css_color("#5ac8fa"), Some(Color32::from_rgb(0x5a, 0xc8, 0xfa)));
        assert_eq!(parse_css_color("#fff"), Some(Color32::from_rgb(255, 255, 255)));
        assert_eq!(parse_css_color("#5ac8fa80"), Some(Color32::from_rgba_unmultiplied(0x5a, 0xc8, 0xfa, 0x80)));
        assert_eq!(parse_css_color("rgba(255,255,255,.04)"), Some(Color32::from_rgba_unmultiplied(255, 255, 255, 10)));
        assert_eq!(parse_css_color("rgba(255,255,255,.07)"), Some(Color32::from_rgba_unmultiplied(255, 255, 255, 18)));
        assert_eq!(parse_css_color("rgba(255,255,255,.26)"), Some(Color32::from_rgba_unmultiplied(255, 255, 255, 66)));
        assert_eq!(parse_css_color("rgb(35, 40, 49)"), Some(Color32::from_rgb(35, 40, 49)));
        assert_eq!(parse_css_color("not-a-color"), None);
        // Lossless round-trip for opaque & translucent colors.
        for c in
            [Color32::from_rgb(0x23, 0x28, 0x31), Color32::from_rgba_unmultiplied(0x5a, 0xc8, 0xfa, 0x40), Color32::from_rgba_unmultiplied(255, 255, 255, 66)]
        {
            let css = color_to_css(c);
            assert_eq!(parse_css_color(&css), Some(c), "css={css}");
        }
    }

    #[test]
    fn color_config_persists_losslessly_and_populates_all_schemes() {
        let scratch = dawsu_test_support::Scratch::new("schemes-roundtrip");
        let mut cfg = ColorConfig { scheme: "slate".into(), rows: BTreeMap::new() };
        cfg.rows.insert("accent".into(), Hsb { h: 195.0, s: 0.72, b: 0.91 });
        cfg.rows.insert("rulerBg".into(), Hsb { h: 210.0, s: 0.35, b: 0.18 });
        let dir = scratch.path("data");
        write_in(&dir, &cfg).unwrap();
        let reloaded = read_in(&dir);
        assert_eq!(reloaded, cfg);

        for (id, _, _) in SCHEMES {
            let pal = native_palette(&ColorConfig { scheme: id.into(), rows: BTreeMap::new() });
            assert_ne!(pal.ruler, Color32::BLACK, "{id} ruler must parse cleanly");
            assert_ne!(pal.grid_bar, Color32::TRANSPARENT, "{id} grid_bar must parse cleanly");
            assert_ne!(pal.alternate_row, Color32::BLACK, "{id} alternate_row must parse cleanly");
        }
    }

    #[test]
    fn grid_bg_override_changes_grid_without_altering_chrome_canvas() {
        let base = native_palette(&ColorConfig::default());
        let base_visuals = crate::theme::visuals_for(&base);

        // Pure white (#ffffff) and mid-grey/purple (#808295): neither may alter chrome surfaces,
        // Song bar grid lines, UI inks, or egui Preferences widget visuals.
        for (label, hsb) in [("pure white", Hsb { h: 0.0, s: 0.0, b: 1.0 }), ("mid-grey/purple", hex_to_hsb("#808295"))] {
            let mut cfg = ColorConfig::default();
            cfg.rows.insert("gridBg".into(), hsb);
            let custom = native_palette(&cfg);
            assert_ne!(custom.grid_bg, base.grid_bg, "{label}: gridBg must update timeline lane grid background");
            assert_ne!(custom.alternate_row, base.alternate_row, "{label}: alternate_row should track gridBg");
            assert_ne!(custom.active_row, base.active_row, "{label}: active_row should track gridBg");
            assert_eq!(custom.canvas, base.canvas, "{label}: gridBg must not alter chrome canvas");
            assert_eq!(custom.panel, base.panel, "{label}: gridBg must not alter panel");
            assert_eq!(custom.chrome, base.chrome, "{label}: gridBg must not alter chrome");
            assert_eq!(custom.control, base.control, "{label}: gridBg must not alter control");
            assert_eq!(custom.hover, base.hover, "{label}: gridBg must not alter hover");
            assert_eq!(custom.selected, base.selected, "{label}: gridBg must not alter selected");
            assert_eq!(custom.border, base.border, "{label}: gridBg must not alter border");
            assert_eq!(custom.grid, base.grid, "{label}: gridBg must not alter chrome grid/faint_bg");
            assert_eq!(custom.overview, base.overview, "{label}: gridBg must not alter overview");
            assert_eq!(custom.song_grid_sub, base.song_grid_sub, "{label}: gridBg must not bleach Song bar grid lines");
            assert_eq!(custom.song_grid_beat, base.song_grid_beat, "{label}: gridBg must not bleach Song bar beat lines");
            assert_eq!(custom.song_grid_bar, base.song_grid_bar, "{label}: gridBg must not alter Song bar lines");
            assert_eq!(custom.text, base.text, "{label}: gridBg must not flip chrome text ink");
            assert_eq!(custom.secondary, base.secondary, "{label}: gridBg must not flip secondary ink");
            assert_eq!(custom.muted, base.muted, "{label}: gridBg must not flip muted ink");
            assert_eq!(crate::theme::visuals_for(&custom), base_visuals, "{label}: Preferences/chrome egui Visuals must stay identical when gridBg changes");
        }

        // Combined with custom gridLines + pure white gridBg: chrome `grid` (`faint_bg_color` in
        // Preferences > Shortcuts) and Song bar grid lines stay blended against dark chrome canvas.
        let mut lines_only = ColorConfig::default();
        lines_only.rows.insert("gridLines".into(), Hsb { h: 195.0, s: 0.7, b: 0.8 });
        let lines_pal = native_palette(&lines_only);
        let mut both = lines_only.clone();
        both.rows.insert("gridBg".into(), Hsb { h: 0.0, s: 0.0, b: 1.0 });
        let both_pal = native_palette(&both);
        assert_eq!(both_pal.grid, lines_pal.grid, "bright gridBg must not whiten chrome faint_bg_color when gridLines is set");
        assert_eq!(both_pal.song_grid_sub, lines_pal.song_grid_sub);
        assert_eq!(both_pal.song_grid_beat, lines_pal.song_grid_beat);
        assert_eq!(both_pal.song_grid_bar, lines_pal.song_grid_bar);
        assert_eq!(crate::theme::visuals_for(&both_pal), crate::theme::visuals_for(&lines_pal));
    }
}
