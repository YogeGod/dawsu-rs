//! Song Object selection (`Song · objects` bar), `←`/`→` stepping, and osu! `W`/`E`/`R`
//! instant addition toggling (Whistle / Finish / Clap) across one or more selected Song Objects.

use crate::Application;
use dawsu_editor_composer::default_mode;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::{MomentId, Place};
use std::collections::BTreeSet;
use std::sync::LazyLock;

mod parts;
pub use parts::SliderPart;

static EMPTY_SONG_SELECTION: LazyLock<BTreeSet<usize>> = LazyLock::new(BTreeSet::new);

/// Tracks which beatmap hit objects (by `OsuFile::hit_objects()` index) are currently selected
/// in the `Song · objects` timeline bar. Automatically invalidated when `doc_gen` changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SongObjectSelection {
    doc_gen: u64,
    selected: BTreeSet<usize>,
    anchor: Option<usize>,
    /// The node of the one selected slider that is being stepped through (`parts`).
    part: Option<parts::Cursor>,
}

impl SongObjectSelection {
    pub fn clear(&mut self) -> bool {
        let had = !self.selected.is_empty() || self.anchor.is_some();
        self.selected.clear();
        self.anchor = None;
        self.part = None;
        had
    }

    fn sync_doc(&mut self, doc_gen: u64) {
        if self.doc_gen != doc_gen {
            self.doc_gen = doc_gen;
            self.selected.clear();
            self.anchor = None;
            self.part = None;
        }
    }
}

impl Application {
    /// Currently selected Song Object indices (empty if none or if document changed).
    pub fn selected_song_objects(&self) -> &BTreeSet<usize> {
        if self.doc_session.document.is_none() || self.editor_view.song_object_selection.doc_gen != self.document_generation() {
            &EMPTY_SONG_SELECTION
        } else {
            &self.editor_view.song_object_selection.selected
        }
    }

    /// Whether at least one Song Object is currently selected in the `Song · objects` bar.
    pub fn has_song_object_selection(&self) -> bool {
        !self.selected_song_objects().is_empty()
    }

    /// Clears the Song Object selection and bumps `view_revision` if anything was selected.
    pub fn clear_song_object_selection(&mut self) {
        if self.editor_view.song_object_selection.clear() {
            self.bump_view_revision();
        }
    }

    /// Replaces the Song Object selection from an inbound `osu!stable` Live Sync update without
    /// altering playhead position or queuing any outbound URI. Returns `true` if selection changed.
    pub(crate) fn replace_song_object_selection_silent(&mut self, indices: BTreeSet<usize>) -> bool {
        if self.jobs.busy || self.is_stroke_open() {
            return false;
        }
        let doc_gen = self.document_generation();
        let total = match self.doc_session.document.as_ref() {
            Some(doc) => doc.file.hit_objects().len(),
            None => return false,
        };
        let filtered: BTreeSet<usize> = indices.into_iter().filter(|&i| i < total).collect();
        self.editor_view.song_object_selection.sync_doc(doc_gen);
        if self.editor_view.song_object_selection.selected == filtered {
            return false;
        }
        if !filtered.is_empty()
            && let Some(doc) = self.doc_session.document.as_mut()
        {
            doc.composer.selected.clear();
        }
        self.editor_view.song_object_selection.part = None;
        self.editor_view.song_object_selection.anchor = filtered.iter().next_back().copied();
        self.editor_view.song_object_selection.selected = filtered;
        self.bump_view_revision();
        true
    }

    /// Selects a Song Object by beatmap object index. With `shift == true`, toggles that object
    /// in the multi-object selection; otherwise replaces selection with just `object_index`.
    /// Clears timeline hit selection so keyboard focus stays unambiguous.
    /// Returns the object's start timestamp in ms if valid.
    pub fn select_song_object(&mut self, object_index: usize, shift: bool) -> Option<f64> {
        if self.jobs.busy || self.is_stroke_open() {
            return None;
        }
        let doc_gen = self.document_generation();
        let time_ms = {
            let doc = self.doc_session.document.as_mut()?;
            let t = doc.file.hit_objects().get(object_index).map(|o| o.time())?;
            doc.composer.selected.clear();
            t
        };
        self.editor_view.song_object_selection.sync_doc(doc_gen);
        self.editor_view.song_object_selection.part = None;
        if shift {
            if !self.editor_view.song_object_selection.selected.remove(&object_index) {
                self.editor_view.song_object_selection.selected.insert(object_index);
                self.editor_view.song_object_selection.anchor = Some(object_index);
            } else if self.editor_view.song_object_selection.anchor == Some(object_index) {
                self.editor_view.song_object_selection.anchor = self.editor_view.song_object_selection.selected.iter().next_back().copied();
            }
        } else {
            self.editor_view.song_object_selection.selected.clear();
            self.editor_view.song_object_selection.selected.insert(object_index);
            self.editor_view.song_object_selection.anchor = Some(object_index);
        }
        self.bump_view_revision();
        Some(time_ms)
    }

