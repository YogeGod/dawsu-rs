use super::LaneLayout;
use serde_json::json;

#[test]
fn lane_names_and_order_survive_layout_round_trip() {
    let mut layout: LaneLayout = serde_json::from_value(json!({
        "lane_names": {"Skin|normal-hitclap": "  Snare  ", "not a lane": "Invalid"},
        "lane_order": ["Skin|normal-hitclap", "Skin|normal-hitnormal", "Skin|normal-hitclap", "bad"]
    }))
    .unwrap();
    layout.normalise();
    let result = serde_json::to_value(layout).unwrap();
    assert_eq!(result["lane_names"], json!({"Skin|normal-hitclap": "Snare"}));
    assert_eq!(result["lane_order"], json!(["Skin|normal-hitclap", "Skin|normal-hitnormal"]));
}
