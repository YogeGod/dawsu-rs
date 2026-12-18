//! Default Hitsounding mode (`Application::default_hitsound_mode` / `set_default_hitsound_mode`):
//! keeps interactive Hitsounds and Drums edits within osu!stable's 12 built-in skin lanes (zero
//! custom sample mixes, zero per-hit volume overrides) and switches the bottom volume controller
//! lane to Line mode while active, restoring the user's prior mode when turned off.

use crate::{Application, pending, sample_path};
use dawsu_editor_composer::default_mode::canonical_default_lanes;
use dawsu_hitsounding::{Lane, LaneSource};
use std::path::Path;

impl Application {
    /// Whether Default Hitsounding mode (osu!stable zero-mix editing) is active.
    pub fn default_hitsound_mode(&self) -> bool {
        self.shell.preferences.default_hitsound_mode
    }

    /// Toggles Default Hitsounding mode on or off, persisting the preference, syncing the open
    /// composer and default 12 skin lanes/clips, and switching the volume controller to Line mode
    /// while active (restoring the user's prior Line/Per-note choice when turned off).
    pub fn set_default_hitsound_mode(&mut self, on: bool) {
        if self.shell.preferences.default_hitsound_mode == on {
            if on {
                self.sync_default_hitsound_mode_on_document();
            }
            return;
        }
        self.shell.preferences.default_hitsound_mode = on;
        self.save_preferences();
        if on {
            if self.editor_view.prev_volume_line_mode.is_none() {
                self.editor_view.prev_volume_line_mode = Some(self.shell.preferences.volume_lane_line_mode);
            }
            self.set_volume_lane_line_mode(true);
        } else if let Some(prev) = self.editor_view.prev_volume_line_mode.take() {
            self.set_volume_lane_line_mode(prev);
        }
        self.sync_default_hitsound_mode_on_document();
        self.bump_view_revision();
    }

    /// Ensures the open document's composer reflects `preferences.default_hitsound_mode` and, when
    /// active, registers all 12 canonical default skin lanes (without marking the document dirty)
    /// and decodes any missing default skin audio clips so audition/playback work immediately.
    pub(crate) fn sync_default_hitsound_mode_on_document(&mut self) {
        let on = self.shell.preferences.default_hitsound_mode;
        let Some(doc) = self.doc_session.document.as_mut() else {
            return;
        };
        doc.composer.default_hitsound_mode = on;
        if !on {
            return;
        }
        let defaults_lanes = canonical_default_lanes();
        doc.composer.history.update_external(|hits| {
            for lane in &defaults_lanes {
                let was_hidden = hits.is_lane_hidden(lane);
                hits.ensure_virtual_lane(lane);
                if was_hidden {
                    hits.set_lane_hidden(lane, true);
                }
            }
        });
        for lane in &defaults_lanes {
            if !doc.composer.lanes.contains(lane) {
                doc.composer.lanes.push(lane.clone());
            }
        }
        let defaults = self.shell.preferences.default_samples.clone();
        let defaults_list = if defaults.is_dir() { pending::sample_folder(&defaults) } else { Vec::new() };
        let empty_pending = pending::Pending::default();
        let mut decoded_any = false;
        for id in &defaults_lanes {
            if self.playback.samples.contains_key(id) {
                continue;
            }
            let lane = Lane { identity: id.clone(), source: LaneSource::Skin };
            if let Ok(path) = sample_path(&lane, Path::new(""), &empty_pending, &defaults, &defaults_list)
                && let Ok(clip) = dawsu_audio::decode(&path)
            {
                self.playback.samples.insert(id.clone(), clip);
                decoded_any = true;
            }
        }
        if decoded_any {
            self.sync_audio();
        }
    }
}

