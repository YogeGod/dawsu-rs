//! Contrast ratios and readable foreground colours.

use crate::colour::js_round;
use egui::Color32;

/// WCAG 2 relative luminance.
fn luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

pub fn contrast_rgb(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// WCAG contrast of two opaque colors.
pub fn contrast32(a: Color32, b: Color32) -> f64 {
    contrast_rgb((a.r(), a.g(), a.b()), (b.r(), b.g(), b.b()))
}

/// `fg` as text on `bg`: moved toward `bg`'s ink just far enough to read at 4.5:1.
pub fn text_on(fg: Color32, bg: Color32) -> Color32 {
    lifted(fg, bg, 4.5)
}

/// `fg` moved toward `bg`'s ink just far enough for a contrast of `least` on `bg`.
pub fn lifted(fg: Color32, bg: Color32, least: f64) -> Color32 {
    let (light, dark) = (Color32::from_rgb(0xf5, 0xf5, 0xf7), Color32::from_rgb(0x14, 0x14, 0x16));
    let ink = if contrast32(light, bg) >= contrast32(dark, bg) { light } else { dark };
    let mix = |t: f64| {
        let part = |x: u8, y: u8| js_round(f64::from(x) + (f64::from(y) - f64::from(x)) * t) as u8;
        Color32::from_rgb(part(fg.r(), ink.r()), part(fg.g(), ink.g()), part(fg.b(), ink.b()))
    };
    (0..=20).map(|step| mix(f64::from(step) / 20.0)).find(|c| contrast32(*c, bg) >= least).unwrap_or(ink)
}

/// The first of `inks` that reads at 4.5:1 on `bg`, else the one with the most contrast.
pub fn readable_ink(bg: Color32, inks: &[Color32]) -> Color32 {
    let score = |c: Color32| contrast32(c, bg);
    inks.iter().copied().find(|c| score(*c) >= 4.5).or_else(|| inks.iter().copied().max_by(|a, b| score(*a).total_cmp(&score(*b)))).unwrap_or(bg)
}
