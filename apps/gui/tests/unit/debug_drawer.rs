use super::*;

#[test]
fn theme_ron_roundtrips_edited_palette_tokens() {
    let mut custom = theme::DARK;
    custom.canvas = Color32::from_rgb(0x11, 0x12, 0x13);
    custom.accent = Color32::from_rgb(0xaa, 0xbb, 0xcc);
    custom.border = Color32::from_rgb(0x3f, 0x3f, 0x48);
    let ron = serialize_theme_ron(&custom);
    let parsed = parse_theme_ron(&ron, theme::DARK);
    assert_eq!(parsed.canvas, custom.canvas);
    assert_eq!(parsed.accent, custom.accent);
    assert_eq!(parsed.border, custom.border);
    assert_eq!(parsed.text, custom.text);
}

#[test]
fn parse_theme_ron_ignores_non_ascii_six_byte_values_without_panicking() {
    let malformed = "(\n  canvas: \"音楽\",\n  accent: \"#123456\",\n)\n";
    let parsed = parse_theme_ron(malformed, theme::DARK);
    assert_eq!(parsed.canvas, theme::DARK.canvas);
    assert_eq!(parsed.accent, Color32::from_rgb(0x12, 0x34, 0x56));
}
