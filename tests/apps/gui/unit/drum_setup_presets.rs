use super::size_label;

#[test]
fn sizes_read_plainly() {
    assert_eq!(size_label(0), "0 KB");
    assert_eq!(size_label(1), "1 KB");
    assert_eq!(size_label(1500), "2 KB");
    assert_eq!(size_label(5 * 1024 * 1024 + 200_000), "5.2 MB");
}
