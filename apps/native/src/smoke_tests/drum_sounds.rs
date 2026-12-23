//! Headless journeys for finding, hearing and editing a drum's sound: Drum Map Setup clicks, the
//! Sample Editor's title, the Media list's lane names and the Rebuild checklist's search.

use super::media_browser::write_wav;
use super::overview_screen::click_at;
use super::{build_harness, open_copied_map, settle_jobs, step_until};
use crate::Native;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(10);

/// A map with a clap on `soft-hitclap2.wav`, and `spare.wav` that no lane plays.
fn open_map_with_samples(scratch: &Scratch) -> Harness<'static, Native> {
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["soft-hitnormal2.wav", "soft-hitclap2.wav", "spare.wav"] {
        write_wav(&folder.join(name), 44_100, 1, 16, 4_410);
    }
    let map = folder.join("dawsu! - Sounds (Tests) [Test].osu");
    let text = "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Sounds\nArtist:dawsu!\nCreator:Tests\nVersion:Test\n\n[Difficulty]\nSliderMultiplier:1.4\n\n[TimingPoints]\n0,500,4,2,2,70,1,0\n\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n";
    std::fs::write(&map, text).unwrap();
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, map);
    harness
}

#[test]
fn a_double_click_in_drum_map_setup_edits_the_sound_under_its_drum_name() {
    let scratch = Scratch::new("kittest-drum-edit-sound");
    let mut h = open_map_with_samples(&scratch);
    for _ in 0..2 {
        h.get_by_label("Drums").click();
        h.run_steps(3);
        settle_jobs(&mut h, "Drums");
        h.run_steps(3);
    }
    assert!(h.state().drum_ui.setup, "Drum Map Setup is open");
    let rows = &h.state().drum_view.as_ref().unwrap().rows;
    let name = rows.iter().find(|r| r.lane_key.is_some()).expect("a drum with a sound").name.clone();
    let label = format!("Sound of {name}");
    h.get_by_label(&label).scroll_to_me();
    h.run_steps(12);
    let at = h.get_by_label(&label).rect().center();
    click_at(&mut h, at, 1);
    assert!(h.state().drum_ui.setup, "one click changes nothing");
    std::thread::sleep(Duration::from_millis(1));
    h.run_steps(60);
    click_at(&mut h, at, 2);
    step_until(&mut h, WAIT, |n| n.app.sample_editor_is_open());
    h.run_steps(3);
    assert!(!h.state().drum_ui.setup, "the Sample Editor is not hidden behind Drum Map Setup");
    assert!(h.query_by_label_contains(&format!("{name} · ")).is_some(), "the Sample Editor names the drum {name}");
}

#[test]
fn media_names_each_files_lane_and_lists_the_files_no_hit_plays() {
    let scratch = Scratch::new("kittest-media-lanes");
    let mut h = open_map_with_samples(&scratch);
    h.state_mut().app.update_preferences(|p| {
        p.show_browser = true;
        p.sample_browser_hint_seen = true;
    });
    step_until(&mut h, WAIT, |n| n.browser.cached_row_count() == 3);
    h.run_steps(3);
    let names = &h.state().browser.source.as_ref().unwrap().lane_names;
    assert_eq!(names.get("soft-hitclap2.wav").map(String::as_str), Some("Lane: Soft Clap 2"));
    assert!(!names.contains_key("spare.wav"), "{names:?}");
    h.get_by_label("Unused").click();
    step_until(&mut h, WAIT, |n| n.browser.cached_row_count() == 1);
    h.run_steps(2);
    assert!(h.query_by_label("spare.wav").is_some() && h.query_by_label("soft-hitclap2.wav").is_none());
    h.get_by_label("Unused").click();
    step_until(&mut h, WAIT, |n| n.browser.cached_row_count() == 3);

    // Save puts a blank hitnormal beside the clap when it is alone. No lane has that file.
    let normal = h.state().scene.as_ref().unwrap().lanes.iter().position(|lane| lane.sample.as_deref() == Some("soft-hitnormal2.wav")).unwrap();
    assert!(h.state_mut().app.toggle_step_hit(normal, 1000.0));
    h.state_mut().app.save();
    settle_jobs(&mut h, "save the lone clap");
    step_until(&mut h, WAIT, |n| n.browser.cached_row_count() == 4);
    let names = &h.state().browser.source.as_ref().unwrap().lane_names;
    assert_eq!(names.get("normal-hitnormal2.wav").map(String::as_str), Some("No lane · osu! plays it"), "{names:?}");
}

