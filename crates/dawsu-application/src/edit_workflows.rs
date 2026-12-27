use super::Application;
use dawsu_editor_composer::BarPosition;
pub use dawsu_editor_composer::{MAX_REPEAT_GAP, RangeOperation, RepeatCounts, RepeatPreview, RepeatSuggestion, VolumeScope};
use dawsu_foundation::SongTime;
use std::path::Path;

pub enum TimelineEdit {
    Quantize(f64),
    MoveSelectionStart(f64),
    /// Ctrl+Enter on Start: every selected hit to this time (refused when two share a lane).
    SetSelectionStart(f64),
    Repeat {
        copies: u32,
        gap_steps: u32,
    },
    Range {
        operation: RangeOperation,
        offset: f64,
    },
    Scale {
        scope: VolumeScope,
        low: i32,
        high: i32,
        percent: f64,
    },
}

/// Where Repeat would put the copies, with the bar the first one starts in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepeatView {
    pub preview: RepeatPreview,
    pub first_bar: i64,
}

impl Application {
    /// The gap Repeat… opens with, by the bars the editor shows (time signatures included).
    pub fn repeat_suggestion(&self) -> Option<RepeatSuggestion> {
        let document = self.document()?;
        document.composer.suggest_repeat(|time| {
            let (at, meter) = document.editor_bar_at(time);
            BarPosition { bar: at.bar, beat: at.beat, beat_fraction: at.beat_fraction, meter }
        })
    }

    /// What Repeat would do to the open map now. It changes nothing.
    pub fn repeat_preview(&self, copies: u32, gap_steps: u32) -> Option<RepeatView> {
        let document = self.document()?;
        let preview = document.composer.repeat_preview(copies, gap_steps)?;
        // An object stands on a whole millisecond, which can be just before the line of its bar.
        let first_bar = document.editor_bar_at(SongTime::from_ms(preview.first_ms + 2.0)).0.bar;
        Some(RepeatView { preview, first_bar })
    }

    pub fn requested_edit(&self) -> Option<&'static str> {
        self.editor_view.edit_dialog
    }

    pub fn take_requested_edit(&mut self) -> Option<&'static str> {
        let taken = self.editor_view.edit_dialog.take();
        if taken.is_some() {
            self.bump_view_revision();
        }
        taken
    }

    pub fn quantize_strength(&self) -> f64 {
        self.editor_view.quantize_strength
    }

    pub fn cancel_timeline_edit(&mut self) {
        if self.editor_view.edit_dialog.take().is_some() {
            self.bump_view_revision();
        }
    }

    pub fn apply_timeline_edit(&mut self, path: &Path, edit: TimelineEdit) {
        self.cancel_timeline_edit();
        if self.jobs.busy || self.is_stroke_open() {
            return;
        }
        let Some(document) = self.doc_session.document.as_mut().filter(|doc| doc.path == path) else {
            return;
        };
        let composer = &mut document.composer;
        let mut refused = None;
        let changed = match edit {
            TimelineEdit::Quantize(strength) if strength.is_finite() => {
                self.editor_view.quantize_strength = strength.clamp(1.0, 100.0);
                composer.quantize_with_strength(self.editor_view.quantize_strength)
            }
            TimelineEdit::Quantize(_) => false,
            TimelineEdit::MoveSelectionStart(position) => composer.move_selection_start(position),
            TimelineEdit::SetSelectionStart(position) => composer.move_selection_to(position).unwrap_or_else(|why| {
                refused = Some(why);
                false
            }),
            TimelineEdit::Repeat { copies, gap_steps } => {
                let counts = composer.repeat_with_report(copies, gap_steps).and_then(|preview| preview.counts);
                let changed = counts.is_some_and(|counts| counts.added > 0);
                if counts.is_some() && !changed {
                    refused = Some("All copies overlap existing hits. Try another gap.");
                }
                changed
            }
            TimelineEdit::Range { operation, offset } => composer.edit_marked_range(operation, offset),
            TimelineEdit::Scale { scope, low, high, percent } => composer.scale_by_volume(scope, low, high, percent),
        };
        if let Some(why) = refused {
            self.shell.status = why.into();
        } else if !changed {
            self.shell.status = "No matching hits changed".into();
        }
        self.bump_view_revision();
    }

    pub fn scale_selection_volume(&mut self, percent: f64) {
        if self.jobs.busy || self.is_stroke_open() {
            return;
        }
        let scope = self.editor_view.selection_volume_scope.clone();
        let changed = self.doc_session.document.as_mut().is_some_and(|d| match &scope {
            crate::SelectionVolumeScope::SelectedHits => d.composer.scale_volume_for_selected_hits(percent),
            crate::SelectionVolumeScope::AllLanes => d.composer.scale_volume_for_lanes(percent, None),
            crate::SelectionVolumeScope::SelectedLanes(lanes) => d.composer.scale_volume_for_lanes(percent, Some(lanes)),
        });
        if changed {
            self.bump_view_revision();
            self.refresh_recovery_edit();
        }
    }
}
