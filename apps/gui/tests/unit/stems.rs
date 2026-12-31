use super::*;
use serde_json::Value;

/// With no difficulty open there is no song to put a stem under: "Load your own stem file…"
/// is greyed out instead of opening a picker whose file is then dropped.
#[test]
fn load_your_own_stem_waits_for_a_map() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let scratch = dawsu_test_support::Scratch::new("native-stem-no-map");
    let app = Application::headless_with_projects(scratch.path("data"));
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(900.0, 700.0))
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .build_ui_state(|ui, (app, stems): &mut (Application, StemWindow)| window(ui.ctx(), app, stems), (app, StemWindow::default()));
    harness.state_mut().1.show();
    harness.run_steps(3);
    assert!(harness.get_by_label("Load your own stem file…").accesskit_node().is_disabled(), "no map: no song for the stem");
}

#[cfg(feature = "stem-separation")]
#[test]
fn removing_the_model_says_so_after_an_earlier_error() {
    use egui_kittest::kittest::Queryable;
    let scratch = dawsu_test_support::Scratch::new("native-stem-remove-model");
    let model = scratch.path("data").join("models").join("htdemucs_fp16weights.onnx");
    std::fs::create_dir_all(model.parent().unwrap()).unwrap();
    std::fs::write(&model, "pretend model").unwrap();
    let app = Application::headless_with_projects(scratch.path("data"));
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(900.0, 700.0))
        .with_step_dt(1.0 / 60.0)
        .allow_missing_glyphs()
        .build_ui_state(|ui, (app, stems): &mut (Application, StemWindow)| window(ui.ctx(), app, stems), (app, StemWindow::default()));
    let stems = &mut harness.state_mut().1;
    stems.show();
    stems.error = "Stem separation failed.".into();
    stems.confirm_remove = true;
    harness.run_steps(3);
    assert!(harness.query_by_label("Stem separation failed.").is_some());
    harness.get_by_label("Remove").click();
    harness.run_steps(3);
    assert!(!model.exists(), "the model is gone");
    let said = harness.query_by_label("Removed the downloaded HT-Demucs model from this computer.").is_some();
    assert!(said, "the old error hides that the model was removed");
}

/// A recorded status: the case's fields over the default status (`null` is the default).
fn status_of(case: &Value) -> Status {
    let mut base = serde_json::to_value(Status::default()).unwrap();
    if let (Some(base), Some(case)) = (base.as_object_mut(), case.as_object()) {
        for (k, v) in case {
            base.insert(k.clone(), v.clone());
        }
    }
    serde_json::from_value(base).unwrap()
}

#[test]
fn the_stem_separation_helpers_equal_the_recorded_js() {
    let c: Value = serde_json::from_str(include_str!("../../src/cases/stems.json")).unwrap();
    for x in c["bytes"].as_array().unwrap() {
        assert_eq!(format_bytes(x[0].as_f64().unwrap_or(f64::NAN)), x[1].as_str().unwrap(), "{x}");
    }
    let mut checked = 0;
    for x in c["jobs"].as_array().unwrap() {
        // `failed` with no message is the backend's empty message; an unknown state has no Rust form.
        let mut raw = x[0].clone();
        if raw["state"] == "failed" && raw.get("message").is_none() {
            raw["message"] = "".into();
        }
        // The recorded `done` has no path; the helpers do not read it.
        if raw["state"] == "done" {
            raw["stemPath"] = "x.wav".into();
        }
        let job: Option<Job> = match serde_json::from_value(raw) {
            Ok(job) => job,
            Err(_) if x[0]["state"] == "weird" => continue,
            Err(error) => panic!("{x}: {error}"),
        };
        assert_eq!(is_job_running(job.as_ref()), x[1].as_bool().unwrap(), "{x}");
        assert_eq!(progress_percent(job.as_ref()).map(u64::from), x[2].as_u64(), "{x}");
        assert_eq!(format_job_status(job.as_ref(), true), x[3].as_str().unwrap(), "{x}");
        assert_eq!(format_job_status(job.as_ref(), false), x[4].as_str().unwrap(), "{x}");
        checked += 1;
    }
    assert_eq!(checked, 14);
    for x in c["statuses"].as_array().unwrap() {
        let status = status_of(&x[0]);
        assert_eq!(format_model_status(&status), x[1].as_str().unwrap(), "{x}");
        assert_eq!(first_use_copy(&status), x[2].as_str().unwrap(), "{x}");
        let ((label, again), second) = dialog_buttons(&status);
        assert_eq!((label, again), (x[3]["primary"]["label"].as_str().unwrap(), x[3]["primary"]["forceRerun"].as_bool().unwrap()), "{x}");
        assert_eq!(second.map(|s| s.0), x[3]["secondary"]["label"].as_str(), "{x}");
    }
}
