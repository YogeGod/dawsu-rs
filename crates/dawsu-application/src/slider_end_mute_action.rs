//! Open-difficulty 1-click "Mute empty slider ends" action (Wave 2 Task 4).
//!
//! Kept in its own focused module so `app_editing.rs` stays under the workspace LOC ratchet.
//! Delegates eligibility & muting to `dawsu_hitsounding::slider_end_mute` so Export and the
//! Difficulty Inspector share one source of truth.

use crate::Application;
use dawsu_hitsounding::slider_end_mute::{apply_slider_end_mutes, default_open_diff_mute_options, find_unmuted_empty_slider_ends};

impl Application {
    /// Counts how many unmuted empty slider tails (`>= 0.5` beats, no non-hitnormal additions,
    /// not already at 5% volume) the open difficulty has. Returns `0` when no difficulty is open
    /// or when viewing a `[Hitsounds]` difficulty (`hs_mode == true`).
    pub fn count_unmuted_empty_slider_ends(&self) -> usize {
        let Some(doc) = self.doc_session.document.as_ref() else {
            return 0;
        };
        if doc.hs_mode {
            return 0;
        }
        let opts = default_open_diff_mute_options();
        find_unmuted_empty_slider_ends(doc.composer.hitsounds(), &doc.file, &opts).len()
    }

    /// Mutes all unmuted empty slider ends in the open difficulty to 5% volume as a single Undo
    /// transaction (`"Mute empty slider ends"`).
    ///
    /// Strictly idempotent: when `0` candidates remain (or on a `[Hitsounds]` difficulty), makes
    /// no edit, creates no Undo entry, and does not dirty the document.
    pub fn mute_empty_slider_ends(&mut self) -> Result<usize, String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current operation before muting slider ends.".into());
        }
        let Some(doc) = self.doc_session.document.as_mut() else {
            return Err("Open a difficulty first.".into());
        };
        if doc.hs_mode {
            self.shell.status = "No unmuted empty slider ends found".into();
            return Ok(0);
        }
        let opts = default_open_diff_mute_options();
        let candidates = find_unmuted_empty_slider_ends(doc.composer.hitsounds(), &doc.file, &opts);
        if candidates.is_empty() {
            self.shell.status = "No unmuted empty slider ends found".into();
            return Ok(0);
        }
        let mut changed = 0usize;
        doc.composer.apply("Mute empty slider ends", |hits| {
            changed = apply_slider_end_mutes(hits, &candidates);
        });
        if changed == 0 {
            self.shell.status = "No unmuted empty slider ends found".into();
            return Ok(0);
        }
        let noun = if changed == 1 { "empty slider end" } else { "empty slider ends" };
        self.shell.status = format!("Muted {changed} {noun} (5% volume)");
        self.refresh_recovery_edit();
        self.sync_audio();
        self.bump_view_revision();
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    fn write_slider_map(scratch: &Scratch, name: &str) -> std::path::PathBuf {
        let text = concat!(
            "osu file format v14\r\n",
            "[General]\r\nAudioFilename: audio.mp3\r\nMode: 0\r\n",
            "[Metadata]\r\nTitle: Sliders\r\nArtist: Test\r\nCreator: Test\r\nVersion: Hard\r\n",
            "[Difficulty]\r\nSliderMultiplier: 1.4\r\nSliderTickRate: 1\r\n",
            "[TimingPoints]\r\n0,500,4,1,0,80,1,0\r\n",
            "[HitObjects]\r\n",
            // 1-beat unaccented slider (tail at 1500 -> mute)
            "100,192,1000,2,0,L|240:192,1,140,0|0,0:0|0:0,0:0:0:0:\r\n",
            // 1-beat accented slider (clap on tail at 2500 -> keep)
            "100,192,2000,2,0,L|240:192,1,140,0|8,0:0|0:0,0:0:0:0:\r\n",
            // 0.25-beat short slider (tail at 3125 -> keep)
            "100,192,3000,2,0,L|135:192,1,35,0|0,0:0|0:0,0:0:0:0:\r\n",
        );
        let p = scratch.path(name);
        std::fs::write(&p, text.as_bytes()).unwrap();
        p
    }

    fn open_headless(scratch: &Scratch, path: &std::path::Path) -> Application {
        let mut app = Application::headless();
        let data = scratch.path("data");
        app.shell.data_root = data.clone();
        app.doc_session.project_root = Some(data.join("projects"));
        app.request_open(path.to_path_buf());
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.jobs.busy || app.doc_session.document.is_none() {
            app.poll();
            assert!(Instant::now() < deadline, "open did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        app
    }

    #[test]
    fn mute_empty_slider_ends_is_single_undo_step_and_idempotent() {
        let scratch = Scratch::new("slider-end-mute-action");
        let path = write_slider_map(&scratch, "Test - Sliders (Test) [Hard].osu");
        let mut app = open_headless(&scratch, &path);

        assert_eq!(app.count_unmuted_empty_slider_ends(), 1);
        assert!(!app.has_dirty_beatmap());
        let initial_hist = app.document().unwrap().composer.history.steps().len();

        let muted = app.mute_empty_slider_ends().expect("mute");
        assert_eq!(muted, 1);
        assert_eq!(app.count_unmuted_empty_slider_ends(), 0);
        assert!(app.has_dirty_beatmap());
        let after_hist = app.document().unwrap().composer.history.steps().len();
        assert_eq!(after_hist, initial_hist + 1, "one undo entry");
        assert_eq!(app.document().unwrap().composer.history.steps().last().copied(), Some("Mute empty slider ends"));

        // Second click is a strict no-op: no extra undo entry.
        let again = app.mute_empty_slider_ends().expect("repeat");
        assert_eq!(again, 0);
        assert_eq!(app.status(), "No unmuted empty slider ends found");
        assert_eq!(app.document().unwrap().composer.history.steps().len(), after_hist);

        // Single Undo restores original volume & candidate count.
        app.command("undo");
        assert_eq!(app.count_unmuted_empty_slider_ends(), 1);
        let tail_vol = app.document().unwrap().composer.hitsounds().moments().iter().find(|m| (m.time().ms() - 1500.0).abs() < 1.0).unwrap().volume();
        assert_eq!(tail_vol, 80);
    }

    #[test]
    fn mute_empty_slider_ends_is_noop_on_hitsounds_mode() {
        let scratch = Scratch::new("slider-end-mute-hs-mode");
        let path = write_slider_map(&scratch, "Test - Sliders (Test) [Hitsounds].osu");
        let mut app = open_headless(&scratch, &path);
        app.set_hs_mode(true);

        assert_eq!(app.count_unmuted_empty_slider_ends(), 0);
        assert_eq!(app.mute_empty_slider_ends().expect("noop"), 0);
        assert!(!app.has_dirty_beatmap());
    }
}
