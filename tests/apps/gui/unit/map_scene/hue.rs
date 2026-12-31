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
