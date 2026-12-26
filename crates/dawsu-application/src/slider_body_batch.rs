//! Batch slider-body editing (`set_slider_bodies_slide_batch`, `set_slider_bodies_whistle_batch`,
//! `set_slider_bodies_volume_batch`) in a single Undo step (`BODY_STEP`).

use super::{Application, BODY_STEP, SliderBodyPreview, sync_slider_body_volume};
use dawsu_foundation::{SampleIdentity, SampleSet};
use std::collections::BTreeSet;

impl Application {
    /// Sets `sliderslide` (and native tick) sample set across all valid `indices` in one Undo step.
    pub fn set_slider_bodies_slide_batch(&mut self, indices: &[usize], set: SampleSet) -> Result<(), String> {
        self.apply_slider_bodies_batch(
            indices,
            Some(SliderBodyPreview::Slide),
            |b| b.set().is_some_and(|s| s != set),
            |hits, i, _| {
                if hits.bodies()[i].set().is_some_and(|s| s != set) {
                    // Afterwards an automatic whistle looks like one with a set of its own.
                    let automatic = hits.bodies()[i].whistle_set().is_none();
                    hits.set_body_set(i, set);
                    if automatic {
                        hits.set_body_whistle_set(i, None);
                    }
                }
            },
        )
    }

    /// Sets `sliderwhistle` on/off (and optional whistle set) across all valid `indices` in one Undo step.
    pub fn set_slider_bodies_whistle_batch(&mut self, indices: &[usize], whistle: bool, set: Option<SampleSet>) -> Result<(), String> {
        self.apply_slider_bodies_batch(
            indices,
            whistle.then_some(SliderBodyPreview::Whistle),
            |b| b.whistle() != whistle || set.is_some_and(|s| b.whistle_set() != Some(s)),
            |hits, i, _| {
                if let Some(s) = set {
                    hits.set_body_whistle_set(i, Some(s));
                }
                if hits.bodies()[i].whistle() != whistle {
                    hits.set_body_whistle(i, whistle);
                }
            },
        )
    }

    /// Sets slider body volume (`SAVED_VOLUME_FLOOR..=100`, syncing heads) across all valid `indices` in one Undo step.
    pub fn set_slider_bodies_volume_batch(&mut self, indices: &[usize], volume: i32) -> Result<(), String> {
        let clamped = volume.clamp(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR, 100);
        self.apply_slider_bodies_batch(
            indices,
            Some(SliderBodyPreview::Slide),
            |b| b.volume() != clamped,
            |hits, i, default_mode| {
                if hits.bodies()[i].volume() != clamped {
                    sync_slider_body_volume(hits, i, clamped, default_mode);
                }
            },
        )
    }

    fn apply_slider_bodies_batch(
        &mut self,
        indices: &[usize],
        preview: Option<SliderBodyPreview>,
        would_change: impl Fn(&dawsu_hitsounding::SliderBody) -> bool,
        mut mutate: impl FnMut(&mut dawsu_hitsounding::Hitsounds, usize, bool),
    ) -> Result<(), String> {
        if self.jobs.busy || self.is_stroke_open() {
            return Err("Finish the current edit before changing a slider body".into());
        }
        let doc = self.doc_session.document.as_ref().ok_or("Open a difficulty first")?;
        let bodies = doc.composer.hitsounds().bodies();
        let mut valid: Vec<usize> = indices.iter().copied().filter(|&i| i < bodies.len()).collect();
        valid.sort_unstable();
        valid.dedup();
        if !valid.iter().any(|&i| would_change(&bodies[i])) {
            return Ok(());
        }
        let default_mode = doc.composer.default_hitsound_mode;
        let Some(lane_step) = self.begin_lane_step() else { return Err("Open a difficulty first".into()) };
        let doc = self.doc_session.document.as_mut().ok_or("Open a difficulty first")?;
        doc.composer.apply(BODY_STEP, |hits| valid.iter().for_each(|&i| mutate(hits, i, default_mode)));
        let playable_lanes: BTreeSet<SampleIdentity> = {
            let hits = self.doc_session.document.as_ref().ok_or("Open a difficulty first")?.composer.history.document();
            valid
                .iter()
                .flat_map(|&i| {
                    let b = &hits.bodies()[i];
                    b.playable_lanes()
                })
                .collect()
        };
        for id in playable_lanes {
            let _ = self.ensure_slider_lane_clip(&id, true);
        }
        self.finish_lane_step(BODY_STEP, lane_step);
        self.sync_audio();
        self.bump_view_revision();
        if let (Some(which), Some(&first)) = (preview, valid.first())
            && self.shell.preferences.audition
        {
            let _ = self.audition_slider_body(first, which);
        }
        Ok(())
    }
}
