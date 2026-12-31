use super::*;

#[test]
fn nested_palette_overrides_restore_each_scope() {
    let original = palette();
    let outer = Palette { panel: Color32::RED, ..original };
    let inner = Palette { panel: Color32::BLUE, ..original };
    let ctx = egui::Context::default();
    with_palette(outer, || {
        with_palette(inner, || {
            apply_visuals(&ctx);
            assert_eq!(ctx.global_style().visuals.panel_fill, inner.panel);
        });
        assert_eq!(palette(), outer);
    });
    assert_eq!(palette(), original);
}

/// Samples of the values recorded from the original: `volumePalette` in ui/src/editor/helpers.js,
/// run with Node for every volume 0 to 100 (2026-11-29). Volumes outside 0..=100 clamp, as
/// `limit` does there.
#[test]
fn volume_colours_match_the_js_palette_at_every_volume() {
    const JS: [(i32, [u8; 3]); 9] = [
        (0, [58, 108, 240]),
        (1, [59, 107, 239]),
        (25, [106, 90, 228]),
        (49, [152, 72, 216]),
        (50, [154, 72, 216]),
        (51, [155, 71, 212]),
        (75, [195, 65, 137]),
        (99, [234, 58, 61]),
        (100, [236, 58, 58]),
    ];
    for (volume, [r, g, b]) in JS {
        assert_eq!(volume_colour(volume), Color32::from_rgb(r, g, b), "volume {volume}");
    }
    assert_eq!(volume_colour(-5), volume_colour(0));
    assert_eq!(volume_colour(140), volume_colour(100));
}
