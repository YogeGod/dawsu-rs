use super::*;

#[test]
fn formats_compact_duration() {
    assert_eq!(format_compact_duration(0.0), "0.00s");
    assert_eq!(format_compact_duration(420.0), "0.42s");
    assert_eq!(format_compact_duration(1_250.0), "1.25s");
    assert_eq!(format_compact_duration(12_340.0), "12.3s");
}

#[test]
fn formats_dates_as_utc_days() {
    assert_eq!(format_date(0), "—");
    assert_eq!(format_date(1_709_337_600_000), "2024-03-02");
    assert_eq!(format_date(951_782_400_000), "2000-02-29");
}
