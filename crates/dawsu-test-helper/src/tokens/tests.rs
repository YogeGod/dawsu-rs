use super::*;

fn colour(css: &str, premultiplied: [u8; 4]) -> Colour {
    Colour { css: css.into(), premultiplied }
}

/// A small token set: the default palette differs from the live one, so the CSS shows which it uses.
pub(crate) fn sample() -> DesignTokens {
    let mut default_palette = BTreeMap::new();
    default_palette.insert("canvas".into(), colour("#0e0e10", [14, 14, 16, 255]));
    default_palette.insert("grid_sub".into(), colour("#ffffff0a", [10, 10, 10, 10]));
    default_palette.insert("accent".into(), colour("#5ac8fa", [90, 200, 250, 255]));
    let mut live_palette = default_palette.clone();
    live_palette.insert("accent".into(), colour("#ff00aa", [255, 0, 170, 255]));
    let stroke = |css: &str| Stroke { width: 1.0, colour: colour(css, [0, 0, 0, 255]) };
    let state = WidgetState {
        bg_fill: colour("#242428", [36, 36, 40, 255]),
        weak_bg_fill: colour("#242428", [36, 36, 40, 255]),
        bg_stroke: stroke("#2b2b30"),
        fg_stroke: stroke("#f5f5f7"),
        corner_radius: 6,
    };
    let mut widgets = BTreeMap::new();
    widgets.insert("inactive".into(), state.clone());
    widgets.insert("hovered".into(), WidgetState { bg_fill: colour("#303036", [48, 48, 54, 255]), bg_stroke: stroke("#8ee0ff"), ..state });
    let mut visuals = BTreeMap::new();
    visuals.insert("window_fill".into(), colour("#1c1c1f", [28, 28, 31, 255]));
    let mut text_styles = BTreeMap::new();
    text_styles.insert("body".into(), TextStyleToken { size: 13.0, family: "proportional".into() });
    text_styles.insert("monospace".into(), TextStyleToken { size: 12.0, family: "monospace".into() });
    DesignTokens {
        v: TOKENS_VERSION,
        made_ms: 1,
        pixels_per_point: 1.25,
        default_palette,
        live_palette,
        widgets,
        visuals,
        text_styles,
        spacing: Spacing { item_spacing: [8.0, 6.0], button_padding: [8.0, 4.0] },
        radii: Radii { widget: 6, window: 6, modal: 10 },
        modal: ModalTokens { backdrop: colour("#06080dae", [4, 5, 9, 174]), header_height: 48.0 },
        fonts: vec![
            FontToken { family: "Inter".into(), file: "Inter-Variable.ttf".into(), weights: vec![400, 500, 600], role: "proportional".into() },
            FontToken { family: "Roboto Mono".into(), file: "RobotoMono-Regular.ttf".into(), weights: vec![400], role: "monospace".into() },
        ],
    }
}

fn fonts() -> Vec<(&'static str, &'static [u8])> {
    vec![("Inter-Variable.ttf", b"inter-bytes"), ("RobotoMono-Regular.ttf", b"mono")]
}

