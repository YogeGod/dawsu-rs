use super::*;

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
        ("editor_grid_ink", d.editor_grid_ink),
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
    assert_eq!(fields.len(), 45, "Palette has 45 fields");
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
    assert_eq!(tokens.live_palette.len(), 45);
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
