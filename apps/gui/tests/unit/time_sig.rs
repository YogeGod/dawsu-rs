use super::*;

/// The rules of Tauri's Apply: bar 1 or later, 1–32 beats, a unit of 1, 2, 4, 8 or 16.
#[test]
fn the_lines_read_as_tauri_s() {
    let sig = |bar, numerator, denominator| EditorTimeSignature { bar, numerator, denominator };
    assert_eq!(parse("33 7/8\n\n 1  4 / 4 "), Ok(vec![sig(33, 7, 8), sig(1, 4, 4)]));
    assert_eq!(parse(""), Ok(vec![]));
    for bad in ["0 4/4", "1 0/4", "1 33/4", "1 4/3", "1 4/32", "4/4", "1 4/4 x", "-1 4/4", "1.5 4/4", "4294967296 4/4"] {
        assert_eq!(parse(bad), Err(RULE), "{bad}");
    }
    assert_eq!(parse("4294967295 4/4"), Ok(vec![sig(4_294_967_295, 4, 4)]));
    assert_eq!(format(&[sig(33, 7, 8), sig(1, 4, 4)]), "33 7/8\n1 4/4");
}
