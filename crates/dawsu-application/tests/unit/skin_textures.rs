use super::*;
use dawsu_test_support::Scratch;

/// Needs an installed osu!lazer. Without one, as on GitHub, it returns early and checks nothing.
#[test]
fn extracts_every_legacy_skin_png_from_local_lazer() {
    let Some(path) = find_lazer_resources() else {
        return;
    };
    let bytes = std::fs::read(&path).expect("read osu.Game.Resources.dll");
    let extracted = extract_legacy_pngs(&bytes).expect("parse .NET metadata and extract PNGs");
    for &(_, key) in WANTED_CLASSIC_RESOURCES {
        let png = extracted.get(key).unwrap_or_else(|| panic!("missing {key}"));
        assert!(png.starts_with(PNG_MAGIC), "{key} does not start with PNG magic bytes");
    }
}

#[test]
fn skin_ini_non_ascii_6_byte_key_does_not_panic_and_traversal_prefix_is_blocked() {
    let scratch = Scratch::new("skin-escape");
    let base = scratch.dir();
    let skin_dir = base.join("my-skin");
    std::fs::create_dir_all(&skin_dir).expect("create skin dir");

    // Secret sibling file outside the skin directory that a ../ HitCirclePrefix must never read.
    std::fs::write(base.join("escape-0.png"), b"SECRET_OUTSIDE_BYTES").expect("write outside");
    std::fs::write(skin_dir.join("hitcircle.png"), b"CIRCLE_OK").expect("write hitcircle");
    std::fs::write(skin_dir.join("default-0.png"), b"DEFAULT_ZERO").expect("write default-0");

    // "名前" is 6 UTF-8 bytes; raw key[..5] panics without an ASCII/byte-slice guard.
    // HitCirclePrefix tries to escape up into `base`.
    std::fs::write(skin_dir.join("skin.ini"), "[General]\n名前: 255,0,0\nHitCirclePrefix: ../escape\nCombo1: 10,20,30\n").expect("write skin.ini");

    let loaded = load_skin_from_dir_raw(&skin_dir).expect("load skin without panic");
    assert_eq!(loaded.combo_colours, vec!["#0a141e".to_string()]);
    assert_eq!(
        loaded.digits[0].as_deref(),
        Some(b"DEFAULT_ZERO".as_slice()),
        "traversal HitCirclePrefix must be rejected and fall back to default-0.png inside skin_dir"
    );
}

#[test]
fn skin_ini_valid_nested_subfolder_prefix_still_loads() {
    let scratch = Scratch::new("skin-nested");
    let skin_dir = scratch.path("my-skin");
    std::fs::create_dir_all(skin_dir.join("fonts")).expect("create nested dir");
    std::fs::write(skin_dir.join("hitcircle.png"), b"CIRCLE_OK").expect("write hitcircle");
    std::fs::write(skin_dir.join("fonts").join("num-0.png"), b"NESTED_ZERO").expect("write nested digit");
    std::fs::write(skin_dir.join("skin.ini"), "[Fonts]\nHitCirclePrefix: fonts\\num\n").expect("write skin.ini");

    let loaded = load_skin_from_dir_raw(&skin_dir).expect("load nested skin");
    assert_eq!(loaded.digits[0].as_deref(), Some(b"NESTED_ZERO".as_slice()));
}

#[test]
fn an_old_letter_in_skin_ini_keeps_the_other_lines() {
    let scratch = Scratch::new("skin-old-letter");
    std::fs::write(scratch.path("hitcircle.png"), b"CIRCLE_OK").expect("write hitcircle");
    std::fs::write(scratch.path("skin.ini"), b"[General]\nAuthor: Ren\xE9\n[Colours]\nCombo1: 1,2,3\n").expect("write skin.ini");
    assert_eq!(load_skin_from_dir_raw(scratch.dir()).expect("load skin").combo_colours, ["#010203"]);
}
