use super::*;

/// A plain click in the roll does nothing in Select: the hint names the double-click and Draw.
#[test]
fn the_no_tracks_hint_names_draw_and_the_double_click() {
    assert_eq!(no_tracks_hint(Some("3")), "No keysound tracks yet. Add a track below, then double-click in the roll, or pick Draw (3), to place notes.");
}
