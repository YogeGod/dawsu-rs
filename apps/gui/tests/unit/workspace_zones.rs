use super::*;

#[test]
fn right_zone_tab_parses_and_falls_back_to_media() {
    assert_eq!(RightZoneTab::from_pref("media"), RightZoneTab::Media);
    assert_eq!(RightZoneTab::from_pref("history"), RightZoneTab::History);
    assert_eq!(RightZoneTab::from_pref("bookmarks"), RightZoneTab::Bookmarks);
    assert_eq!(RightZoneTab::from_pref("difficulty"), RightZoneTab::Difficulty);
    assert_eq!(RightZoneTab::from_pref("unknown"), RightZoneTab::Media);
}

#[test]
fn hover_zone_attributes_left_inspector_and_right_zone_tabs_accurately() {
    let left = Rect::from_min_max(Pos2::new(0.0, 95.0), Pos2::new(264.0, 868.0));
    let right = Rect::from_min_max(Pos2::new(1332.0, 95.0), Pos2::new(1600.0, 868.0));
    let rects = ZoneRects { left_inspector: Some(left), right_zone: Some(right) };
    assert_eq!(hover_zone(Some(Pos2::new(100.0, 200.0)), None, rects, RightZoneTab::Media), "inspector");
    assert_eq!(hover_zone(Some(Pos2::new(1400.0, 200.0)), None, rects, RightZoneTab::Media), "browser");
    assert_eq!(hover_zone(Some(Pos2::new(1400.0, 200.0)), None, rects, RightZoneTab::History), "inspector");
    assert_eq!(hover_zone(Some(Pos2::new(1400.0, 200.0)), None, rects, RightZoneTab::Bookmarks), "inspector");
    assert_eq!(hover_zone(Some(Pos2::new(1400.0, 200.0)), None, rects, RightZoneTab::Difficulty), "inspector");
    assert_eq!(hover_zone(Some(Pos2::new(700.0, 200.0)), None, rects, RightZoneTab::Media), "timeline");
    assert_eq!(hover_zone(None, None, rects, RightZoneTab::Media), "");
}
