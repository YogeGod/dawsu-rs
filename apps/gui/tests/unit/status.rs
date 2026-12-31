use super::*;
use serde_json::Value;

#[test]
fn the_status_bar_helpers_equal_the_recorded_js() {
    let c: Value = serde_json::from_str(include_str!("../../src/cases/status.json")).unwrap();
    for x in c["counts"].as_array().unwrap() {
        let n = x[0].as_u64().unwrap() as usize;
        assert_eq!(issue_label(n), x[1].as_str().unwrap());
        assert_eq!(selection_label(n), x[2].as_str().unwrap());
    }
    for x in c["tips"].as_array().unwrap() {
        let messages: Vec<&str> = x[0].as_array().unwrap().iter().map(|m| m["message"].as_str().unwrap()).collect();
        assert_eq!(problem_tooltip(&messages), x[1].as_str().unwrap(), "{x}");
    }
    for x in c["audio"].as_array().unwrap() {
        let (text, aria) = audio_label(x[0].as_str().unwrap());
        assert_eq!((text.as_str(), aria.as_str()), (x[1]["text"].as_str().unwrap(), x[1]["ariaLabel"].as_str().unwrap()));
    }
    for x in c["zoom"].as_array().unwrap() {
        assert_eq!(crate::zoom_sliders::zoom_slider_value(x[0].as_f64().unwrap_or(f64::NAN)), x[1].as_f64().unwrap(), "{x}");
    }
    for x in c["hints"].as_array().unwrap() {
        let got = hints_for(x[0].as_str().unwrap_or(""), x[1].as_str().unwrap(), wheel_hints(x[2].as_str().unwrap()));
        let want: Vec<(String, &str)> =
            x[3].as_array().unwrap().iter().map(|h| (h["keys"].as_str().unwrap().to_string(), h["action"].as_str().unwrap())).collect();
        assert_eq!(got, want, "{x}");
    }
    for x in c["presets"].as_array().unwrap() {
        assert_eq!(preset_summary(x[0].as_str().unwrap()), x[1].as_str().unwrap());
        let keys = wheel_hints(x[0].as_str().unwrap());
        for (i, name) in ["rows", "snap", "zoom", "pan", "seek"].iter().enumerate() {
            assert_eq!(keys[i], x[2][name].as_str(), "{x} {name}");
        }
    }
    for x in c["titles"].as_array().unwrap() {
        assert_eq!(tool_title(x[0].as_str().unwrap(), x[1].as_str()), x[2].as_str().unwrap());
    }
    for x in c["intents"].as_array().unwrap() {
        let b = |k: &str| x[0][k].as_bool().unwrap();
        let got = wheel_intent(b("osu"), b("ctrl"), b("shift"), b("alt"), b("horizontal"), b("overGrid"));
        for (i, name) in ["rows", "snap", "zoom", "pan", "seek"].iter().enumerate() {
            assert_eq!(got[i], x[1][name].as_bool().unwrap(), "{x} {name}");
        }
    }
}

#[test]
fn the_hints_follow_the_users_wheel() {
    let mut app = Application::headless();
    for preset in ["osu!", "DAW"] {
        app.choose_key_preset(preset);
        assert_eq!(wheel_hints_now(&app, preset == "osu!"), wheel_hints(preset), "{preset}");
    }
    app.choose_wheel(WheelKeys::None, Some(WheelAction::Zoom));
    app.choose_wheel(WheelKeys::Ctrl, Some(WheelAction::Nothing));
    assert_eq!(wheel_hints_now(&app, false)[2], Some("Wheel"));
    assert_eq!(wheel_hints_now(&app, true), wheel_hints("osu!"), "the other preset keeps its own");
}

#[test]
fn the_counts_use_one_word_each() {
    assert_eq!(sound_moment_lane_counts(15, 10, 4), "15 sounds · 10 moments · 4 lanes shown");
    assert_eq!(sound_moment_lane_counts(1, 1, 1), "1 sound · 1 moment · 1 lane shown");
}

/// Build 3 finding 35: the status bar's "moments" is the same count Export says, and a stacked
/// moment (two sounds at one time) counts once as a moment and twice as sounds.
#[test]
fn kittest_the_status_bar_counts_moments_like_export() {
    use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map};
    use egui_kittest::kittest::Queryable;
    let scratch = dawsu_test_support::Scratch::new("kittest-status-moments");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.run_steps(2);
    let n = harness.state();
    let moments = source_counts(&harness.ctx, &n.app).moments;
    let scene = n.scene.as_ref().expect("a scene");
    let sounds: usize = scene.moments.hits_by_time().map(|(_, _, hits)| hits.count()).sum();
    assert!(moments > 0 && sounds > moments, "the map has a stacked moment: {sounds} sounds, {moments} moments");
    let label = sound_moment_lane_counts(sounds, moments, scene.lane_order.len());
    assert!(harness.query_by_label(&label).is_some(), "the status bar says {label}");

    // An empty object stays editable, but has no hit for Export to count.
    let lanes: Vec<_> = n.app.document().unwrap().composer.hitsounds().lanes().iter().map(|l| l.identity.clone()).collect();
    let has_empty = |n: &crate::Native| n.app.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.hits().count() == 0);
    for lane in lanes {
        if has_empty(harness.state()) {
            break;
        }
        let (map, revision) = {
            let d = harness.state().app.document().unwrap();
            (d.path.clone(), d.composer.history.version())
        };
        let _ = harness.state_mut().app.delete_lane(&map, &lane, revision);
        harness.run_steps(2);
    }
    let n = harness.state();
    assert!(has_empty(n), "a moment with no sound");
    let model = n.app.document().unwrap().composer.hitsounds();
    let export_moments = model.moments().iter().filter(|m| m.hits().next().is_some()).count();
    assert!(export_moments < model.moments().len());
    let counts = source_counts(&harness.ctx, &n.app);
    assert_eq!(counts.moments, export_moments, "empty objects do not appear in Export's target counts");
    let scene = n.scene.as_ref().expect("a scene");
    let sounds: usize = scene.moments.hits_by_time().map(|(_, _, hits)| hits.count()).sum();
    assert!(sounds >= export_moments, "{sounds} sounds, {export_moments} moments");
    assert_eq!(counts.sounds, sounds);
    let label = sound_moment_lane_counts(sounds, export_moments, scene.lane_order.len());
    assert!(harness.query_by_label(&label).is_some(), "the status bar says Export's {export_moments} moments: {label}");
}

#[test]
fn tap_record_pill_label_reflects_keyboard_a_to_semicolon_and_midi_port() {
    let kb = tap_record_pill_label(None);
    assert!(kb.contains("A–;"), "expected accurate A–; keys, got {kb}");
    assert!(!kb.contains("Numpad"), "must not advertise unsupported Numpad keys: {kb}");
    assert!(kb.contains("Esc"), "expected Esc disarm hint: {kb}");

    let midi = tap_record_pill_label(Some("TD-17"));
    assert!(midi.contains("TD-17") && midi.contains("MIDI"), "expected MIDI port in {midi}");

    let long_midi = tap_record_pill_label(Some("USB MIDI Interface Port With A Very Long Driver Name"));
    assert!(long_midi.contains('…') && long_midi.chars().count() < 80, "long port name must truncate cleanly: {long_midi}");
}
