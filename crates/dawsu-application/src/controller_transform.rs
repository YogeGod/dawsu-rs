//! Hitsounds Volume-lane smart-handle transform stroke (Cubase 8 vertical modes).
//!
//! Lives in its own module so `controller.rs` and `app_editing.rs` stay within LOC budgets.
//! Stored inside `ControllerStroke::Transform` so `is_stroke_open()`, `cancel_controller_stroke()`,
//! `cancel_open_tool_stroke()`, and menu busy gating automatically cover active handle drags.

use crate::{Application, controller};
use dawsu_editor::volume_transform::{TransformMode, ValueBounds, normalized_u, selection_mean, transform_value};
use dawsu_editor_composer::Composer;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Hitsounds, Moment, MomentId};
use std::collections::BTreeSet;
use std::convert::Infallible;

struct TransformBar {
    moment: MomentId,
    time_ms: f64,
    shared: i32,
    gains: Vec<(SampleIdentity, i32)>,
    scoped_only: bool,
    primary_vol: i32,
    default_mode: bool,
}

impl TransformBar {
    fn new(
        id: MomentId,
        moment: &Moment,
        scope: Option<&BTreeSet<SampleIdentity>>,
        active_lane: Option<&SampleIdentity>,
        hits: &Hitsounds,
        default_mode: bool,
        selected: &BTreeSet<SampleIdentity>,
    ) -> Option<Self> {
        let time_ms = moment.time().ms();
        if scope.is_some() || default_mode {
            // Default mode: a kept hit outside the scope is not a bar hit, so it keeps its volume.
            let gains = controller::stroke_gains(hits, id, scope, default_mode, selected);
            if gains.is_empty() {
                return None;
            }
            let primary_vol = active_lane
                .and_then(|active| gains.iter().find(|(lane, _)| lane == active || hits.lane_slot(lane).unwrap_or(lane) == active))
                .or_else(|| gains.first())
                .map(|(_, gain)| *gain)
                .unwrap_or_else(|| moment.reference_volume());
            Some(Self { moment: id, time_ms, shared: primary_vol, gains, scoped_only: true, primary_vol, default_mode })
        } else {
            let gains: Vec<_> = moment.hits().map(|lane| (lane.clone(), moment.hit_volume(lane))).collect();
            if gains.is_empty() {
                return None;
            }
            Some(Self { moment: id, time_ms, shared: moment.volume(), gains, scoped_only: false, primary_vol: moment.reference_volume(), default_mode })
        }
    }
}

pub(super) struct VolumeTransformStroke {
    bars: Vec<TransformBar>,
    t_min: f64,
    t_max: f64,
    mean: f64,
}

impl VolumeTransformStroke {
    fn new(composer: &Composer, scope: Option<&BTreeSet<SampleIdentity>>, active_lane: Option<&SampleIdentity>) -> Option<Self> {
        let selected = controller::selected_lanes(composer);
        if selected.len() < 2 {
            return None;
        }
        let hits = composer.hitsounds();
        let moments = hits.moments();
        let bars: Vec<TransformBar> = selected
            .into_iter()
            .filter_map(|(idx, lanes)| {
                let moment = moments.get(idx)?;
                TransformBar::new(MomentId(idx), moment, scope, active_lane, hits, composer.default_hitsound_mode, &lanes)
            })
            .collect();
        if bars.len() < 2 {
            return None;
        }
        let t_min = bars.iter().map(|b| b.time_ms).fold(f64::INFINITY, f64::min);
        let t_max = bars.iter().map(|b| b.time_ms).fold(f64::NEG_INFINITY, f64::max);
        let mean = selection_mean(bars.iter().map(|b| b.primary_vol), ValueBounds::HITSOUNDS);
        Some(Self { bars, t_min, t_max, mean })
    }

    pub(super) fn mean(&self) -> f64 {
        self.mean
    }

    fn matches_original(&self, composer: &Composer) -> bool {
        let moments = composer.hitsounds().moments();
        self.bars.iter().all(|bar| {
            let Some(current) = moments.get(bar.moment.0) else {
                return false;
            };
            bar.gains.iter().all(|(lane, gain)| current.hit_volume(lane) == *gain)
        })
    }

    pub(super) fn finish_history(&self, composer: &mut Composer) {
        if self.matches_original(composer) {
            composer.history.cancel();
        } else {
            composer.history.commit();
        }
    }

