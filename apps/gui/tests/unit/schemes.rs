use super::*;
use serde_json::Value;

fn hsb_of(v: &Value) -> Hsb {
    serde_json::from_value(v.clone()).unwrap()
}

/// Recorded with Node from Tauri's `theme.js` (`cases/theme.json`).
#[test]
fn the_schemes_equal_the_recorded_js() {
    let cases: Value = serde_json::from_str(include_str!("../../src/cases/theme.json")).unwrap();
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
