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
