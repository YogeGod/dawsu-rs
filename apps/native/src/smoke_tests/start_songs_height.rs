//! Owner bug: the Start screen's Songs folder card list showed only one row of cards, cut
//! mid-card, while Recent took the rest of the window. The card list must fill the free height
//! (several full rows) and Recent must stay compact.

use super::build_harness_with_size;
use crate::Native;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;

const PROBE: &str = "Height Probe";

/// A Songs folder with `count` one-difficulty mapsets named "Height Probe NN".
pub(super) fn songs_folder(scratch: &Scratch, count: usize) -> PathBuf {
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

/// Top edges of the rows of Songs cards that are drawn (the list only draws visible rows).
fn card_row_tops(harness: &Harness<'_, Native>) -> Vec<f32> {
    let mut tops: Vec<f32> = harness.query_all_by_label_contains(PROBE).map(|n| n.rect().min.y).collect();
    tops.sort_by(f32::total_cmp);
    tops.dedup_by(|a, b| (*a - *b).abs() < 2.0);
    tops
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
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while (mapsets > 0 && card_row_tops(&harness).is_empty()) || (mapsets == 0 && harness.query_by_label_contains("No mapsets found").is_none()) {
        assert!(std::time::Instant::now() < deadline, "the Songs search never answered");
        harness.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    harness.run_steps(4);
    (scratch, harness)
}

/// Height from the first row of Songs cards down to the Recent heading (the card list's height),
/// and where the Recent heading starts.
fn songs_list_height(harness: &Harness<'_, Native>) -> (f32, f32) {
    let first = card_row_tops(harness)[0];
    let recent = harness.query_by_label("Recent").expect("Recent heading").rect().min.y;
    (recent - first, recent)
}

const THREE_ROWS: f32 = 3.0 * 122.0;

#[test]
fn songs_folder_cards_show_at_least_three_full_rows_at_1280x800() {
    let (_scratch, harness) = start_with_songs(egui::vec2(1280.0, 800.0), 40, 12);
    let (list_h, _) = songs_list_height(&harness);
    assert!(list_h >= THREE_ROWS, "the Songs folder list must be at least 3 card rows ({THREE_ROWS} px) tall at 1280x800, it is {list_h} px");
}

#[test]
fn songs_folder_cards_keep_three_full_rows_in_a_720_px_window() {
    let (_scratch, harness) = start_with_songs(egui::vec2(1280.0, 720.0), 40, 12);
    let (list_h, _) = songs_list_height(&harness);
    assert!(list_h >= THREE_ROWS, "the Songs folder list must be at least 3 card rows tall at 1280x720, it is {list_h} px");
}

#[test]
fn songs_folder_cards_fill_a_tall_window_and_recent_stays_compact() {
    let (_scratch, harness) = start_with_songs(egui::vec2(1280.0, 1400.0), 40, 12);
    let (list_h, recent_top) = songs_list_height(&harness);
    assert!(list_h >= 4.0 * 122.0, "the Songs folder list must fill a 1400 px window, it is {list_h} px");
    // Recent (12 maps) is capped at three rows and the list takes the rest (in whole card rows),
    // so the Recent heading sits near the window bottom.
    assert!((1400.0 - 260.0..=1400.0 - 40.0).contains(&recent_top), "Recent must be a compact block at the bottom, it starts at {recent_top}");
}

#[test]
fn an_empty_songs_folder_still_shows_its_empty_state() {
    let (_scratch, harness) = start_with_songs(egui::vec2(1280.0, 720.0), 0, 3);
    assert!(harness.query_by_label_contains("No mapsets found").is_some());
    assert!(harness.query_by_label("Recent").is_some());
}