    fn apply(&self, composer: &mut Composer, mode: TransformMode, delta_v: f64) -> bool {
        let bounds = ValueBounds::HITSOUNDS;
        let moments = composer.hitsounds().moments();
        let mut any_diff = false;
        for bar in &self.bars {
            let Some(current) = moments.get(bar.moment.0) else {
                continue;
            };
            let u = normalized_u(bar.time_ms, self.t_min, self.t_max);
            if !bar.scoped_only {
                let next_shared = transform_value(bar.shared, u, self.mean, mode, delta_v, bounds);
                if current.volume() != next_shared {
                    any_diff = true;
                    break;
                }
            }
            for (lane, gain) in &bar.gains {
                let next_gain = transform_value(*gain, u, self.mean, mode, delta_v, bounds);
                if current.hit_volume(lane) != next_gain {
                    any_diff = true;
                    break;
                }
            }
            if any_diff {
                break;
            }
        }
        if !any_diff {
            return false;
        }
        let _ = composer.history.edit(true, |hits| {
            for bar in &self.bars {
                let u = normalized_u(bar.time_ms, self.t_min, self.t_max);
                if !bar.scoped_only {
                    let next_shared = transform_value(bar.shared, u, self.mean, mode, delta_v, bounds);
                    hits.set_volume(bar.moment, next_shared);
                }
                let values: Vec<_> = bar.gains.iter().map(|(lane, gain)| (lane.clone(), transform_value(*gain, u, self.mean, mode, delta_v, bounds))).collect();
                controller::set_gains(hits, bar.moment, &values, bar.default_mode);
            }
            Ok::<_, Infallible>(())
        });
        true
    }
}

fn resolve_scope(composer: &Composer, rows: &[usize]) -> BTreeSet<SampleIdentity> {
    let hits = composer.hitsounds();
    rows.iter().filter_map(|&row| composer.lanes.get(row)).map(|lane| hits.lane_slot(lane).unwrap_or(lane).clone()).collect()
}

impl Application {
    /// Starts an interactive Volume-lane smart-handle transform over the currently selected moments
    /// (requires `>= 2` distinct selected moments). Returns `false` if busy, another stroke is
    /// already open, or fewer than 2 moments are selected.
    pub fn begin_volume_transform(&mut self, mode: TransformMode, volume_lanes: Option<&[usize]>) -> bool {
        if self.jobs.busy || self.is_stroke_open() {
            return false;
        }
        let active_lane_idx = self.editor_view.active_lane;
        let fallback_scope = self.editor_view.selection_volume_scope.lane_scope().cloned();
        let Some(d) = self.doc_session.document.as_mut() else {
            return false;
        };
        let scope = volume_lanes.filter(|rows| !rows.is_empty()).map(|rows| resolve_scope(&d.composer, rows)).or(fallback_scope);
        let active_slot = d.composer.lanes.get(active_lane_idx).map(|lane| d.composer.hitsounds().lane_slot(lane).unwrap_or(lane).clone());
        let Some(stroke) = VolumeTransformStroke::new(&d.composer, scope.as_ref(), active_slot.as_ref()) else {
            return false;
        };
        d.composer.history.begin(mode.undo_label());
        self.editor_view.controller_stroke = Some(controller::ControllerStroke::Transform(stroke));
        self.bump_view_revision();
        true
    }

    /// Updates the active Volume-lane smart-handle transform live from the immutable pre-drag
    /// snapshot. Safe to switch `mode` mid-drag (e.g. toggling `Alt`).
    pub fn update_volume_transform(&mut self, mode: TransformMode, delta_v: f64) {
        let Some(controller::ControllerStroke::Transform(stroke)) = self.editor_view.controller_stroke.as_ref() else {
            return;
        };
        let Some(d) = self.doc_session.document.as_mut() else {
            return;
        };
        if stroke.apply(&mut d.composer, mode, delta_v) {
            self.bump_view_revision();
        }
    }

    /// Finishes the active Volume-lane smart-handle transform, committing 1 undo step if any hit
    /// changed or cancelling cleanly without dirtying the map when unchanged (including drag-and-return).
    pub fn finish_volume_transform(&mut self) {
        let Some(controller::ControllerStroke::Transform(stroke)) = self.editor_view.controller_stroke.take() else {
            return;
        };
        if let Some(d) = self.doc_session.document.as_mut() {
            stroke.finish_history(&mut d.composer);
        }
        self.sync_audio();
        self.refresh_recovery_edit();
        self.bump_view_revision();
    }

