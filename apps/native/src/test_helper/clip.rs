//! The worker's side of "Record a bug" (plan 3.5, S4): takes the pictures the egui thread hands
//! over, crops and encodes each one at once (`dawsu_test_helper::recording::Recorder`), and
//! writes the bug folder on Save. Runs on the helper's worker thread only, never on the egui
//! thread.

use super::recorder::{Counters, Shot};
use dawsu_test_helper::bug::{self, AppState, BugError, SavedBug};
use dawsu_test_helper::protocol::Rect as WireRect;
use dawsu_test_helper::recording::{EndReason, RawFrame, Recorder};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How often the worker looks for pictures while a recording runs (a picture comes every 250 ms;
/// a short wait keeps at most one full picture in the worker).
pub(crate) const PUMP_EVERY: Duration = Duration::from_millis(15);

/// One recording on the worker, from Record to Save or Discard.
pub(crate) struct Clip {
    shots: Receiver<Shot>,
    counters: Arc<Counters>,
    rec: Recorder,
    started: Instant,
    /// The end was told to the panel.
    told: bool,
}

impl Clip {
    pub(crate) fn new(shots: Receiver<Shot>, counters: Arc<Counters>, box_points: WireRect) -> Clip {
        Clip { shots, counters, rec: Recorder::new(box_points), started: Instant::now(), told: false }
    }

    /// The egui thread stopped asking after `asked` pictures.
    pub(crate) fn finish_asking(&mut self, asked: u32, stopped: bool) {
        self.rec.finish_asking(asked, stopped);
    }

    /// Takes the pictures that came, one at a time (each full picture is dropped once cropped).
    /// Returns the kept count and the reason once, when the recording ends.
    pub(crate) fn pump(&mut self) -> Option<(u32, EndReason)> {
        let ms = |d: Duration| u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
        while let Ok(shot) = self.shots.try_recv() {
            let [width, height] = shot.image.size.map(|v| u32::try_from(v).unwrap_or(0));
            let frame = RawFrame { rgba: shot.image.as_raw(), width, height, pixels_per_point: shot.pixels_per_point };
            self.rec.push(frame, ms(self.started.elapsed()));
        }
        // `delivered` is counted after `dropped` (see `Deliver::deliver`): read it in that order.
        self.rec.set_dropped(self.counters.dropped.load(Ordering::SeqCst));
        let end = self.rec.tick(ms(self.started.elapsed()))?;
        if std::mem::replace(&mut self.told, true) {
            return None;
        }
        Some((self.rec.frames().len() as u32, end))
    }

    /// True until the end was told to the panel.
    pub(crate) fn running(&self) -> bool {
        !self.told
    }

    /// Writes the bug folder under `bugs_root`.
    pub(crate) fn save(&self, bugs_root: &Path, note: &str, state: &AppState) -> Result<SavedBug, BugError> {
        let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        bug::write_bug(bugs_root, now_ms, &self.rec, note, state)
    }
}

#[cfg(test)]
mod tests {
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
}
