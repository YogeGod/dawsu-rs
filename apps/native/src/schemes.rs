//! Colour schemes (Preferences › Colours; ported from Tauri `ui/src/lib/theme.js` and
//! `parts/preferences/ColoursTab.svelte`): six built-in schemes, the nine Custom Colors rows on
//! top of them, and `resolvePalette`, which turns the choice into the palette the app draws with.
//! The choice is kept in `colour-scheme.json` in the data folder, in Tauri's `{scheme, rows}` shape.
//!
//! The native app takes the keys Tauri puts on its `--editor-*` CSS variables. The ruler and cycle
//! rows colour Tauri's timeline theme only; the native timeline draws no cycle region and its
//! ruler is the chrome colour, so those rows are shown greyed.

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

/// `hexToRgb`: `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` (the `#` optional); anything else is black.
pub fn hex_to_rgb(hex: &str) -> (u8, u8, u8) {
    let s = hex.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return (0, 0, 0);
    }
    let full = match s.len() {
        3 | 4 => s[..3].chars().flat_map(|c| [c, c]).collect::<String>(),
        6 | 8 => s[..6].to_string(),
        _ => return (0, 0, 0),
    };
    let n = u32::from_str_radix(&full, 16).unwrap_or(0);
    ((n >> 16) as u8, (n >> 8) as u8, n as u8)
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
fn luminance(hex: &str) -> f64 {
    let (r, g, b) = hex_to_rgb(hex);
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

fn contrast(a: &str, b: &str) -> f64 {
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
    "canvas", "panel", "chrome", "control", "hover", "selected", "border", "grid", "ruler", "major", "overview", "alternateRow", "activeRow", "group", "volume", "barLine",
];

type Table = [(&'static str, &'static str); 25];

const OBSIDIAN: Table = [
    ("canvas", "#0e0e10"), ("panel", "#151517"), ("chrome", "#1c1c1f"), ("control", "#242428"),
    ("hover", "#303036"), ("selected", "#3a3a41"), ("border", "#2b2b30"), ("grid", "#1a1a1d"),
    ("ruler", "#08080a"), ("major", "#34343a"), ("overview", "#151517"), ("alternateRow", "#151517"),
    ("activeRow", "#26262a"), ("group", "#1c1c1f"), ("volume", "#0e0e10"), ("barLine", "#44444c"),
    ("text", "#f5f5f7"), ("secondary", "#c7c7cc"), ("muted", "#98989f"), ("accent", "#5ac8fa"),
    ("focus", "#8ee0ff"), ("cycle", "#ffd60a"), ("locator", "#8e8e96"), ("reverse", "#ff453a"),
    ("loop", "#5ac8fa14"),
];

const GREY: Table = [
    ("canvas", "#383838"), ("panel", "#383838"), ("chrome", "#494949"), ("control", "#4d4d4d"),
    ("hover", "#5a5a5a"), ("selected", "#656565"), ("border", "#171a1c"), ("grid", "#424242"),
    ("ruler", "#2e2e2e"), ("major", "#5e5e5e"), ("overview", "#2b2b2b"), ("alternateRow", "#424242"),
    ("activeRow", "#515151"), ("group", "#424242"), ("volume", "#2e2e2e"), ("barLine", "#5e5e5e"),
    ("text", "#edf0f1"), ("secondary", "#c1c7cc"), ("muted", "#bdbdbd"), ("accent", "#287ac3"),
    ("focus", "#5ca8ee"), ("cycle", "#2f6fd0"), ("locator", "#8e8e93"), ("reverse", "#ff453a"),
    ("loop", "#2f6fd024"),
];

const DARK_SCHEME: Table = [
    ("canvas", "#111113"), ("panel", "#1b1b1e"), ("chrome", "#27272b"), ("control", "#27272b"),
    ("hover", "#333338"), ("selected", "#3e3e44"), ("border", "#333338"), ("grid", "#242427"),
    ("ruler", "#27272b"), ("major", "#414147"), ("overview", "#1b1b1e"), ("alternateRow", "#18181b"),
    ("activeRow", "#2a2a30"), ("group", "#27272b"), ("volume", "#111113"), ("barLine", "#414147"),
    ("text", "#f4f4f6"), ("secondary", "#b8b8c0"), ("muted", "#9999a2"), ("accent", "#0787f8"),
    ("focus", "#5cb2ff"), ("cycle", "#2f6fd0"), ("locator", "#8e8e93"), ("reverse", "#ff453a"),
    ("loop", "#0787f824"),
];

const SLATE: Table = [
    ("canvas", "#13161b"), ("panel", "#272c35"), ("chrome", "#2e343f"), ("control", "#3c4553"),
    ("hover", "#46505e"), ("selected", "#505b6a"), ("border", "#363d48"), ("grid", "#1f232a"),
    ("ruler", "#232831"), ("major", "#434c5a"), ("overview", "#1f232a"), ("alternateRow", "#1c2027"),
    ("activeRow", "#2c313b"), ("group", "#2a3039"), ("volume", "#13161b"), ("barLine", "#6f7b8c"),
    ("text", "#f4f4f6"), ("secondary", "#a9b4c2"), ("muted", "#93a0b1"), ("accent", "#3d9bff"),
    ("focus", "#7cbcff"), ("cycle", "#2fbf4a"), ("locator", "#8e8e93"), ("reverse", "#ff453a"),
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
    row("gridCycle", "Grid Colors", "Cycle Region", "cycle", false, false, false),
    row("rulerBg", "Ruler Colors", "Background", "ruler", false, false, false),
    row("rulerInactive", "Ruler Colors", "Inactive Cycle", "locator", true, false, false),
    row("rulerActive", "Ruler Colors", "Active Cycle", "cycle", true, false, false),
    row("rulerReverse", "Ruler Colors", "Reverse Cycle", "reverse", true, false, false),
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

/// The native palette for `config`: the keys Tauri sets on its `--editor-*` variables; the
/// rest (family colours, play, warning) stay as tokens.css has them.
pub fn native_palette(config: &ColorConfig) -> Palette {
    let r = resolve_palette(config);
    let c = |key: &str| {
        let (red, green, blue) = hex_to_rgb(&r[key]);
        Color32::from_rgb(red, green, blue)
    };
    Palette {
        canvas: c("canvas"),
        panel: c("panel"),
        chrome: c("chrome"),
        control: c("control"),
        hover: c("hover"),
        selected: c("selected"),
        border: c("border"),
        grid: c("grid"),
        major: c("major"),
        text: c("text"),
        secondary: c("secondary"),
        muted: c("muted"),
        accent: c("accent"),
        focus: c("focus"),
        error: c("reverse"),
        ..DARK
    }
}

fn path() -> std::path::PathBuf {
    dawsu_application::data_folder().join("colour-scheme.json")
}

/// `readColorConfig`: the saved choice, Obsidian when there is none or it does not read.
pub fn read() -> ColorConfig {
    let mut config = std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str::<ColorConfig>(&s).ok()).unwrap_or_default();
    if !SCHEMES.iter().any(|s| s.0 == config.scheme) {
        config.scheme = obsidian();
    }
    config
}

/// `updateColorConfig`: saves the choice (a failed write is ignored, as in Tauri) and draws with it.
pub fn apply(ctx: &egui::Context, config: &ColorConfig) {
    if let Ok(json) = serde_json::to_string(config) {
        let _ = dawsu_foundation::safe_write::write_new(&path(), json.as_bytes());
    }
    crate::theme::set_palette(ctx, native_palette(config));
}

fn swatch(hex: &str) -> Color32 {
    let (r, g, b) = hex_to_rgb(hex);
    Color32::from_rgb(r, g, b)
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
            ui.painter().rect_filled(rect.shrink(3.0), 4.0, swatch(hex));
            let ring = if active { egui::Stroke::new(2.0, p.accent) } else if response.hovered() { egui::Stroke::new(1.0, p.text) } else { egui::Stroke::new(1.0, p.border) };
            ui.painter().rect_stroke(rect.shrink(1.0), 5.0, ring, egui::StrokeKind::Inside);
            if response.on_hover_text(name).clicked() && !active {
                next = Some(ColorConfig { scheme: id.into(), ..config.clone() });
            }
        }
    });
    ui.label(RichText::new("Changes show immediately across the editor and timeline. Press Defaults to restore Obsidian.").small().color(crate::theme::palette().secondary));
    for group in ["Custom Colors", "Grid Colors", "Ruler Colors"] {
        ui.add_space(8.0);
        ui.label(RichText::new(group).strong());
        for row in COLOR_ROWS.iter().filter(|r| r.group == group) {
            let mut enabled = config.rows.contains_key(row.id);
            ui.add_enabled_ui(row.native, |ui| {
                ui.horizontal(|ui| {
                    let check = ui.checkbox(&mut enabled, row.label);
                    let check = if row.native { check } else { check.on_disabled_hover_text("The native timeline draws no cycle region or ruler colours yet.") };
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
                    let fill = shown_row_hex(row, config).map_or(Color32::TRANSPARENT, |h| swatch(&h));
                    let button = egui::Button::new(RichText::new("▾").small()).fill(fill).min_size(egui::vec2(44.0, 18.0));
                    if ui.add_enabled(enabled, button).clicked() {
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
                            if ui.add(egui::Slider::new(&mut shown, 0.0..=max).step_by(1.0).fixed_decimals(0)).changed() {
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

    /// The default choice draws exactly the tokens.css palette the app drew before schemes.
    #[test]
    fn obsidian_is_the_palette_the_app_had() {
        assert_eq!(native_palette(&ColorConfig::default()), DARK);
    }
}
