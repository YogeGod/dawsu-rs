//! Owner bug: the Start screen's Songs folder list showed only one row of cards, cut mid-card,
//! while Recent took the rest of the window. The list must show several full songs of the Songs
//! folder and Recent must stay compact.

use super::build_harness_with_size;
use crate::Native;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;

const PROBE: &str = "Height Probe";

/// A Songs folder with `count` one-difficulty mapsets named "Height Probe NN".
pub(crate) fn songs_folder(scratch: &Scratch, count: usize) -> PathBuf {
    let songs = scratch.path("Songs");
    std::fs::create_dir_all(&songs).expect("create Songs folder");
    for i in 0..count {
        let dir = songs.join(format!("{i:03} {PROBE} {i:02}"));
        std::fs::create_dir_all(&dir).expect("create mapset folder");
        let osu = format!(
            "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nMode: 0\n\n[Metadata]\nTitle:{PROBE} {i:02}\nArtist:Tester\nCreator:Tests\nVersion:Normal\nBeatmapID:0\nBeatmapSetID:-1\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,2,0,70,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n"
        );
        std::fs::write(dir.join("Tester - Probe (Tests) [Normal].osu"), osu).expect("write .osu");
    }
    songs
}

/// The songs of the Songs folder that are drawn (the list only draws visible rows), from the top.
fn song_rows(harness: &Harness<'_, Native>) -> Vec<egui::Rect> {
    let mut rows: Vec<egui::Rect> = harness.query_all_by_label_contains(&format!("Song: {PROBE}")).map(|n| n.rect()).collect();
    rows.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
    rows
}

fn start_with_songs(size: egui::Vec2, mapsets: usize, recent: usize) -> (Scratch, Harness<'static, Native>) {
    let scratch = Scratch::new("kittest-start-songs-height");
    let songs = songs_folder(&scratch, mapsets);
    let mut harness = build_harness_with_size(&scratch, size);
    let gone: Vec<PathBuf> = (0..recent).map(|i| scratch.path(&format!("gone/Map {i} [Hard].osu"))).collect();
    harness.state_mut().app.update_preferences(|p| {
        p.songs_folder = songs;
        p.recent = gone;
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while (mapsets > 0 && song_rows(&harness).is_empty()) || (mapsets == 0 && harness.query_by_label_contains("No mapsets found").is_none()) {
        assert!(std::time::Instant::now() < deadline, "the Songs search never answered");
        harness.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    harness.run_steps(4);
    (scratch, harness)
}

/// How many songs of the Songs folder show whole over the bottom line.
fn whole_songs(harness: &Harness<'_, Native>, window_h: f32) -> usize {
    song_rows(harness).iter().filter(|row| row.height() > 43.0 && row.max.y <= window_h - 32.0).count()
}

#[test]
fn at_least_three_whole_songs_of_the_folder_show_under_a_full_recent_list() {
    for height in [800.0, 720.0] {
        let (_scratch, harness) = start_with_songs(egui::vec2(1280.0, height), 40, 12);
        let songs = whole_songs(&harness, height);
        assert!(songs >= 3, "{songs} whole songs at 1280x{height}");
    }
}

#[test]
fn songs_fill_a_tall_window_and_recent_stays_compact() {
    let (_scratch, harness) = start_with_songs(egui::vec2(1280.0, 1400.0), 40, 12);
    let songs = whole_songs(&harness, 1400.0);
    assert!(songs >= 18, "{songs} whole songs in a 1400 px window");
    // Recent (12 maps) is capped, so the Songs folder starts in the upper half.
    let heading = harness.query_by_label("Songs folder").expect("Songs folder heading").rect().min.y;
    assert!(heading < 500.0, "the Songs folder starts at {heading}");
}

#[test]
fn an_empty_songs_folder_still_shows_its_empty_state() {
    let (_scratch, harness) = start_with_songs(egui::vec2(1280.0, 720.0), 0, 3);
    assert!(harness.query_by_label_contains("No mapsets found").is_some());
    assert!(harness.query_by_label("Recent").is_some());
}
