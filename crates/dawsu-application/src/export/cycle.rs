//! Cycle range only: Export of the part of the song between the markers on the ruler, for one Export.
//! It never becomes an Export of the whole song: a range that cannot be exported, or that moved since
//! the check, is refused.

use super::ExportOptions;
use super::last_export::Outside;
use super::slot::Slot;
use crate::presentation::MIN_CYCLE_MS;
use crate::{Application, output};
use dawsu_hitsounding::tick_render::TickPolicy;
use std::path::PathBuf;

/// From the left marker up to, not including, the right one, in song ms.
type Range = (f64, f64);

pub(super) const MOVED: &str = "The cycle range changed since the last check. Try again.";
const NOT_A_RANGE: &str = "Drag from left to right on the ruler to mark a cycle range first.";
const NO_TARGET: &str = "Choose at least one difficulty for the cycle range.";
const NO_BASE: &str = "A cycle range cannot make a new hitsound difficulty. Choose Whole song for that.";
const NO_HITS: &str = "There are no hits in the cycle range, so nothing was exported.";

impl Application {
    /// Whether `options` are for the whole song, or for the range the markers have now.
    pub(super) fn is_marked(&self, options: &ExportOptions) -> bool {
        options.copy.range.is_none_or(|range| range == self.markers())
    }

    fn markers(&self) -> Range {
        (self.locator_left(), self.locator_right())
    }

    /// Why Export cannot write the range in `options`. The whole song has no reason.
    pub(super) fn check_range(&self, options: &ExportOptions) -> Result<(), &'static str> {
        let Some((left, right)) = options.copy.range else { return Ok(()) };
        if !(left.is_finite() && right.is_finite() && left >= 0.0 && right - left >= MIN_CYCLE_MS) {
            return Err(NOT_A_RANGE);
        }
        if !self.is_marked(options) {
            return Err(MOVED);
        }
        if options.base {
            return Err(NO_BASE);
        }
        if options.targets.is_empty() {
            return Err(NO_TARGET);
        }
        let has_hits = self.document().is_some_and(|document| {
            let moments = document.composer.hitsounds().moments();
            moments.iter().any(|moment| dawsu_hitsounding::copy::range::in_range((left, right), moment.time().ms()) && moment.hits().next().is_some())
        });
        if has_hits { Ok(()) } else { Err(NO_HITS) }
    }

    /// Stops a check of a range that the markers no longer have. A finished one is out of date
    /// (`preview_is_current`).
    pub(crate) fn stop_moved_range(&mut self) {
        let slot = &self.save_export.export;
        let pending = slot.waiting.as_ref().map(|(_, _, options)| options).or(slot.running.as_ref().map(|running| &running.options));
        if pending.is_some_and(|options| !self.is_marked(options)) {
            self.save_export.export.refuse(MOVED);
        }
    }
}

impl Slot {
    /// Ends the check, with the reason.
    pub(super) fn refuse(&mut self, reason: &str) {
        self.stop();
        self.preview = None;
        self.problems.clear();
        self.error = Some(reason.into());
    }
}

/// Without what works on the whole map: new sounds for sliders, ticks, volume curves and the clean-up.
pub(super) fn only_range(mut options: ExportOptions) -> ExportOptions {
    if options.copy.range.is_some() {
        options.slider_audio = false;
        options.tick_policy = TickPolicy::Ignore;
        options.apply_volume_envelope = false;
        (options.auto_cleanup_stale, options.take_over_samples) = (false, false);
        options.own.skip_unknown = false;
    }
    options
}

/// Puts the mapper's changes that this Export does not write back for the record, after the plan and its
/// list of kept changes are made. The rest did not come along, so where its hits came from stays as it
/// was.
pub(super) fn remember(plan: &mut output::WritePlan, outside: Vec<(PathBuf, Outside)>) {
    for (path, outside) in outside {
        let Some(own) = plan.own.iter_mut().find(|own| own.path == path) else { continue };
        match outside {
            Outside::Known(changes, from) => {
                own.changes.merge_outside(changes);
                own.from = from;
            }
            Outside::Unknown => own.skip_record = true,
        }
    }
}
