use super::*;
use crate::debug_drawer::test_helper::recorder::{CHANNEL_SLOTS, Deliver};
use dawsu_test_helper::bug::BugMeta;
use dawsu_test_support::Scratch;
use eframe::egui::{Color32, ColorImage};
use std::sync::mpsc::sync_channel;

#[test]
fn pictures_dropped_by_a_full_channel_land_in_meta_json() {
    let (tx, shots) = sync_channel(CHANNEL_SLOTS);
    let counters = Arc::new(Counters::default());
    let picture = Arc::new(ColorImage::filled([200, 100], Color32::from_rgb(10, 20, 30)));
    for _ in 0..6 {
        Deliver::for_test(Some(tx.clone()), 1.0, Arc::clone(&counters)).deliver(Arc::clone(&picture));
    }
    let mut clip = Clip::new(shots, counters, WireRect { min: [10.0, 10.0], max: [60.0, 40.0] });
    clip.finish_asking(6, false);
    assert_eq!(clip.pump(), Some((4, EndReason::Done)), "4 kept and 2 dropped account for the 6 asked");
    assert_eq!(clip.pump(), None, "the end is told once");
    assert!(!clip.running());
    let scratch = Scratch::new("helper-clip-dropped");
    let saved = clip.save(&scratch.path("bugs"), "note", &AppState::default()).unwrap();
    let meta: BugMeta = serde_json::from_slice(&std::fs::read(saved.dir.join("meta.json")).unwrap()).unwrap();
    assert_eq!((meta.frame_count, meta.dropped, meta.end_reason), (4, 2, Some(EndReason::Done)));
    assert!(meta.frames.iter().all(|f| [f.width, f.height] == [50, 30]));
}