impl crate::drum_view::DrumView {
    /// Synchronizes the Drums tab kit with `Application::default_hitsound_mode`: snapshots the
    /// diff's prior `Kit` and activates `Default osu! kit (12 skin sounds)` when toggled ON, and
    /// restores every saved `Kit` when toggled OFF.
    pub fn sync_default_hitsound_mode(&mut self, app: &mut Application) -> bool {
        let on = app.default_hitsound_mode();
        if on == self.last_default_hitsound_mode {
            return false;
        }
        let Some(path) = app.document().map(|d| d.path.clone()) else {
            return false;
        };
        self.last_default_hitsound_mode = on;
        if on {
            let prev = self.per_diff.get(&path).cloned();
            self.default_mode_saved_kit.entry(path.clone()).or_insert(prev);
            let lanes = crate::drum_view::visible_lanes(app);
            if let Ok(preset) = crate::drum_library::read_and_bind_builtin(dawsu_hitsounding::drums::DEFAULT_OSU_KIT_NAME, &lanes) {
                self.per_diff.insert(path, crate::drum_view::Kit { preset, enabled: true, auto_detected: false });
            }
        } else {
            for (saved_path, saved) in self.default_mode_saved_kit.drain() {
                match saved {
                    Some(kit) => {
                        self.per_diff.insert(saved_path, kit);
                    }
                    None => {
                        self.per_diff.remove(&saved_path);
                    }
                }
            }
        }
        self.show_active_row_lanes(app);
        self.sync_app(app);
        self.bump_revision();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_editor::tools::ToolTarget;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
    use dawsu_hitsounding::compile::mix_reason;
    use dawsu_test_support::Scratch;
    use std::fs;
    use std::time::{Duration, Instant};

    fn open_minimal_map(scratch: &Scratch) -> Application {
        let path = scratch.path("DefaultMode.osu");
        let raw = concat!(
            "osu file format v14\r\n",
            "[General]\r\nMode:0\r\n",
            "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
            "[TimingPoints]\r\n0,500,4,1,0,80,1,0\r\n",
            "[HitObjects]\r\n",
            "256,192,1000,1,0,0:0:0:0:\r\n",
            "256,192,1500,1,0,0:0:0:0:\r\n",
        );
        fs::write(&path, raw).unwrap();
        let mut app = Application::headless_persistent(scratch.path("data"));
        app.request_open(path);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.jobs.busy {
            app.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        app
    }

    #[test]
    fn toggle_default_mode_switches_volume_line_and_shows_12_canonical_lanes() {
        let scratch = Scratch::new("default-mode-toggle");
        let mut app = open_minimal_map(&scratch);
        assert!(!app.default_hitsound_mode());
        assert!(!app.preferences().volume_lane_line_mode);

        app.set_default_hitsound_mode(true);
        assert!(app.default_hitsound_mode());
        assert!(app.preferences().volume_lane_line_mode, "toggling ON must switch to Line volume mode");

        let doc = app.document().unwrap();
        let (rows, backing) = crate::presentation::lane_header_rows(doc, &|_| false);
        assert_eq!(rows.len(), 12, "Default mode projects exactly the 12 canonical skin lanes");
        assert!(backing.is_empty());

        // Place conflicting additions and verify zero MixReason.
        let soft_whistle = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(0) };
        let drum_clap = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
        let row_sw = doc.composer.lanes.iter().position(|l| l == &soft_whistle).unwrap() as i32;
        let row_dc = doc.composer.lanes.iter().position(|l| l == &drum_clap).unwrap() as i32;
        {
            let c = &mut app.doc_session.document.as_mut().unwrap().composer;
            c.insert(SongTime::from_ms(1000.0), row_sw);
            c.insert(SongTime::from_ms(1000.0), row_dc);
        }
        let m = &app.document().unwrap().composer.hitsounds().moments()[0];
        let layers: Vec<_> = m.hits().map(|l| (l.clone(), m.hit_volume(l))).collect();
        assert_eq!(mix_reason(&layers), None);
        assert!(!m.has_hit_volume_overrides());

        // Toggle OFF restores prior volume line mode.
        app.set_default_hitsound_mode(false);
        assert!(!app.default_hitsound_mode());
        assert!(!app.preferences().volume_lane_line_mode, "toggling OFF must restore prior volume mode");
    }

    #[test]
    fn default_mode_preserves_hidden_lanes_and_syncs_drum_view_kit() {
        let scratch = Scratch::new("default-mode-hidden-and-drum-kit");
        let mut app = open_minimal_map(&scratch);
        let soft_whistle = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(0) };
        app.doc_session.document.as_mut().unwrap().composer.history.update_external(|h| {
            h.ensure_virtual_lane(&soft_whistle);
            h.set_lane_hidden(&soft_whistle, true);
        });
        assert!(app.document().unwrap().composer.hitsounds().is_lane_hidden(&soft_whistle));

        let mut drum_view = crate::drum_view::DrumView::for_editor();
        drum_view.sync_on_document_open(&mut app);
        let before_kit = drum_view.active_map(&app).map(|m| m.name.clone());

        app.set_default_hitsound_mode(true);
        drum_view.sync_on_document_open(&mut app);
        assert_eq!(
            drum_view.active_map(&app).map(|m| m.name.as_str()),
            Some(dawsu_hitsounding::drums::DEFAULT_OSU_KIT_NAME),
            "Drums tab must bind Default osu! kit while Default mode is ON"
        );
        assert!(app.document().unwrap().composer.hitsounds().is_lane_hidden(&soft_whistle), "toggling Default mode ON must not mutate hidden_lanes");

        app.set_default_hitsound_mode(false);
        drum_view.sync_on_document_open(&mut app);
        assert_eq!(drum_view.active_map(&app).map(|m| m.name.clone()), before_kit, "Drums tab must restore prior kit when toggled OFF");
        assert!(app.document().unwrap().composer.hitsounds().is_lane_hidden(&soft_whistle), "hidden_lanes must remain intact after toggling Default mode OFF");
    }
}
