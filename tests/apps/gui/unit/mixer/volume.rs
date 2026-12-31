use super::*;

#[test]
fn typed_db_text_maps_to_a_gain_in_range() {
    let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 1e-9);
    assert!(near(parse_db("-6", 0.0, 2.0), 10f64.powf(-0.3)));
    assert!(near(parse_db(" −6 dB ", 0.0, 2.0), 10f64.powf(-0.3)));
    assert!(near(parse_db("+3", 0.0, 1.0), 1.0), "held to the top");
    assert!(near(parse_db("0", 0.2, 1.0), 1.0));
    assert!(near(parse_db("-inf", 0.2, 1.0), 0.2), "-inf is the minimum");
    assert!(near(parse_db("−∞", 0.0, 2.0), 0.0));
    assert!(near(parse_db("-90", 0.0, 2.0), 0.0), "under -60 dB is the minimum");
    assert!(near(parse_db("-59", 0.2, 1.0), 0.2), "held to the bottom");
    assert_eq!(parse_db("loud", 0.0, 2.0), None);
    assert_eq!(parse_db("", 0.0, 2.0), None);
    assert_eq!(parse_db("NaN", 0.0, 2.0), None);
    assert!(near(parse_db("inf", 0.0, 2.0), 2.0), "+inf holds to the top");
    assert_eq!(unity_gain(0.0, 2.0), 1.0);
    assert_eq!(edit_text(1.0), "0.00");
    assert_eq!(edit_text(0.0), "");
}
