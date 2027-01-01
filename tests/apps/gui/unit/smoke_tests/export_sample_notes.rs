//! What Export says about its own new sound files: where they play, what it already did to them and
//! what is left to do.

use super::{assert_rect_in_viewport, build_harness_with_size, open_copied_map};
use crate::export::smoke::{ONE, open_export};
use dawsu_foundation::safe_write::write_new;
use dawsu_test_support::{Scratch, wav16};
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};

const HEAD: &str = "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:Loud\nArtist:dawsu!\nCreator:Tests\nVersion:DIFF\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";

#[test]
fn identical_level_warnings_share_one_explanation_but_keep_each_mix_and_difficulty() {
    let scratch = Scratch::new("export-sample-groups");
    let map = |diff: &str| scratch.path(&format!("dawsu! - Loud (Tests) [{diff}].osu"));
    let source = map("Hitsounds");
    let layers = "256,192,2000,1,0,2:0:3:100:\n300,192,2000,1,0,3:0:4:100:\n";
    write_new(&source, (HEAD.replace("DIFF", "Hitsounds") + layers).as_bytes()).unwrap();
    for diff in ["Hard", "Easy", "Normal"] {
        write_new(&map(diff), (HEAD.replace("DIFF", diff) + "384,192,2000,1,0,0:0:0:0:\n").as_bytes()).unwrap();
    }
    let tone: Vec<i16> = (0..4800).map(|n| ((f64::from(n) * 0.13).cos() * 32_000.0) as i16).collect();
    for name in ["soft-hitnormal3.wav", "drum-hitnormal4.wav"] {
        write_new(&scratch.path(name), &wav16(48_000, 1, &tone)).unwrap();
    }
    let mut h = build_harness_with_size(&scratch, egui::vec2(1280.0, 720.0));
    open_copied_map(&mut h, source);
    super::settle_jobs(&mut h, "load the three target difficulties");
    super::click_menu_item(&mut h, "File", "Export…");
    crate::export::smoke::ready(&mut h, "Export to 3 difficulties");
    h.run_steps(10);
    h.get_by_label("See all 3 warnings").click();
    h.run_steps(60);
    assert_eq!(h.query_all_by_label_contains("already turned it down").count(), 2, "one pinned explanation and one in the list");
    for diff in ["Hard", "Easy", "Normal"] {
        let label = format!("00:02.000 in [{diff}]");
        let mut lines = h.query_all_by_label_contains(&label);
        assert!(lines.any(|line| line.accesskit_node().label().or_else(|| line.accesskit_node().value()).unwrap().contains("Mix ")), "{diff}");
    }
}

/// Two loud hitnormals on one hit need a sound file of their own, named after its contents.
#[test]
fn a_loud_mix_names_its_hit_and_what_is_left_to_do() {
    let scratch = Scratch::new("export-sample-notes");
    let source = scratch.path("dawsu! - Loud (Tests) [Hitsounds].osu");
    let layers = |time: u32| format!("256,192,{time},1,0,2:0:3:100:\n300,192,{time},1,0,3:0:4:100:\n");
    // A clap of another number at another volume gives the hit at 3000 ms numbered files.
    let clap = "300,192,3000,1,8,3:0:4:80:\n";
    write_new(&source, format!("{}{}{}{}{clap}", HEAD.replace("DIFF", "Hitsounds"), layers(1000), layers(2000), layers(3000)).as_bytes()).unwrap();
    // [Hard] has no object at 1000 ms, so the first sound plays there at 2000 ms only.
    let hard = scratch.path("dawsu! - Loud (Tests) [Hard].osu");
    write_new(&hard, format!("{}384,192,2000,1,0,0:0:0:0:\n128,192,3000,1,0,0:0:0:0:\n", HEAD.replace("DIFF", "Hard")).as_bytes()).unwrap();
    for name in ["soft-hitnormal3.wav", "drum-hitnormal4.wav", "drum-hitclap4.wav"] {
        let tone: Vec<i16> = (0..4800).map(|n| ((f64::from(n) * 0.13).cos() * 32_000.0) as i16).collect();
        write_new(&scratch.path(name), &wav16(48_000, 1, &tone)).unwrap();
    }
    let mut h = build_harness_with_size(&scratch, egui::vec2(1280.0, 720.0));
    open_copied_map(&mut h, source);
    open_export(&mut h);
    h.run_steps(10);

    let first = h.get_by_label_contains("Sound at 00:02.000 in [Hard]");
    let text = first.accesskit_node().label().or_else(|| first.accesskit_node().value()).unwrap();
    assert!(text.contains("dawsu! already turned it down"), "what Export did: {text}");
    assert!(!text.contains("dawsu-mix-"), "no name made of digits: {text}");
    let view = h.ctx.content_rect();
    assert_rect_in_viewport(first.rect(), view, "the first warning");
    assert!(first.rect().height() < 50.0, "at most three short lines: {:?}", first.rect());
    for label in ["My difficulties", ONE] {
        assert_rect_in_viewport(h.get_by_label(label).rect(), view, label);
    }
    assert!(h.query_by_label_contains("Lower the level slightly").is_none(), "one sound has one warning");

    h.get_by_label_contains("See all ").click();
    h.run_steps(60);
    assert!(h.query_by_label_contains("A time is the first hit that plays the sound.").is_some());
    let numbered: Vec<_> = h.query_all_by_label_contains("wav at 00:03.000 in [Hard]").map(|line| line.rect()).collect();
    assert!(!numbered.is_empty(), "a name that says something stays");
    assert_rect_in_viewport(numbered[0], view, "a warning in the list");
    assert_eq!(h.query_all_by_label_contains("Sound at 00:02.000 in [Hard]").count(), 2, "beside the button and in the list");
    assert_rect_in_viewport(h.get_by_label(ONE).rect(), view, ONE);
}
