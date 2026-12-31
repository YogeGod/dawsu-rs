use super::*;

#[test]
fn sanitize_stem_strips_invalid_chars_and_rejects_reserved_names() {
    assert_eq!(sanitize_stem("A:B*C?D<E>F\"G/H\\I|J...").as_deref(), Some("ABCDEFGHIJ"));
    assert_eq!(sanitize_stem("   ...  "), None);
    assert_eq!(sanitize_stem("CON"), None);
    assert_eq!(sanitize_stem("lpt1.txt"), None);
    assert_eq!(sanitize_stem("console"), Some("console".into()));
}

#[test]
fn format_byte_size_formats_human_units() {
    assert_eq!(format_byte_size(512), "512 B");
    assert_eq!(format_byte_size(2048), "2.0 KB");
    assert_eq!(format_byte_size(3 * 1024 * 1024), "3.0 MB");
}
