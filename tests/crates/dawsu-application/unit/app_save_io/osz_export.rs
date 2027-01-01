use super::*;

#[test]
fn sanitize_stem_strips_invalid_chars_and_rejects_reserved_names() {
    assert_eq!(sanitize_stem("A:B*C?D<E>F\"G/H\\I|J...").as_deref(), Some("ABCDEFGHIJ"));
    assert_eq!(sanitize_stem("   ...  "), None);
    assert_eq!(sanitize_stem("CON"), None);
    assert_eq!(sanitize_stem("lpt1.txt"), None);
    assert_eq!(sanitize_stem("console"), Some("console".into()));
}
