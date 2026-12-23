//! The map's color in the dark greys of the screens that show its picture. Only the hue moves: a
//! grey keeps its exact brightness, so text on it stays as readable as before.

use crate::theme::Palette;
use eframe::egui::{Color32, Rgba};

/// How strongly a grey takes the color, as a share of the most it could take without getting
/// lighter or darker.
const STRENGTH: f32 = 0.5;
/// A palette color with more color than this of its own (0 to 255 between its strongest and
/// weakest channel) is not a grey and stays.
const GREY: u8 = 16;

fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn linear(c: Color32) -> [f32; 3] {
    let c = Rgba::from(c);
    [c.r(), c.g(), c.b()]
}

/// `grey` with the hue of `tint`, `amount` 0 to 1 of the way.
pub(crate) fn shift(grey: Color32, tint: Color32, amount: f32) -> Color32 {
    let (min, max) = (grey.r().min(grey.g()).min(grey.b()), grey.r().max(grey.g()).max(grey.b()));
    if !grey.is_opaque() || max - min > GREY {
        return grey;
    }
    let (from, tint) = (linear(grey), linear(tint));
    let (bright, tint_bright) = (luminance(from), luminance(tint));
    // The tint without its brightness: adding any amount of it changes the hue alone.
    let hue = tint.map(|v| v - tint_bright);
    let strongest = hue.iter().fold(0.0f32, |a, v| a.max(v.abs()));
    if strongest < 1e-4 {
        return grey;
    }
    let k = STRENGTH * amount.clamp(0.0, 1.0) * bright / strongest;
    let out = [0, 1, 2].map(|i| (from[i] + k * hue[i]).clamp(0.0, 1.0));
    Rgba::from_rgb(out[0], out[1], out[2]).into()
}

/// `p` with its dark greys in the hue of `tint`. Text, lines over the grid and every signal color
/// stay as they are.
pub(crate) fn shifted(p: &Palette, tint: Color32, amount: f32) -> Palette {
    let s = |c: Color32| shift(c, tint, amount);
    Palette {
        canvas: s(p.canvas),
        panel: s(p.panel),
        chrome: s(p.chrome),
        control: s(p.control),
        hover: s(p.hover),
        border: s(p.border),
        grid: s(p.grid),
        grid_bg: s(p.grid_bg),
        ruler: s(p.ruler),
        alternate_row: s(p.alternate_row),
        active_row: s(p.active_row),
        group: s(p.group),
        volume: s(p.volume),
        overview: s(p.overview),
        ..*p
    }
}

/// The color a picture gives the screen: its average, where strong colors count for more than
/// greys. `None` for a picture without color.
pub(crate) fn of_picture(rgba: &[u8]) -> Option<Color32> {
    let (mut sum, mut weight) = ([0.0f64; 3], 0.0f64);
    // A few thousand pixels are plenty for one average.
    let step = (rgba.len() / 4 / 4096).max(1);
    for px in rgba.as_chunks::<4>().0.iter().step_by(step) {
        let (min, max) = (px[0].min(px[1]).min(px[2]), px[0].max(px[1]).max(px[2]));
        let w = f64::from(max - min) / 255.0;
        for i in 0..3 {
            sum[i] += f64::from(px[i]) * w;
        }
        weight += w;
    }
    let pixels = (rgba.len() / 4).div_ceil(step).max(1) as f64;
    (weight / pixels > 0.02).then(|| {
        let c = sum.map(|v| (v / weight).round() as u8);
        Color32::from_rgb(c[0], c[1], c[2])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TINTS: [Color32; 5] = [
        Color32::from_rgb(230, 60, 90),
        Color32::from_rgb(40, 120, 255),
        Color32::from_rgb(20, 200, 90),
        Color32::from_rgb(255, 170, 40),
        Color32::from_rgb(120, 40, 200),
    ];

    #[test]
    fn every_color_scheme_keeps_its_brightness() {
        for (scheme, ..) in crate::schemes::SCHEMES {
            let p = crate::schemes::native_palette(&crate::schemes::ColorConfig { scheme: scheme.to_string(), ..Default::default() });
            for tint in TINTS {
                let q = shifted(&p, tint, 1.0);
                for (what, a, b) in [
                    ("canvas", p.canvas, q.canvas),
                    ("panel", p.panel, q.panel),
                    ("chrome", p.chrome, q.chrome),
                    ("control", p.control, q.control),
                    ("hover", p.hover, q.hover),
                    ("ruler", p.ruler, q.ruler),
                    ("active row", p.active_row, q.active_row),
                ] {
                    let (a, b) = (luminance(linear(a)), luminance(linear(b)));
                    assert!((a - b).abs() < 0.01, "{scheme} {what} with {tint:?}: {a} became {b}");
                }
                assert_eq!((p.text, p.accent, p.error), (q.text, q.accent, q.error));
            }
        }
    }

    #[test]
    fn a_dark_grey_takes_the_hue() {
        let red = shift(crate::theme::DARK.panel, TINTS[0], 1.0);
        assert!(red.r() > red.g() && red.b() > red.g(), "{red:?}");
        assert_eq!(shift(crate::theme::DARK.panel, TINTS[0], 0.0), crate::theme::DARK.panel);
        assert_eq!(shift(crate::theme::DARK.panel, Color32::from_gray(90), 1.0), crate::theme::DARK.panel, "a grey picture changes nothing");
        assert_eq!(shift(crate::theme::DARK.accent, TINTS[0], 1.0), crate::theme::DARK.accent, "only greys move");
    }

    #[test]
    fn a_picture_gives_its_strong_color() {
        let mut rgba = [128, 128, 128, 255].repeat(300);
        rgba.extend([200, 40, 40, 255].repeat(100));
        assert_eq!(of_picture(&rgba), Some(Color32::from_rgb(200, 40, 40)), "the grey part has no say");
        assert_eq!(of_picture(&[90, 90, 90, 255].repeat(50)), None);
        assert_eq!(of_picture(&[]), None);
    }
}
