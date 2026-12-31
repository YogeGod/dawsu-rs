use super::*;
use serde_json::Value;

fn name(group: Group) -> &'static str {
    match group {
        Group::Common => "common",
        Group::Triplets => "triplets",
        Group::Custom(_) => "custom",
    }
}

#[test]
fn the_snap_helpers_equal_the_recorded_js() {
    let c: Value = serde_json::from_str(include_str!("../../src/cases/snap.json")).unwrap();
    let u = |v: &Value| v.as_u64().unwrap() as u32;
    for x in c["stops"].as_array().unwrap() {
        let (b, d) = (u(&x[0]), u(&x[1]));
        assert_eq!(nearest_stop(b, d) as u64, x[2].as_u64().unwrap(), "{x}");
        assert_eq!(on_stop(b, d), x[3].as_bool().unwrap(), "{x}");
        let steps = [Some(Step::Finer), Some(Step::Finer), Some(Step::Coarser), Some(Step::Coarser), Some(Step::First), Some(Step::Last), None];
        for (step, want) in steps.iter().zip(x[4].as_array().unwrap()) {
            assert_eq!(step.map(|s| step_stop(b, d, s) as u64), want.as_u64(), "{x} {step:?}");
        }
        assert_eq!(snap_colour(b, d), x[5].as_str().unwrap(), "{x}");
    }
    for x in c["at"].as_array().unwrap() {
        assert_eq!(stop_at(x[0].as_f64().unwrap()) as u64, x[1].as_u64().unwrap(), "{x}");
    }
    for x in c["groups"].as_array().unwrap() {
        let group = match x[0].as_str().unwrap() {
            "common" => Some(Group::Common),
            "triplets" => Some(Group::Triplets),
            _ => None,
        };
        let next = next_group(group, u(&x[1]), u(&x[2]));
        assert_eq!(name(next), x[3].as_str().unwrap(), "{x}");
        let presets: Vec<u32> = x[4].as_array().unwrap().iter().map(u).collect();
        assert_eq!(next.presets(), presets, "{x}");
        assert_eq!(step_in_group(next, u(&x[1]), u(&x[2]), true).map(u64::from), x[5].as_u64(), "{x}");
        assert_eq!(step_in_group(next, u(&x[1]), u(&x[2]), false).map(u64::from), x[6].as_u64(), "{x}");
    }
    for x in c["colours"].as_array().unwrap() {
        assert_eq!(divisor_colour(u(&x[0])), x[1].as_str().unwrap());
    }
}
