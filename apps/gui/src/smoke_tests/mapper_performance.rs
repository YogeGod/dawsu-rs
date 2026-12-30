use super::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::{Harness, kittest::Queryable};
use serde_json::json;

fn setup(s: &Scratch, pick: u8) -> Harness<'static, crate::Native> {
    let (path, host) = copy_synthetic_multi_diff(s);
    let old = std::fs::read_to_string(&path).unwrap();
    let path = path.with_file_name("dawsu! - Journey (Tests) [4K].osu");
    let mut map = old.split("[HitObjects]").next().unwrap().replace("Mode: 0", "Mode: 3").replace("Version:Hitsounds", "Version:4K");
    map.push_str("[HitObjects]\n");
    for i in 0..8 {
        map.push_str(&format!("64,192,{},1,0,0:0:0:0:\n", 1000 + i * 200));
        if i == 0 && pick == 29 {
            map.push_str("448,192,1000,128,0,1250:0:0:0:0:\n");
        }
    }
    std::fs::write(&path, map).unwrap();
    let mut h = build_harness_with_size(s, egui::vec2(1600., 900.));
    open_copied_map(&mut h, host);
    h.state_mut().roll.zoom_rows(6.);
    h.get_by_label("Keysounds").click();
    h.run_steps(3);
    let n = h.state_mut();
    n.roll.run(&mut n.app, crate::roll::Ask::AddTrack);
    let name = path.file_name().unwrap().to_str().unwrap();
    assert!(n.roll.send(&mut n.app, json!({"kind":"choose_reference","name":name})));
    super::step_until(&mut h, std::time::Duration::from_secs(10), |s| {
        s.roll.summary.as_ref().is_some_and(|summary| summary.performance["reference"] == name) || s.app.error().is_some()
    });
    let n = h.state_mut();
    assert!(n.app.error().is_none(), "{:?}", n.app.error());
    let id = n.roll.track_id().unwrap();
    let title = match pick {
        29 => "Piano",
        30 => "Guitar",
        _ => "Strings",
    };
    n.roll.send(&mut n.app, json!({"kind":"rename_track","trackId":id,"name":title}));
    for i in 0..if pick == 32 { 8 } else { 4 } {
        let at = 1000
            + i * match pick {
                32 => 200,
                30 => 12,
                _ => 0,
            };
        let pitch = [60, 64, 67, 72, 72, 67, 64, 60][i];
        let velocity = [78, 64, 53, 88][i % 4];
        let end = at
            + match pick {
                29 => [400, 365, 330, 300][i],
                30 => [71, 82, 106, 135][i],
                _ => 155,
            };
        n.view.ms_per_px = match pick {
            29 => 0.62,
            30 => 0.25,
            _ => 2.1,
        };
        n.view.start_ms = match pick {
            29 => 915.,
            30 => 975.,
            _ => 850.,
        };
        assert!(n.roll.send(&mut n.app, json!({"kind":"add_note","trackId":id,"startMs":at,"endMs":end,"pitch":pitch,"velocity":velocity})));
    }
    if pick == 32 {
        n.app.seek(1800.);
    }
    n.roll.selected_notes = if pick == 32 { (2..6).collect() } else { (0..4).collect() };
    h.run_steps(3);
    h.get_by_label("Key assignments & styles").click();
    h.run_steps(3);
    h
}
fn perform(h: &mut Harness<'_, crate::Native>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
    h.input_mut().events.push(egui::Event::PointerGone);
    h.run_steps(2);
}
#[test]
fn mapper_29_assign_keys() {
    let s = Scratch::new("mapper-29");
    let mut harness = setup(&s, 29);
    perform(&mut harness, "Assign keys");
    let groups = harness.state().roll.summary.as_ref().unwrap().performance["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    assert!(groups.iter().all(|g| g["notes"].as_array().unwrap().len() == 2));
    crate::smoke_tests::project_file::shoot(&mut harness, "mapper-29");
}
#[test]
fn mapper_30_keep_strum() {
    let s = Scratch::new("mapper-30");
    let mut harness = setup(&s, 30);
    perform(&mut harness, "Keep strum");
    assert_eq!(harness.state().roll.summary.as_ref().unwrap().performance["groups"][0]["notes"][3][1], 36.);
    perform(&mut harness, "Hear key");
    super::step_until(&mut harness, std::time::Duration::from_secs(5), |s| !s.roll.performance.peaks.is_empty() || s.app.error().is_some());
    assert!(harness.state().roll.performance.peaks.iter().any(|&p| p > 0.01));
    crate::smoke_tests::project_file::shoot(&mut harness, "mapper-30");
}
#[test]
fn mapper_32_paint_styles() {
    let s = Scratch::new("mapper-32");
    let mut harness = setup(&s, 32);
    perform(&mut harness, "Pizzicato");
    let span = &harness.state().roll.summary.as_ref().unwrap().performance["styles"][0];
    assert_eq!(span["start_ms"], 1400.);
    assert_eq!(span["end_ms"], 2200.);
    crate::smoke_tests::project_file::shoot(&mut harness, "mapper-32");
}

#[test]
fn mapper_29_reset_only_the_selected_older_chord() {
    let s = Scratch::new("mapper-29-reset");
    let mut h = setup(&s, 32);
    let n = h.state_mut();
    let id = n.roll.track_id().unwrap();
    for i in 0..8 {
        assert!(n.roll.send(&mut n.app, json!({"kind":"performance","action":"assign","trackId":id,"indices":[i],"keys":[i]})));
    }
    n.roll.selected = None;
    n.roll.selected_notes = [0].into_iter().collect();
    h.run_steps(3);
    let mut expected = h.state().roll.summary.as_ref().unwrap().performance["groups"].as_array().unwrap().clone();
    expected.remove(0);
    assert!(h.query_by_label("Reset to automatic at 2400 ms").is_none());
    perform(&mut h, "Reset to automatic at 1000 ms");
    assert_eq!(h.state().roll.summary.as_ref().unwrap().performance["groups"].as_array().unwrap(), &expected);
    assert!(h.query_by_label_contains("Reset to automatic at").is_none());
}

#[test]
fn mapper_29_reference_picker_only_offers_mania_for_this_song() {
    let scratch = Scratch::new("mapper-29-reference-picker");
    let (standard, host) = copy_synthetic_multi_diff(&scratch);
    let source = std::fs::read_to_string(&standard).unwrap();
    let mania = source.replace("Mode: 0", "Mode: 3").replace("Version:Hitsounds", "Version:Study");
    let name = "Journey [Study].osu";
    std::fs::write(host.with_file_name(name), &mania).unwrap();
    std::fs::write(host.with_file_name("Journey [Other].osu"), mania.replace("audio.mp3", "other.mp3").replace("Version:Study", "Version:Other")).unwrap();
    let mut h = build_harness_with_size(&scratch, egui::vec2(1600., 900.));
    open_copied_map(&mut h, host);
    perform(&mut h, "Keysounds");
    let n = h.state_mut();
    n.roll.run(&mut n.app, crate::roll::Ask::AddTrack);
    h.run_steps(3);
    perform(&mut h, "Key assignments & styles");
    h.get_by_value("Choose mania reference").click();
    h.run_steps(3);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while h.query_by_label("Checking difficulties…").is_some() {
        assert!(std::time::Instant::now() < deadline);
        h.step();
    }
    assert!(h.query_by_label_contains("[Hitsounds].osu").is_none());
    assert!(h.query_by_label("4K · Hitsounds").is_none());
    assert!(h.query_by_label("4K · Other").is_none());
    perform(&mut h, "4K · Study");
    super::step_until(&mut h, std::time::Duration::from_secs(10), |s| {
        s.roll.summary.as_ref().is_some_and(|summary| summary.performance["reference"] == name) || s.app.error().is_some()
    });
    assert!(h.state().app.error().is_none(), "{:?}", h.state().app.error());
    assert_eq!(h.state().roll.summary.as_ref().unwrap().performance["columns"], 4);
}

#[path = "review406_strum.rs"]
mod review406_strum;
