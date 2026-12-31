use super::*;
use serde_json::Value;

fn data_of(v: &Value) -> Option<StripData> {
    if v.is_null() {
        return None;
    }
    let nums = |k: &str| -> Vec<f64> { v[k].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect() };
    Some(StripData {
        name: v["name"].as_str().unwrap().into(),
        path: v["path"].as_str().unwrap().into(),
        duration: v["duration"].as_f64().unwrap(),
        problems: v["problems"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| Problem {
                target: p["target"].as_str().unwrap().into(),
                time: p["time"].as_f64().unwrap(),
                message: p["message"].as_str().unwrap().into(),
            })
            .collect(),
        orphaned: nums("orphaned"),
        objects: nums("objects"),
        view_start: v["viewStart"].as_f64().unwrap_or(f64::NAN),
        view_width: v["viewWidth"].as_f64().unwrap(),
    })
}

fn pct(v: &Value) -> f64 {
    v.as_str().unwrap().trim_end_matches('%').parse().unwrap()
}

/// Tauri's problem-map test: Left, Right, Home and End move between four marks, kept within them.
#[test]
fn the_strip_keys_move_between_marks() {
    use egui::Key::*;
    assert_eq!(mark_key(ArrowRight, 0, 4), Some(1));
    assert_eq!(mark_key(ArrowRight, 3, 4), Some(3), "the last mark stays");
    assert_eq!(mark_key(ArrowLeft, 0, 4), Some(0));
    assert_eq!(mark_key(Home, 2, 4), Some(0));
    assert_eq!(mark_key(End, 0, 4), Some(3));
    assert_eq!(mark_key(Enter, 1, 4), None, "Enter clicks the mark as usual");
}

#[test]
fn the_problem_map_equals_the_recorded_js() {
    let c: Value = serde_json::from_str(include_str!("../../src/cases/problems.json")).unwrap();
    for x in c["strips"].as_array().unwrap() {
        let data = data_of(&x[0]);
        let s = problem_strip(data.as_ref(), x[1].as_f64().unwrap());
        let want = &x[2];
        assert_eq!(s.name, want["name"].as_str().unwrap());
        assert_eq!((s.unsaved as u64, s.orphaned as u64), (want["unsaved"].as_u64().unwrap(), want["orphaned"].as_u64().unwrap()), "{}", x[1]);
        let marks = want["marks"].as_array().unwrap();
        assert_eq!(s.marks.len(), marks.len(), "{}", x[1]);
        for (m, w) in s.marks.iter().zip(marks) {
            assert_eq!(
                (m.orphaned, m.time, m.label.as_str(), m.count as u64),
                (w["kind"] == "orphaned", w["time"].as_f64().unwrap(), w["label"].as_str().unwrap(), w["count"].as_u64().unwrap())
            );
            assert!((m.left - pct(&w["left"])).abs() < 1e-9, "{} {}", m.left, w["left"]);
        }
        let ticks: Vec<f64> = want["ticks"].as_array().unwrap().iter().map(pct).collect();
        assert_eq!(s.ticks.len(), ticks.len());
        for (a, b) in s.ticks.iter().zip(&ticks) {
            assert!((a - b).abs() < 1e-9);
        }
        match (&s.frame, &want["frame"]) {
            (None, Value::Null) => {}
            (Some((l, w)), f) => assert!((l - pct(&f["left"])).abs() < 1e-9 && (w - pct(&f["width"])).abs() < 1e-9, "{f}"),
            (got, f) => panic!("{got:?} {f}"),
        }
    }
    let datas: Vec<Option<StripData>> = c["strips"].as_array().unwrap().iter().step_by(5).map(|x| data_of(&x[0])).collect();
    for x in c["diags"].as_array().unwrap() {
        let index = x[0].as_i64().unwrap();
        let data = usize::try_from(index).ok().and_then(|i| datas[i].clone()).unwrap_or_default();
        let empty: Vec<f64> = if x[1].as_u64() == Some(1) { vec![400.0, 1000.0, f64::NAN] } else { Vec::new() };
        let d = consolidate(&data.problems, &data.orphaned, &empty);
        let want = &x[2];
        assert_eq!(d.points.len() as u64, want["total"].as_u64().unwrap());
        assert_eq!((d.problem_count as u64, d.orphaned_count as u64), (want["problemCount"].as_u64().unwrap(), want["orphanedCount"].as_u64().unwrap()));
        for (p, w) in d.points.iter().zip(want["points"].as_array().unwrap()) {
            assert_eq!(
                (p.time, p.kind, p.label.as_str(), p.fixable),
                (w["time"].as_f64().unwrap(), w["kind"].as_str().unwrap(), w["label"].as_str().unwrap(), w["fixable"].as_bool().unwrap())
            );
        }
        for s in x[3].as_array().unwrap() {
            let t = s[0].as_f64().unwrap();
            assert_eq!(step(&d.points, t, true).map(|p| p.time), s[1].as_f64(), "next {t}");
            assert_eq!(step(&d.points, t, false).map(|p| p.time), s[2].as_f64(), "prev {t}");
        }
    }
    for x in c["clocks"].as_array().unwrap() {
        assert_eq!(signed_clock(x[0].as_f64().unwrap()), x[1].as_str().unwrap());
    }
}
