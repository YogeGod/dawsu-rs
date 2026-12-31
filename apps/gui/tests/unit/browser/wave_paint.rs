use super::*;

#[test]
fn a_late_hit_gets_a_label_and_an_on_time_one_does_not() {
    assert_eq!(late_label(AttackTimes { lead_ms: 10.0, impact_ms: 12.4 }), Some("+12 ms".into()));
    assert_eq!(late_label(AttackTimes { lead_ms: 0.0, impact_ms: 5.0 }), None, "5 ms is still on time");
}

#[test]
fn every_role_has_its_own_color() {
    let colors: Vec<Color32> = Role::ALL.iter().map(|r| role_color(*r)).collect();
    for (i, a) in colors.iter().enumerate() {
        assert!(colors[i + 1..].iter().all(|b| b != a), "{:?} shares its color", Role::ALL[i]);
    }
}