#[test]
fn base64_matches_the_rfc_4648_vectors() {
    for (input, expected) in
        [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")]
    {
        assert_eq!(base64(input.as_bytes()), expected, "{input:?}");
    }
    assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+", "the two last alphabet letters");
}

#[test]
fn tokens_css_has_the_default_palette_sizes_and_fonts_as_data_uris() {
    let css = tokens_css(&sample(), &fonts()).unwrap();
    for line in [
        "--dawsu-canvas: #0e0e10;",
        "--dawsu-grid-sub: #ffffff0a;",
        "--dawsu-accent: #5ac8fa;",
        "--dawsu-widget-inactive-bg: #242428;",
        "--dawsu-widget-hovered-bg: #303036;",
        "--dawsu-widget-hovered-stroke: #8ee0ff;",
        "--dawsu-widget-inactive-fg: #f5f5f7;",
        "--dawsu-window-fill: #1c1c1f;",
        "--dawsu-text-body: 13px;",
        "--dawsu-text-monospace: 12px;",
        "--dawsu-item-spacing-x: 8px;",
        "--dawsu-item-spacing-y: 6px;",
        "--dawsu-button-padding-x: 8px;",
        "--dawsu-button-padding-y: 4px;",
        "--dawsu-radius: 6px;",
        "--dawsu-radius-window: 6px;",
        "--dawsu-radius-modal: 10px;",
        "--dawsu-modal-backdrop: #06080dae;",
        "--dawsu-modal-header-height: 48px;",
        "--dawsu-pixels-per-point: 1.25;",
        "--dawsu-font-ui: \"Inter\", sans-serif;",
        "--dawsu-font-mono: \"Roboto Mono\", monospace;",
    ] {
        assert!(css.contains(line), "missing {line}\n{css}");
    }
    assert!(!css.contains("#ff00aa"), "mockups use the default palette, never the live one");
    let inter = format!("src: url(data:font/ttf;base64,{}) format(\"truetype\");", base64(b"inter-bytes"));
    assert!(css.contains(&inter), "Inter is embedded\n{css}");
    assert!(css.contains("font-weight: 400 600;"), "the variable Inter covers 400 to 600 in one face");
    assert!(css.contains(&format!("url(data:font/ttf;base64,{})", base64(b"mono"))));
    assert_eq!(css.matches("@font-face").count(), 2, "one face per font file");
    assert!(!css.contains("http://") && !css.contains("https://"), "no network URL");
    assert!(!css.contains("file:"), "no file URL");
}

#[test]
fn tokens_css_refuses_a_font_it_does_not_have() {
    let only_inter: Vec<(&str, &[u8])> = vec![("Inter-Variable.ttf", b"x")];
    let err = tokens_css(&sample(), &only_inter).unwrap_err();
    assert!(err.contains("RobotoMono-Regular.ttf"), "{err}");
}

#[test]
fn tokens_round_trip_through_json() {
    let tokens = sample();
    let json = serde_json::to_string(&tokens).unwrap();
    let back: DesignTokens = serde_json::from_str(&json).unwrap();
    assert_eq!(back, tokens);
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    value["v"] = serde_json::json!(TOKENS_VERSION + 1);
    assert!(read_tokens(value.to_string().as_bytes()).is_err(), "an unknown version is refused");
    assert_eq!(read_tokens(json.as_bytes()).unwrap(), tokens);
}

/// The skill's mockup template: no network URL, a CSP that blocks the network, the tokens CSS
/// beside it, and the places the skill fills.
#[test]
fn the_mockup_template_names_no_network_url() {
    let template = include_str!("../../../../.agents/skills/test-helper/mockup-template.html");
    assert_eq!(find_network_url(template), None);
    assert!(template.contains("default-src 'none'"), "a CSP blocks every load not allowed by name");
    assert!(template.contains(&format!("href=\"{CSS_FILE}\"")), "links the tokens CSS in the same folder");
    for place in ["{{TITLE}}", "{{MOCKUP}}", "{{IDEA_ID}}"] {
        assert_eq!(template.matches(place).count(), 1, "{place}");
    }
}

#[test]
fn network_urls_are_found_and_plain_text_is_not() {
    assert_eq!(find_network_url("<a href=\"https://x\">"), Some("https://"));
    assert_eq!(find_network_url("<img src=\"HTTP://x\">"), Some("http://"));
    assert_eq!(find_network_url("<script src=\"//cdn.example/x.js\">"), Some("\"//"));
    assert_eq!(find_network_url("a { background: url(//x/y.png) }"), Some("(//"));
    assert_eq!(find_network_url("<meta http-equiv=\"Content-Security-Policy\"> url(data:font/ttf;base64,aHR0cA//+)"), None);
}