    /// Steps the Song Object selection to the previous (`dir < 0`) or next (`dir > 0`) object.
    /// With `extend == true` (`Shift+←`/`Shift+→`), adds the adjacent object to the selection.
    /// Returns the newly focused object's start timestamp in ms so the timeline can reveal it.
    pub fn step_song_object_selection(&mut self, dir: i32, extend: bool) -> Option<f64> {
        if self.jobs.busy || self.is_stroke_open() || dir == 0 {
            return None;
        }
        let doc_gen = self.document_generation();
        self.editor_view.song_object_selection.sync_doc(doc_gen);
        if self.editor_view.song_object_selection.selected.is_empty() {
            return None;
        }
        let total = self.doc_session.document.as_ref()?.file.hit_objects().len();
        if total == 0 {
            return None;
        }
        let base = self.editor_view.song_object_selection.anchor.filter(|&i| i < total).or_else(|| {
            if dir < 0 {
                self.editor_view.song_object_selection.selected.first().copied()
            } else {
                self.editor_view.song_object_selection.selected.last().copied()
            }
        })?;
        let next = if dir < 0 { base.saturating_sub(1) } else { (base + 1).min(total - 1) };
        let time_ms = {
            let doc = self.doc_session.document.as_mut()?;
            let t = doc.file.hit_objects().get(next).map(|o| o.time())?;
            doc.composer.selected.clear();
            t
        };
        self.editor_view.song_object_selection.part = None;
        if !extend {
            self.editor_view.song_object_selection.selected.clear();
        }
        self.editor_view.song_object_selection.selected.insert(next);
        self.editor_view.song_object_selection.anchor = Some(next);
        self.bump_view_revision();
        Some(time_ms)
    }