/// Mixer › Write into sounds…: the fader goes into the sound file, and Undo brings both back.
#[test]
fn the_mixer_writes_a_fader_into_the_sound() {
    let scratch = Scratch::new("kittest-mixer-write");
    let mut h = open_map_with_samples(&scratch);
    let clap = dawsu_foundation::SampleIdentity::File("soft-hitclap2.wav".into());
    h.set_size(egui::vec2(1936., 1048.));
    h.state_mut().app.set_lane_gain(clap.clone(), 0.5);
    h.state_mut().mixer.open();
    h.run_steps(12);
    h.get_by_label("Write into sounds…").click();
    h.run_steps(3);
    let ready = |n: &Native| n.app.mixer_write().is_some_and(|s| s.iter().all(|s| s.state != dawsu_application::mixer_write::MixerWriteState::Waiting));
    step_until(&mut h, WAIT, ready);
    h.run_steps(3);
    assert!(h.query_by_label("50 % volume").is_some(), "the window says what changes");
    assert!(h.query_by_label_contains("▶ After ").is_some());
    h.get_by_label("Write 1 sound").click();
    h.run_steps(6);
    assert!(h.state().app.mixer_write().is_none() && h.query_by_label("Write 1 sound").is_none(), "the window closed");
    // Of the lanes on screen: the old sound keeps its fader for Undo.
    let faders = |h: &Harness<'_, Native>| {
        let scene = h.state().scene.as_ref().unwrap();
        scene.lane_order.iter().map(|&row| scene.lanes[row].gain).fold(1.0, f64::min)
    };
    assert_eq!(faders(&h), 1.0, "the lane's new sound starts with a full fader: {:?}", h.state().app.error());
    h.state_mut().app.command("undo");
    h.run_steps(6);
    assert_eq!((faders(&h), h.state().app.lane_gain(&clap)), (0.5, 0.5));
}

#[test]
fn the_rebuild_list_finds_filters_and_plays_sounds_without_changing_the_ticks() {
    let scratch = Scratch::new("kittest-rebuild-search");
    let mut h = super::drum_rebuild::open_with_garstka(&scratch, "dawsu! - Rebuild Search (Tests) [Test].osu");
    h.get_by_label("Rebuild from instrument").click();
    h.run_steps(3);
    let ticked = |h: &Harness<'_, Native>| h.query_by_label_contains("28 of ").is_some();
    assert!(ticked(&h), "the 28 main hits start ticked");
    h.get_by_label("Core kit").click();
    h.run_steps(2);
    assert!(h.query_by_label("Stick Click").is_none() && h.query_by_label("Expand Kicks").is_some());
    h.get_by_label("Search kit sounds").click();
    h.run_steps(2);
    h.get_by_label("Search kit sounds").type_text("tight tip");
    h.run_steps(3);
    assert!(h.query_by_label("Hats Tight Tip").is_some() && h.query_by_label("Hats Tight Edge").is_none(), "a search opens the group it finds");
    assert!(!h.get_by_label("Play Hats Tight Tip").accesskit_node().is_disabled(), "the loaded instrument can play it");
    h.get_by_label("Play Hats Tight Tip").click();
    h.run_steps(2);
    assert!(ticked(&h) && h.state().app.error().is_none(), "{:?}", h.state().app.error());
}
