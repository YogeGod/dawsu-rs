use super::Application;
use dawsu_editor_composer::SelectionScaleScope;
pub use dawsu_editor_composer::{PatternStampOptions, RangeOperation, VolumeScope};
use std::path::Path;

pub enum TimelineEdit {
    Quantize(f64),
    MoveSelectionStart(f64),
    Repeat {
        copies: u32,
        gap_steps: u32,
    },
    Range {
        operation: RangeOperation,
        offset: f64,
        rows: Option<Vec<usize>>,
    },
    Scale {
        scope: VolumeScope,
        low: i32,
        high: i32,
        percent: f64,
    },
}

impl Application {
    pub fn requested_edit(&self) -> Option<&'static str> {
        self.edit_dialog
    }

    pub fn take_requested_edit(&mut self) -> Option<&'static str> {
        let taken = self.edit_dialog.take();
        if taken.is_some() {
            self.bump_view_revision();
        }
        taken
    }

    pub fn quantize_strength(&self) -> f64 {
        self.quantize_strength
    }

    pub fn cancel_timeline_edit(&mut self) {
        if self.edit_dialog.take().is_some() {
            self.bump_view_revision();
        }
    }

    pub fn apply_timeline_edit(&mut self, path: &Path, edit: TimelineEdit) {
        self.cancel_timeline_edit();
        if self.busy || self.is_stroke_open() {
            return;
        }
        let Some(document) = self.document.as_mut().filter(|doc| doc.path == path) else {
            return;
        };
        let composer = &mut document.composer;
        let changed = match edit {
            TimelineEdit::Quantize(strength) if strength.is_finite() => {
                self.quantize_strength = strength.clamp(1.0, 100.0);
                composer.quantize_with_strength(self.quantize_strength)
            }
            TimelineEdit::Quantize(_) => false,
            TimelineEdit::MoveSelectionStart(position) => composer.move_selection_start(position),
            TimelineEdit::Repeat { copies, gap_steps } => {
                composer.repeat_selected(copies, gap_steps)
            }
            TimelineEdit::Range {
                operation,
                offset,
                rows,
            } => composer.edit_marked_range(operation, offset, rows.as_deref()),
            TimelineEdit::Scale {
                scope,
                low,
                high,
                percent,
            } => composer.scale_by_volume(scope, low, high, percent),
        };
        if !changed {
            self.status = "No matching hits changed".into();
        }
        self.bump_view_revision();
    }

    pub fn pattern_stamp(&mut self, options: PatternStampOptions) -> usize {
        self.cancel_timeline_edit();
        if self.busy || self.is_stroke_open() {
            return 0;
        }
        let Some(document) = self.document.as_mut() else {
            return 0;
        };
        let count = document.composer.pattern_stamp(&options);
        if count == 0 {
            self.status = "No matching hits changed".into();
        }
        self.bump_view_revision();
        count
    }

    /// Scales volumes in the current selection by `percent` (e.g. `50.0` halves, `120.0` boosts),
    /// respecting the active `SelectionVolumeScope`. Records one undo step, syncs audio, bumps
    /// `view_revision`, and marks recovery state dirty when any hit changes.
    pub fn scale_selection_volume(&mut self, percent: f64) -> bool {
        if self.busy || self.is_stroke_open() {
            return false;
        }
        let scope = self.selection_volume_scope.clone();
        let changed = self.document.as_mut().is_some_and(|d| {
            let composer_scope = match &scope {
                crate::SelectionVolumeScope::SelectedHits => SelectionScaleScope::SelectedHits,
                crate::SelectionVolumeScope::AllLanes => SelectionScaleScope::AllLanes,
                crate::SelectionVolumeScope::SelectedLanes(lanes) => {
                    SelectionScaleScope::SelectedLanes(lanes)
                }
            };
            d.composer.scale_selection_volume(percent, composer_scope)
        });
        if changed {
            self.sync_audio();
            self.bump_view_revision();
            self.refresh_recovery_edit();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OpenSource, SelectionVolumeScope};
    use dawsu_editor_composer::HitKey;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
    use dawsu_hitsounding::MomentId;
    use dawsu_test_support::Scratch;
    use std::collections::BTreeSet;

    fn open_test_app(name: &str) -> (Scratch, Application) {
        let scratch = Scratch::new(name);
        let map_dir = scratch.path("mapset");
        std::fs::create_dir_all(&map_dir).unwrap();
        let map_path = map_dir.join("Artist - Song (Mapper) [Hard].osu");
        let osu = concat!(
            "osu file format v14\r\n",
            "[General]\r\nMode:0\r\n",
            "[Metadata]\r\nArtist:Artist\r\nTitle:Song\r\nCreator:Mapper\r\nVersion:Hard\r\n",
            "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
            "[TimingPoints]\r\n0,500,4,1,0,100,1,0\r\n",
            "[HitObjects]\r\n",
            "256,192,1000,1,8,0:0:0:0:\r\n",
            "256,192,2000,1,8,0:0:0:0:\r\n",
        );
        std::fs::write(&map_path, osu.as_bytes()).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.open_now(OpenSource::Map(map_path));
        while app.document().is_none() || app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        app.reset_fresh_open_for_tests();
        (scratch, app)
    }

    fn std_lane(sound: Hitsound) -> SampleIdentity {
        SampleIdentity::Standard {
            set: SampleSet::Normal,
            sound: Sound::Hit(sound),
            index: CustomIndex::new(0),
        }
    }

    #[test]
    fn scale_selection_volume_covers_all_scopes_audio_sync_revision_and_undo() {
        let (_scratch, mut app) = open_test_app("scale-selection-volume-app");
        let normal = std_lane(Hitsound::Normal);
        let clap = std_lane(Hitsound::Clap);

        // Set known volumes: moment 0 -> normal=80, clap=60; moment 1 -> normal=80, clap=60.
        {
            let composer = &mut app.document.as_mut().unwrap().composer;
            composer.apply("Seed volumes", |hits| {
                hits.set_volume(MomentId(0), 80);
                hits.set_hit_volume(MomentId(0), &clap, 60);
                hits.set_volume(MomentId(1), 80);
                hits.set_hit_volume(MomentId(1), &clap, 60);
            });
            composer
                .selected
                .replace([HitKey { moment: 0, lane: normal.clone() }]);
        }

        // Invalid percentages are rejected without changing view_revision.
        let tok0 = app.view_state_token();
        assert!(!app.scale_selection_volume(f64::NAN));
        assert!(!app.scale_selection_volume(-5.0));
        assert_eq!(app.view_state_token(), tok0);

        // SelectedHits: scales only selected `normal` at moment 0; bumps view_revision & syncs audio.
        app.set_selection_volume_scope(SelectionVolumeScope::SelectedHits)
            .unwrap();
        app.cached_version = u64::MAX;
        let tok_before = app.view_state_token();
        assert!(app.scale_selection_volume(50.0));
        assert_ne!(app.view_state_token(), tok_before);
        let doc = app.document().unwrap();
        assert_eq!(app.cached_version, doc.composer.history.version());
        assert_eq!(doc.composer.hitsounds().moment(MomentId(0)).hit_volume(&normal), 40);
        assert_eq!(doc.composer.hitsounds().moment(MomentId(0)).hit_volume(&clap), 60);
        assert_eq!(doc.composer.hitsounds().moment(MomentId(1)).hit_volume(&normal), 80);
        assert_eq!(doc.composer.hitsounds().moment(MomentId(1)).hit_volume(&clap), 60);

        // Single-step Undo / Redo.
        app.command("undo");
        assert_eq!(
            app.document().unwrap().composer.hitsounds().moment(MomentId(0)).hit_volume(&normal),
            80
        );
        app.command("redo");
        assert_eq!(
            app.document().unwrap().composer.hitsounds().moment(MomentId(0)).hit_volume(&normal),
            40
        );
        app.command("undo");

        // AllLanes: scales all lanes at moment 0 only; moment 1 stays untouched.
        app.document
            .as_mut()
            .unwrap()
            .composer
            .selected
            .replace([HitKey { moment: 0, lane: normal.clone() }]);
        app.set_selection_volume_scope(SelectionVolumeScope::AllLanes)
            .unwrap();
        assert!(app.scale_selection_volume(50.0));
        let doc = app.document().unwrap();
        assert_eq!(doc.composer.hitsounds().moment(MomentId(0)).hit_volume(&normal), 40);
        assert_eq!(doc.composer.hitsounds().moment(MomentId(0)).hit_volume(&clap), 30);
        assert_eq!(doc.composer.hitsounds().moment(MomentId(1)).hit_volume(&normal), 80);
        assert_eq!(doc.composer.hitsounds().moment(MomentId(1)).hit_volume(&clap), 60);
        app.command("undo");

        // SelectedLanes({clap}): scales only `clap` at moment 0; `normal` and moment 1 stay untouched.
        app.document
            .as_mut()
            .unwrap()
            .composer
            .selected
            .replace([HitKey { moment: 0, lane: normal.clone() }]);
        app.set_selection_volume_scope(SelectionVolumeScope::SelectedLanes(BTreeSet::from([
            clap.clone(),
        ])))
        .unwrap();
        assert!(app.scale_selection_volume(50.0));
        let doc = app.document().unwrap();
        assert_eq!(doc.composer.hitsounds().moment(MomentId(0)).hit_volume(&normal), 80);
        assert_eq!(doc.composer.hitsounds().moment(MomentId(0)).hit_volume(&clap), 30);
        assert_eq!(doc.composer.hitsounds().moment(MomentId(1)).hit_volume(&clap), 60);
    }
}
