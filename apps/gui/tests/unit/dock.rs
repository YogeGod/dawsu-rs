use super::*;
use serde_json::Value;

#[test]
fn the_dock_helpers_equal_the_recorded_js() {
    let c: Value = serde_json::from_str(include_str!("../../src/cases/inspector-dock.json")).unwrap();
    let strings = |v: &Value| -> Vec<String> { v.as_array().map(|a| a.iter().map(|x| x.as_str().unwrap().to_string()).collect()).unwrap_or_default() };
    let ids: Vec<&str> = Section::ALL.iter().map(|s| s.id()).collect();
    for x in c["normalize"].as_array().unwrap() {
        assert_eq!(normalize_order(&strings(&x[0]), &ids), strings(&x[1]), "{x}");
    }
    let abcd: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
    for x in c["reorder"].as_array().unwrap() {
        assert_eq!(reorder_ids(&abcd, &x[0].as_str().unwrap().to_string(), x[1].as_f64().unwrap()), strings(&x[2]), "{x}");
    }
    for x in c["drop"].as_array().unwrap() {
        let rects: Vec<(f32, f32)> = x[0].as_array().unwrap().iter().map(|r| (r[0].as_f64().unwrap() as f32, r[1].as_f64().unwrap() as f32)).collect();
        assert_eq!(drop_index(&rects, x[1].as_f64().unwrap() as f32, x[2].as_u64().unwrap() as usize) as u64, x[3].as_u64().unwrap(), "{x}");
    }
    for x in c["detach"].as_array().unwrap() {
        assert_eq!(should_detach(x[0].as_f64().unwrap() as f32, Some((1000.0, 1260.0))), x[1].as_bool().unwrap(), "{x}");
    }
    assert!(!should_detach(500.0, None));
    for x in c["clamp"].as_array().unwrap() {
        let a: Vec<f64> = x[0].as_array().unwrap().iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect();
        let got = clamp_floating(a[0], a[1], a[2], (a[4], a[5]));
        assert_eq!(got, (x[1]["left"].as_f64().unwrap(), x[1]["top"].as_f64().unwrap()), "{x}");
    }
    assert_eq!((c["margin"].as_f64().unwrap() as f32, c["threshold"].as_f64().unwrap() as f32), (DETACH_MARGIN, DRAG_THRESHOLD));
}

#[test]
fn legacy_five_section_order_filters_cleanly_to_left_inspector_sections() {
    let legacy_saved = ["inspector-difficulty", "inspector-bookmarks", "inspector-history", "inspector-lane", "inspector-selection"].map(String::from);
    let ids: Vec<&str> = Section::ALL.iter().map(|s| s.id()).collect();
    let order: Vec<Section> = normalize_order(&legacy_saved, &ids).iter().filter_map(|id| Section::of(id)).collect();
    let mut dock = Dock { order: Some(order), ..Dock::default() };
    assert_eq!(dock.docked_left(), vec![Section::Lane, Section::Selection]);
}
