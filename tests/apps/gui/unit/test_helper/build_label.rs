use super::*;

#[test]
fn rebuilds_with_the_same_dirty_commit_have_distinct_titles() {
    let stamp = "2026-12-20 12:01:03 +01:00";
    let first = format_title("0123abcd-dirty", stamp, Some("25"));
    let next = format_title("0123abcd-dirty", stamp, Some("26"));
    assert_ne!(first, next);
    assert_eq!(next, format!("dawsu! TEST #26 · {stamp} · 0123abcd-dirty · v{VERSION}"));
    let local = format_title("unknown", "File 2026-12-20 11:01:03 UTC", None);
    assert_eq!(local, format!("dawsu! TEST · File 2026-12-20 11:01:03 UTC · local · v{VERSION}"));
}