    /// Cancels an active Volume-lane smart-handle transform, restoring pre-drag volumes while
    /// preserving the current selection.
    pub fn cancel_volume_transform(&mut self) {
        if matches!(self.editor_view.controller_stroke, Some(controller::ControllerStroke::Transform(_))) {
            self.cancel_controller_stroke();
            self.refresh_recovery_edit();
            self.bump_view_revision();
        }
    }

    /// Cancels any active controller or tool stroke (restoring pre-drag state and selection).
    pub fn cancel_active_stroke(&mut self) {
        if self.is_stroke_open() {
            self.cancel_open_tool_stroke();
            self.refresh_recovery_edit();
            self.bump_view_revision();
        }
    }

    /// Returns the active transform stroke's exact selection mean so the UI's dashed pivot line
    /// matches the backend collapse target pixel-for-pixel.
    pub fn active_volume_transform_mean(&self) -> Option<f64> {
        match self.editor_view.controller_stroke.as_ref()? {
            controller::ControllerStroke::Transform(stroke) => Some(stroke.mean()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    fn open_test_map(scratch: &Scratch, objects: &str) -> Application {
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        let text = format!(
            "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nTitle:T\nArtist:A\nCreator:C\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n{objects}\n"
        );
        std::fs::write(&map, text).unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        app
    }

    fn moment_volumes(app: &Application) -> Vec<i32> {
        app.document().unwrap().composer.hitsounds().moments().iter().map(|m| m.reference_volume()).collect()
    }

    #[test]
    fn volume_transform_commits_single_undo_step_and_respects_floor() {
        let scratch = Scratch::new("ctrl-transform-undo");
        let mut app = open_test_map(&scratch, "256,192,1000,1,0,0:0:0:60:\n256,192,1500,1,0,0:0:0:60:\n256,192,2000,1,0,0:0:0:60:");
        app.command("selectAll");
        assert_eq!(moment_volumes(&app), vec![60, 60, 60]);

        assert!(app.begin_volume_transform(TransformMode::TiltLeft, None));
        assert!(app.is_stroke_open());
        assert_eq!(app.active_volume_transform_mean(), Some(60.0));
        // Cannot start a second stroke while one is open.
        assert!(!app.begin_volume_transform(TransformMode::MoveVertically, None));

        app.update_volume_transform(TransformMode::TiltLeft, 20.0);
        assert_eq!(moment_volumes(&app), vec![80, 70, 60]);
        // Live mid-drag mode switch (e.g. toggling Alt) recomputes from pre-drag snapshot.
        app.update_volume_transform(TransformMode::MoveVertically, -80.0);
        assert_eq!(moment_volumes(&app), vec![5, 5, 5]);
        app.update_volume_transform(TransformMode::TiltLeft, 20.0);
        app.finish_volume_transform();

        assert!(!app.is_stroke_open());
        assert!(app.is_dirty());
        assert_eq!(moment_volumes(&app), vec![80, 70, 60]);

        // Single Ctrl+Z reverts the entire drag cleanly.
        app.command("undo");
        assert_eq!(moment_volumes(&app), vec![60, 60, 60]);
        assert!(!app.is_dirty());
    }

    #[test]
    fn drag_and_return_to_zero_cancels_without_dirtying_or_undo_step() {
        let scratch = Scratch::new("ctrl-transform-noop");
        let mut app = open_test_map(&scratch, "256,192,1000,1,0,0:0:0:40:\n256,192,2000,1,0,0:0:0:80:");
        app.command("selectAll");

        assert!(app.begin_volume_transform(TransformMode::MoveVertically, None));
        app.update_volume_transform(TransformMode::MoveVertically, 15.0);
        assert_eq!(moment_volumes(&app), vec![55, 95]);
        app.update_volume_transform(TransformMode::MoveVertically, 0.0);
        assert_eq!(moment_volumes(&app), vec![40, 80]);
        app.finish_volume_transform();

        assert!(!app.is_dirty(), "drag-and-return must not dirty the beatmap");
        assert!(!app.is_stroke_open());
    }

    #[test]
    fn cancel_volume_transform_restores_originals_and_preserves_selection() {
        let scratch = Scratch::new("ctrl-transform-cancel");
        let mut app = open_test_map(&scratch, "256,192,1000,1,0,0:0:0:40:\n256,192,2000,1,0,0:0:0:80:");
        app.command("selectAll");
        let sel_before = app.document().unwrap().composer.selected.items().len();

        assert!(app.begin_volume_transform(TransformMode::ScaleAroundRelativeCenter, None));
        app.update_volume_transform(TransformMode::ScaleAroundRelativeCenter, -47.5);
        assert_eq!(moment_volumes(&app), vec![60, 60]);
        app.cancel_volume_transform();

        assert!(!app.is_stroke_open());
        assert!(!app.is_dirty());
        assert_eq!(moment_volumes(&app), vec![40, 80]);
        assert_eq!(app.document().unwrap().composer.selected.items().len(), sel_before, "cancelling volume transform must preserve selection");
    }

    #[test]
    fn stray_pointer_up_during_transform_preserves_open_stroke_and_history() {
        let scratch = Scratch::new("ctrl-transform-stray-up");
        let mut app = open_test_map(&scratch, "256,192,1000,1,0,0:0:0:50:\n256,192,2000,1,0,0:0:0:70:");
        app.command("selectAll");

        assert!(app.begin_volume_transform(TransformMode::MoveVertically, None));
        app.update_volume_transform(TransformMode::MoveVertically, 15.0);
        // Stray PointerPhase::Up must neither drop controller_stroke nor leak an open transaction.
        app.pointer(
            crate::PointerPhase::Up,
            dawsu_editor::tools::PointerInput {
                time: dawsu_foundation::SongTime::from_ms(1000.0),
                row: 0,
                x: 0.0,
                y: 0.0,
                button: dawsu_editor::tools::PointerButton::Left,
                mods: dawsu_editor::keys::Mods::NONE,
                surface: dawsu_editor::tools::PointerSurface::Grid,
                row_value: None,
                click_count: 1,
            },
        );
        assert!(app.is_stroke_open(), "stray Up must not clear Transform stroke");
        app.update_volume_transform(TransformMode::MoveVertically, 20.0);
        app.finish_volume_transform();
        assert!(!app.is_stroke_open());
        assert_eq!(moment_volumes(&app), vec![70, 90]);

        app.command("undo");
        assert_eq!(moment_volumes(&app), vec![50, 70]);
        assert!(!app.is_dirty());
    }

    /// Fix round 1 item 1: in Default mode a transform sets the skin hits; a kept index-2 hit keeps its volume.
    #[test]
    fn default_mode_volume_transform_keeps_the_kept_hit_volume() {
        use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
        let scratch = Scratch::new("ctrl-transform-default-kept");
        let mut app = open_test_map(&scratch, "256,192,1000,1,0,0:0:0:60:\n256,192,2000,1,0,0:0:0:60:");
        let kept = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(2) };
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.default_hitsound_mode = true;
        composer.apply("fixture", |h| h.add_hit_with_volume(MomentId(0), kept.clone(), 30));
        let skin_keys: Vec<_> = (0..2)
            .map(|m| dawsu_editor_composer::HitKey { moment: m, lane: composer.hitsounds().moment(MomentId(m)).hits().find(|l| **l != kept).unwrap().clone() })
            .collect();
        composer.selected.replace(skin_keys);
        let kept_volume = |app: &Application| app.document().unwrap().composer.hitsounds().moment(MomentId(0)).hit_volume(&kept);
        let transform = |app: &mut Application| {
            assert!(app.begin_volume_transform(TransformMode::MoveVertically, None));
            app.update_volume_transform(TransformMode::MoveVertically, 20.0);
            app.finish_volume_transform();
        };

        transform(&mut app);
        assert_eq!((moment_volumes(&app), kept_volume(&app)), (vec![80, 80], 30), "skin hits selected: the kept hit keeps 30");
        app.command("undo");
        assert_eq!((moment_volumes(&app), kept_volume(&app)), (vec![60, 60], 30));
        app.command("selectAll");
        transform(&mut app);
        assert_eq!((moment_volumes(&app), kept_volume(&app)), (vec![80, 80], 50), "the kept hit selected too: it moves with them");
    }
}
