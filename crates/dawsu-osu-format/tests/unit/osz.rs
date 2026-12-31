use super::*;

#[test]
fn entry_names_normalize_legacy_question_marks_and_reject_unsafe_paths() {
    assert_eq!(entry_path("sb\\bg.png").as_deref(), Some("sb/bg.png"));
    assert_eq!(entry_path("a?b").as_deref(), Some("a_b"));
    for bad in ["", "a/", "/a", "\\a", "a/../b", "./a", "con.wav", "LPT9", "com1.txt", "a.", "a ", "a*b", "a\u{1}b"] {
        assert_eq!(entry_path(bad), None, "{bad:?}");
    }
    assert!(entry_path("COMPUTER.wav").is_some() && entry_path("console.osu").is_some());
    assert_eq!(folder_name(Path::new("x/Hello..osz")), "Hello");
    assert_eq!(folder_name(Path::new("nul.osz")), "Imported beatmap");
    assert_eq!(folder_name(Path::new("a|b.osz")), "a_b");
}
