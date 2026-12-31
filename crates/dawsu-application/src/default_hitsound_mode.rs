//! Default Hitsounding mode: Hitsounds and Drums edits stay within osu!stable's 12 built-in skin
//! lanes, without sample mixes or per-hit volumes.

use crate::{Application, pending, sample_path};
use dawsu_editor_composer::default_mode::canonical_default_lanes;
use dawsu_hitsounding::{Lane, LaneSource};
use std::path::Path;

impl Application {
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
#[path = "../../../tests/crates/dawsu-application/unit/default_hitsound_mode.rs"]
mod tests;
