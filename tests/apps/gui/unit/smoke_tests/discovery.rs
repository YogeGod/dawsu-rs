use super::project_file::{WAIT, click, says};
use super::*;
use dawsu_application::media_pool::MediaLocation;

#[test]
fn mapper_38_find_both_projects_from_start() {
    let scratch = Scratch::new("song-copies");
    let (h, file) = project_file::with_project(&scratch);
    drop(h);
    let first = scratch.path("Projects/Journey.dawsuhs");
    let second = scratch.path("Revisions/final-for-real.dawsuhs");
    fs::create_dir_all(first.parent().unwrap()).unwrap();
    fs::create_dir_all(second.parent().unwrap()).unwrap();
    fs::copy(&file, &first).unwrap();
    fs::copy(&file, &second).unwrap();
    let mut h = build_harness(&scratch);
    h.state_mut().app.update_preferences(|p| {
        p.recent = vec![first, second];
        p.songs_folder = scratch.path("mapset");
    });
    h.run_steps(4);
    click(&mut h, "More ways to start");
    assert!(says(&h, "New hitsound difficulty…"), "a hitsound difficulty for any mapset starts here too");
    click(&mut h, "Find copies by song title");
    h.get_by_label("Song title").click();
    h.run_steps(2);
    h.get_by_label("Song title").type_text("Journey");
    h.run_steps(2);
    click(&mut h, "Search");
    step_until(&mut h, WAIT, |n| n.start.copies.ready());
    h.run_steps(3);
    assert!(says(&h, "final-for-real.dawsuhs") && says(&h, "Journey.dawsuhs"));
    assert!(says(&h, "4 results"));
    click(&mut h, "Journey.dawsuhs");
    assert!(says(&h, "Projects / Journey.dawsuhs"));
    h.input_mut().events.push(egui::Event::PointerGone);
    h.run_steps(2);
    crate::smoke_tests::project_file::shoot(&mut h, "mapper-38");
}

#[test]
fn mapper_40_jump_from_media_to_renamed_hit() {
    let scratch = Scratch::new("sample-uses");
    let (_, map) = copy_synthetic_multi_diff(&scratch);
    let text = fs::read_to_string(&map).unwrap().replacen("0:0:0:0:", "0:0:0:0:Snare.wav", 1);
    fs::write(&map, text).unwrap();
    let mut noise = 7u32;
    let frames: Vec<i16> = (0..13500)
        .map(|i| {
            noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
            let t = i as f32 / 44100.;
            let transient = (noise as i32 as f32 / i32::MAX as f32) * (-13. * t).exp();
            let body = (t * 1260.).sin() * (-23. * t).exp();
            ((transient + body) * 16000.) as i16
        })
        .collect();
    let bytes = dawsu_test_support::wav16(44100, 1, &frames);
    let other = scratch.path("Practice/Nightfall.osu");
    fs::create_dir_all(other.parent().unwrap()).unwrap();
    fs::write(&other, fs::read_to_string(&map).unwrap().replace("Snare.wav", "Backbeat.wav").replace("Journey", "Nightfall").replace("1000,1,0", "1250,1,0"))
        .unwrap();
    fs::write(other.with_file_name("Backbeat.wav"), &bytes).unwrap();
    let uncertain = scratch.path("Drafts/Skylight.osu");
    fs::create_dir_all(uncertain.parent().unwrap()).unwrap();
    fs::write(&uncertain, fs::read_to_string(&other).unwrap().replace("Nightfall", "Skylight")).unwrap();
    fs::write(uncertain.with_file_name("Backbeat.wav"), dawsu_test_support::wav16(44100, 1, &frames[..3000])).unwrap();
    for name in ["Snare.wav", "Backbeat.wav"] {
        fs::write(map.with_file_name(name), &bytes).unwrap()
    }
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, map);
    let n = h.state_mut();
    n.app.update_preferences(|p| {
        p.recent = vec![other, uncertain];
        p.show_browser = true;
        p.right_zone_tab = "media".into();
        p.sample_browser_hint_seen = true;
        p.media_auto_play = false;
    });
    n.browser.switch_location(MediaLocation::Mapset);
    step_until(&mut h, WAIT, |n| n.browser.source.as_ref().is_some_and(|s| s.entries.as_slice().iter().any(|e| e.rel_path == "Backbeat.wav")));
    h.run_steps(3);
    let zone = h.state().zones.right_zone.unwrap();
    h.query_all_by_label("Backbeat.wav").find(|n| zone.contains_rect(n.rect())).unwrap().click();
    h.run_steps(3);
    h.query_all_by_label("Backbeat.wav").find(|n| zone.contains_rect(n.rect())).unwrap().click_secondary();
    h.run_steps(3);
    click(&mut h, "Find where I used this sound");
    step_until(&mut h, WAIT, |n| n.start.copies.ready());
    h.run_steps(3);
    assert!(says(&h, "3 results") && says(&h, "Different audio") && says(&h, "Exact match"));
    h.query_all_by_label_contains("Renamed · exact").find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button).unwrap().click();
    h.run_steps(3);
    assert!(says(&h, "Direct · Snare.wav"));
    h.input_mut().events.push(egui::Event::PointerGone);
    h.run_steps(2);
    crate::smoke_tests::project_file::shoot(&mut h, "mapper-40");
    click(&mut h, "Jump to 00:01.000");
    step_until(&mut h, WAIT, |n| (n.app.position_ms() - 1000.).abs() < 1.);
}