    /// Toggles an osu! addition (`Whistle` = W, `Finish` = E, `Clap` = R) across all currently
    /// selected Song Objects in a single Undo step.
    ///
    /// Matches osu! editor multi-select rules: if every matched moment already has the addition,
    /// it is removed from all of them; otherwise it is added to every matched moment missing it
    /// (respecting `default_hitsound_mode`, active sample set, and auditioning when enabled).
    /// While a slider is stepped through (`slider_part`), only that part changes.
    pub fn toggle_song_objects_addition(&mut self, addition: Hitsound) -> bool {
        if self.jobs.busy || self.is_stroke_open() || !matches!(addition, Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap) {
            return false;
        }
        let doc_gen = self.document_generation();
        self.editor_view.song_object_selection.sync_doc(doc_gen);
        if self.editor_view.song_object_selection.selected.is_empty() {
            return false;
        }

        let target_sound = Sound::Hit(addition);
        let (removals, additions_to_add, default_mode) = {
            let Some(doc) = self.doc_session.document.as_ref() else {
                return false;
            };
            let hit_objects = doc.file.hit_objects_shared();
            let selected_lines: BTreeSet<_> =
                self.editor_view.song_object_selection.selected.iter().filter_map(|&idx| hit_objects.get(idx).map(|o| o.line())).collect();
            if selected_lines.is_empty() {
                return false;
            }
            let hits = doc.composer.hitsounds();
            let part = self.editor_view.song_object_selection.part.as_ref();
            let moments: Vec<usize> = hits
                .moments()
                .iter()
                .enumerate()
                .filter_map(|(idx, moment)| {
                    let obj = match moment.place() {
                        Place::Circle(o) | Place::SliderNode { object: o, .. } | Place::SpinnerEnd(o) => o,
                        Place::NoObject => return None,
                    };
                    let on_part = part.is_none_or(|on| matches!(moment.place(), Place::SliderNode { node, .. } if node == on.node));
                    (on_part && selected_lines.contains(&obj.line())).then_some(idx)
                })
                .collect();
            if moments.is_empty() {
                return false;
            }

            let all_have = moments
                .iter()
                .all(|&idx| hits.moments()[idx].hits().any(|lane| matches!(lane, SampleIdentity::Standard { sound, .. } if *sound == target_sound)));
            let default_mode = doc.composer.default_hitsound_mode;
            let insert_vol = doc.composer.insert_volume;
            let mut removals = Vec::new();
            let mut additions_to_add = Vec::new();
            for idx in moments {
                let moment = &hits.moments()[idx];
                if all_have {
                    for lane in moment.hits() {
                        if matches!(lane, SampleIdentity::Standard { sound, .. } if *sound == target_sound) {
                            removals.push((MomentId(idx), lane.clone()));
                        }
                    }
                } else {
                    let already = moment.hits().any(|lane| matches!(lane, SampleIdentity::Standard { sound, .. } if *sound == target_sound));
                    if !already {
                        let (chosen_set, chosen_index) = moment
                            .hits()
                            .find_map(|lane| match lane {
                                SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap), index } => {
                                    Some((*set, *index))
                                }
                                _ => None,
                            })
                            .or_else(|| {
                                moment.hits().find_map(|lane| match lane {
                                    SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index } => Some((*set, *index)),
                                    _ => None,
                                })
                            })
                            .or_else(|| {
                                moment.hits().find_map(|lane| match lane {
                                    SampleIdentity::Standard { set, index, .. } => Some((*set, *index)),
                                    _ => None,
                                })
                            })
                            .unwrap_or((SampleSet::Normal, CustomIndex::default()));
                        let index = if default_mode { CustomIndex::new(0) } else { chosen_index };
                        let new_lane = SampleIdentity::Standard { set: chosen_set, sound: target_sound, index };
                        let vol = default_mode::insert_volume_for(hits, Some(MomentId(idx)), insert_vol);
                        additions_to_add.push((MomentId(idx), new_lane, vol));
                    }
                }
            }
            (removals, additions_to_add, default_mode)
        };

        if removals.is_empty() && additions_to_add.is_empty() {
            return false;
        }

        let label = match addition {
            Hitsound::Whistle => "Toggle Whistle (W)",
            Hitsound::Finish => "Toggle Finish (E)",
            Hitsound::Clap => "Toggle Clap (R)",
            Hitsound::Normal => "Toggle addition",
        };
        let mut placed_lanes: Vec<(SampleIdentity, i32)> = Vec::new();
        let lane_step = self.begin_lane_step();
        if let Some(doc) = self.doc_session.document.as_mut() {
            doc.composer.apply(label, |hits| {
                for (id, lane) in &removals {
                    hits.remove_hit(*id, lane);
                }
                for (id, lane, vol) in &additions_to_add {
                    if let Some(actual) = default_mode::place_hit(hits, *id, lane.clone(), *vol, None, default_mode) {
                        placed_lanes.push((actual, *vol));
                    }
                }
            });
        }

        // Register & decode any newly placed standard lanes so they appear immediately and audition cleanly.
        let mut seen = BTreeSet::new();
        for (lane, _) in &placed_lanes {
            if seen.insert(lane.clone()) {
                let _ = self.ensure_slider_lane_clip(lane, true);
            }
        }
        // The lanes this toggle added belong to its history step: Undo removes them, Redo puts them back.
        if let Some(lane_step) = lane_step {
            self.finish_lane_step(label, lane_step);
        }
        if self.shell.preferences.audition
            && let Some((first_lane, vol)) = placed_lanes.first()
        {
            self.audition_lane(first_lane, (*vol as f32 / 100.0).clamp(0.05, 1.0));
        }

        self.refresh_recovery_edit();
        self.sync_audio();
        self.bump_view_revision();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use std::fs;

    fn open_three_object_map(scratch: &Scratch) -> Application {
        open_three_object_map_with_index(scratch, 0)
    }

    /// The map's one timing point plays custom sample index `index`.
    fn open_three_object_map_with_index(scratch: &Scratch, index: u32) -> Application {
        let path = scratch.path("WerTest.osu");
        let raw = format!(
            concat!(
                "osu file format v14\r\n",
                "[General]\r\nMode:0\r\n",
                "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
                "[TimingPoints]\r\n0,500,4,2,{},80,1,0\r\n",
                "[HitObjects]\r\n",
                "100,100,1000,1,0,0:0:0:0:\r\n",
                "200,100,1500,2,0,L|360:100,1,140,0|0,0:0|0:0,0:0:0:0:\r\n",
                "300,100,2500,1,0,0:0:0:0:\r\n",
            ),
            index
        );
        fs::write(&path, raw).unwrap();
        let mut app = Application::headless_persistent(scratch.path("data"));
        crate::tests::open(&mut app, path);
        app
    }

    fn has_addition_at_time(app: &Application, time_ms: f64, addition: Hitsound) -> bool {
        let hits = app.document().unwrap().composer.hitsounds();
        let target = Sound::Hit(addition);
        hits.moments()
            .iter()
            .filter(|m| (m.time().ms() - time_ms).abs() < 1.0)
            .any(|m| m.hits().any(|l| matches!(l, SampleIdentity::Standard { sound, .. } if *sound == target)))
    }

    #[test]
    fn single_select_shift_multiselect_and_arrow_stepping() {
        let scratch = Scratch::new("song-obj-select-step");
        let mut app = open_three_object_map(&scratch);
        assert!(!app.has_song_object_selection());

        // Single select object 0
        assert_eq!(app.select_song_object(0, false), Some(1000.0));
        assert_eq!(app.selected_song_objects(), &BTreeSet::from([0]));

        // Step right -> object 1
        assert_eq!(app.step_song_object_selection(1, false), Some(1500.0));
        assert_eq!(app.selected_song_objects(), &BTreeSet::from([1]));

        // Shift+Right -> extends to {1, 2}
        assert_eq!(app.step_song_object_selection(1, true), Some(2500.0));
        assert_eq!(app.selected_song_objects(), &BTreeSet::from([1, 2]));

        // Shift+Right at end clamps cleanly to 2
        assert_eq!(app.step_song_object_selection(1, true), Some(2500.0));
        assert_eq!(app.selected_song_objects(), &BTreeSet::from([1, 2]));

        // Shift+Click object 0 adds it, Shift+Click again removes it
        assert_eq!(app.select_song_object(0, true), Some(1000.0));
        assert_eq!(app.selected_song_objects(), &BTreeSet::from([0, 1, 2]));
        assert_eq!(app.select_song_object(0, true), Some(1000.0));
        assert_eq!(app.selected_song_objects(), &BTreeSet::from([1, 2]));

        // Clear
        app.clear_song_object_selection();
        assert!(!app.has_song_object_selection());
    }

    #[test]
    fn wer_toggles_whistle_finish_clap_on_selected_objects_in_one_undo_step() {
        let scratch = Scratch::new("song-obj-wer-undo");
        let mut app = open_three_object_map(&scratch);

        // Select circle 0 (1000 ms) + circle 2 (2500 ms)
        app.select_song_object(0, false);
        app.select_song_object(2, true);

        // W -> Whistle on both
        assert!(app.toggle_song_objects_addition(Hitsound::Whistle));
        assert!(has_addition_at_time(&app, 1000.0, Hitsound::Whistle));
        assert!(has_addition_at_time(&app, 2500.0, Hitsound::Whistle));
        assert!(!has_addition_at_time(&app, 1500.0, Hitsound::Whistle));

        // E -> Finish on both; R -> Clap on both
        assert!(app.toggle_song_objects_addition(Hitsound::Finish));
        assert!(app.toggle_song_objects_addition(Hitsound::Clap));
        assert!(has_addition_at_time(&app, 1000.0, Hitsound::Finish));
        assert!(has_addition_at_time(&app, 2500.0, Hitsound::Clap));

        // Single Undo removes Clap from BOTH objects at once
        app.command("undo");
        assert!(!has_addition_at_time(&app, 1000.0, Hitsound::Clap));
        assert!(!has_addition_at_time(&app, 2500.0, Hitsound::Clap));
        assert!(has_addition_at_time(&app, 1000.0, Hitsound::Finish));

        // W again removes Whistle from both because all selected already have it
        assert!(app.toggle_song_objects_addition(Hitsound::Whistle));
        assert!(!has_addition_at_time(&app, 1000.0, Hitsound::Whistle));
        assert!(!has_addition_at_time(&app, 2500.0, Hitsound::Whistle));
    }

    #[test]
    fn undoing_a_wer_toggle_removes_the_lane_it_added_and_redo_shows_it_again() {
        let scratch = Scratch::new("song-obj-wer-undo-lane");
        // Custom index 1: the whistle lane W places is not in the lane list yet.
        let mut app = open_three_object_map_with_index(&scratch, 1);
        let lanes_start = app.document().unwrap().composer.lanes.clone();
        app.select_song_object(0, false);

        assert!(app.toggle_song_objects_addition(Hitsound::Whistle));
        let lanes_after = app.document().unwrap().composer.lanes.clone();
        assert!(lanes_after.len() > lanes_start.len(), "W adds the whistle lane: {lanes_after:?}");

        app.command("undo");
        assert!(!has_addition_at_time(&app, 1000.0, Hitsound::Whistle));
        assert_eq!(app.document().unwrap().composer.lanes, lanes_start, "Undo removes the lane W added");

        app.command("redo");
        assert!(has_addition_at_time(&app, 1000.0, Hitsound::Whistle));
        assert_eq!(app.document().unwrap().composer.lanes, lanes_after, "Redo shows the lane again");
    }

    #[test]
    fn wer_respects_default_hitsound_mode() {
        let scratch = Scratch::new("song-obj-wer-default");
        let mut app = open_three_object_map(&scratch);
        app.set_default_hitsound_mode(true);
        app.select_song_object(0, false);

        assert!(app.toggle_song_objects_addition(Hitsound::Whistle));
        let hits = app.document().unwrap().composer.hitsounds();
        let m = hits.moments().iter().find(|m| (m.time().ms() - 1000.0).abs() < 1.0).unwrap();
        assert!(
            m.hits().any(|l| matches!(l, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Whistle), index, .. } if index.get() == 0)),
            "Default mode must place canonical index-0 skin whistle"
        );
    }
}
