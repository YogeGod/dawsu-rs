//! Hitsounds Volume-lane smart-handle transform stroke (Cubase 8 vertical modes).
//! Stored inside `ControllerStroke::Transform` so `is_stroke_open()`, `cancel_controller_stroke()`,
//! `cancel_open_tool_stroke()`, and menu busy gating automatically cover active handle drags.

use crate::Application;
use crate::controller::{self, VolumeBar};
use dawsu_editor::volume_transform::{TransformMode, ValueBounds, normalized_u, selection_mean, transform_value};
use dawsu_editor_composer::Composer;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Hitsounds, Moment, MomentId};
use std::collections::BTreeSet;
use std::convert::Infallible;

struct TransformBar {
    bar: VolumeBar,
    time_ms: f64,
    /// The bar's height when the transform began.
    height: i32,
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
        let bar = VolumeBar::new(id, moment, scope, active_lane, hits, default_mode, selected)?;
        if bar.gains.is_empty() {
            return None;
        }
        let height = bar.current_reference(moment);
        Some(Self { bar, time_ms: moment.time().ms(), height })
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
        let mean = selection_mean(bars.iter().map(|b| b.height), ValueBounds::HITSOUNDS);
        Some(Self { bars, t_min, t_max, mean })
    }

    pub(super) fn mean(&self) -> f64 {
        self.mean
    }

    fn matches_original(&self, composer: &Composer) -> bool {
        let moments = composer.hitsounds().moments();
        self.bars.iter().all(|TransformBar { bar, .. }| {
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
        for TransformBar { bar, time_ms, .. } in &self.bars {
            let Some(current) = moments.get(bar.moment.0) else {
                continue;
            };
            let u = normalized_u(*time_ms, self.t_min, self.t_max);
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
            for TransformBar { bar, time_ms, .. } in &self.bars {
                let u = normalized_u(*time_ms, self.t_min, self.t_max);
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
#[path = "../../../tests/crates/dawsu-application/unit/controller_transform.rs"]
mod tests;
