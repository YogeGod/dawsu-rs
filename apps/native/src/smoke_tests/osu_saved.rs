//! Opening a map that osu! saved since the last Save here: which layered hits changed is said in a
//! message that stays, and nothing is said when all of them came back.

use super::{build_harness, open_copied_map, settle_jobs};
use crate::Native;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV;
use dawsu_test_support::Scratch;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::path::{Path, PathBuf};

const MAP: &str = "osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,5,70,1,0\n[HitObjects]\n256,192,1000,1,8,1:1:5:70:\n128,192,2300,1,8,1:1:5:70:\n64,192,3700,1,8,1:1:5:70:\n";

/// A sound that is not silent, so that two volumes need a mix.
fn tone(value: i16) -> Vec<u8> {
    let mut wav = STANDARD_SILENT_WAV.to_vec();
    let frames = 480_u32;
    wav[4..8].copy_from_slice(&(36 + frames * 2).to_le_bytes());
    wav[40..44].copy_from_slice(&(frames * 2).to_le_bytes());
    wav.extend((0..frames).flat_map(|_| value.to_le_bytes()));
    wav
}

/// A map with three layered hits, saved here and closed.
fn saved(scratch: &Scratch) -> PathBuf {
    let folder = scratch.path("mapset");
    fs::create_dir(&folder).unwrap();
    let map = folder.join("a [Hard].osu");
    fs::write(&map, MAP).unwrap();
    fs::write(folder.join("normal-hitnormal5.wav"), tone(8000)).unwrap();
    fs::write(folder.join("normal-hitclap5.wav"), tone(4000)).unwrap();
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, map.clone());
    let app = &mut harness.state_mut().app;
    let normal = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(5) };
    app.command("selectAll");
    app.set_selection_lane_scope(Some([normal].into())).unwrap();
    app.selection_volume(30, false);
    app.save();
    settle_jobs(&mut harness, "save the layered hits");
    assert_eq!(harness.state().app.error(), None);
    assert!(!harness.state().app.is_dirty());
    map
}

fn reopened(scratch: &Scratch, map: &Path) -> Harness<'static, Native> {
    let mut harness = build_harness(scratch);
    open_copied_map(&mut harness, map.to_path_buf());
    // Longer than a message that goes away by itself: five seconds at 60 frames each.
    harness.run_steps(6 * 60);
    harness
}

fn shows(harness: &Harness<'_, Native>, text: &str) -> bool {
    harness.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn a_hit_that_osu_changed_is_named_in_a_message_that_stays() {
    let scratch = Scratch::new("kittest-osu-changed-one");
    let map = saved(&scratch);
    let text = fs::read_to_string(&map).unwrap();
    let line = text.lines().find(|line| line.starts_with("128,192,2300,")).unwrap();
    fs::write(&map, text.replace(line, "128,192,2300,1,0,1:1:5:44:")).unwrap();
    let mut harness = reopened(&scratch, &map);
    assert!(shows(&harness, "1 hit changed in osu!"));
    assert!(shows(&harness, "It now plays what osu! saved, without your layers: 00:02.300. All other hits are as you left them."));
    super::project_file::shoot(&mut harness, "osu-changed-one");
    harness.get_by_label("Dismiss").click();
    harness.run_steps(3);
    assert!(!shows(&harness, "1 hit changed in osu!"), "it goes when it is closed, and does not come back");
}

#[test]
fn only_the_message_about_the_newest_open_stays() {
    let scratch = Scratch::new("kittest-osu-changed-again");
    let map = saved(&scratch);
    let quieter = |start: &str| {
        let text = fs::read_to_string(&map).unwrap();
        let line = text.lines().find(|line| line.starts_with(start)).unwrap();
        fs::write(&map, text.replace(line, &format!("{start}1,0,1:1:5:44:"))).unwrap();
    };
    quieter("128,192,2300,");
    let mut harness = reopened(&scratch, &map);
    assert!(shows(&harness, "1 hit changed in osu!"));
    // osu! saves again while dawsu! is open.
    quieter("64,192,3700,");
    open_copied_map(&mut harness, map.clone());
    harness.run_steps(3);
    assert!(shows(&harness, "2 hits changed in osu!"));
    assert!(!shows(&harness, "1 hit changed in osu!"), "the message before it is over");
    let other = map.with_file_name("a [Easy].osu");
    fs::write(&other, MAP.replace("Hard", "Easy")).unwrap();
    open_copied_map(&mut harness, other);
    harness.run_steps(3);
    assert!(!shows(&harness, "changed in osu!"), "it was about the other map");
}

#[test]
fn nothing_is_said_when_every_layered_hit_came_back() {
    let scratch = Scratch::new("kittest-osu-changed-none");
    let map = saved(&scratch);
    fs::write(&map, format!("{}300,50,9000,1,0,0:0:0:0:\n", fs::read_to_string(&map).unwrap())).unwrap();
    let harness = reopened(&scratch, &map);
    assert!(!shows(&harness, "changed in osu!") && !shows(&harness, "were not put back"));
    assert!(harness.state().app.warnings().is_empty(), "{:?}", harness.state().app.warnings());
}
