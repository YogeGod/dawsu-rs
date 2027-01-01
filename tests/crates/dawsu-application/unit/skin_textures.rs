use super::*;
use dawsu_test_support::Scratch;

#[test]
fn a_skin_with_odd_lines_loads_and_never_reads_outside_its_folder() {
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

    // A folder inside the skin is fine.
    let skin_dir = base.join("nested-skin");
    std::fs::create_dir_all(skin_dir.join("fonts")).expect("create nested dir");
    std::fs::write(skin_dir.join("hitcircle.png"), b"CIRCLE_OK").expect("write hitcircle");
    std::fs::write(skin_dir.join("fonts").join("num-0.png"), b"NESTED_ZERO").expect("write nested digit");
    std::fs::write(skin_dir.join("skin.ini"), "[Fonts]\nHitCirclePrefix: fonts\\num\n").expect("write skin.ini");

    let loaded = load_skin_from_dir_raw(&skin_dir).expect("load nested skin");
    assert_eq!(loaded.digits[0].as_deref(), Some(b"NESTED_ZERO".as_slice()));

    // A letter that is no UTF-8 costs only its own line.
    let old = base.join("old-skin");
    std::fs::create_dir_all(&old).expect("create skin dir");
    std::fs::write(old.join("hitcircle.png"), b"CIRCLE_OK").expect("write hitcircle");
    std::fs::write(old.join("skin.ini"), b"[General]\nAuthor: Ren\xE9\n[Colours]\nCombo1: 1,2,3\n").expect("write skin.ini");
    assert_eq!(load_skin_from_dir_raw(&old).expect("load skin").combo_colours, ["#010203"]);
}
