//! Grouped drum-row paint-stroke and single-step toggle helpers (extracted from `drum_editing.rs`
//! to stay under the workspace non-test LOC cap).

use crate::drum_editing::{choose_member_lane, nearest_moment};
use crate::drum_view::DrumRowGroups;
use dawsu_editor::tools::ToolTarget;
use dawsu_editor_composer::{Composer, HitKey};
use dawsu_foundation::{SampleIdentity, SongTime};
use dawsu_hitsounding::model::DrumStrike;
use dawsu_osu_format::OsuFile;
use std::convert::Infallible;

/// The shown row a stroke or step lands on.
pub(crate) struct PaintRow<'a> {
    /// Every lane the row shows: a hit on any of them fills the step.
    pub members: &'a [usize],
    /// The lanes a new hit may take: those of the row's one sound, or of a folded piece's main one.
    pub sounds: &'a [usize],
    /// The velocity a new hit gets.
    pub strike: Option<DrumStrike>,
}

impl<'a> PaintRow<'a> {
    /// `row` when painting it needs more than its own lane: merged lanes, a folded piece, or a
    /// velocity of its own.
    pub fn of(groups: &'a DrumRowGroups, row: usize, strike: impl Fn(usize) -> Option<DrumStrike>) -> Option<Self> {
        let members = groups.members_for_row(row)?;
        let main = *members.first()?;
        let strike = strike(main);
        (members.len() > 1 || strike.is_some()).then(|| Self { members, sounds: groups.sound_members_for_row(main).unwrap_or(members), strike })
    }
}

fn lanes_at(composer: &Composer, rows: &[usize]) -> Vec<SampleIdentity> {
    rows.iter().filter_map(|&r| composer.lanes.get(r).cloned()).collect()
}

pub(crate) fn paint_hits_on_group(composer: &mut Composer, file: &OsuFile, row: &PaintRow, start_ms: f64, end_ms: f64) -> usize {
    let (members, sounds) = (lanes_at(composer, row.members), lanes_at(composer, row.sounds));
    if members.is_empty() {
        return 0;
    }
    let steps = composer.paint_stroke_steps(start_ms, end_ms);
    if steps.is_empty() {
        return 0;
    }
    let mut to_place: Vec<SongTime> = Vec::with_capacity(steps.len());
    for at in steps {
        if to_place.iter().any(|prev| (prev.ms() - at.ms()).abs() < 5.0) {
            continue;
        }
        if let Some(id) = nearest_moment(composer.hitsounds(), at.ms(), 5.0)
            && members.iter().any(|m| composer.hitsounds().moments()[id.0].has_hit(m))
        {
            continue;
        }
        to_place.push(at);
    }
    if to_place.is_empty() {
        return 0;
    }
    let (inherit, fallback, default_mode) = (composer.inherit_moment_volume, composer.insert_volume, composer.default_hitsound_mode);
    if default_mode && sounds.iter().all(|m| !dawsu_editor_composer::default_mode::is_default_skin_lane(composer.hitsounds(), m)) {
        return 0;
    }
    let mut placed = 0usize;
    composer.history.begin("Paint draw stroke");
    let _ = composer.history.edit(true, |h| {
        for at in &to_place {
            let existing = nearest_moment(h, at.ms(), 5.0);
            if let Some(id) = existing
                && members.iter().any(|m| h.moments()[id.0].has_hit(m))
            {
                continue;
            }
            let lane = choose_member_lane(h, file, at.ms(), &sounds, None);
            if default_mode && !dawsu_editor_composer::default_mode::is_default_skin_lane(h, &lane) {
                continue;
            }
            let volume = if default_mode {
                dawsu_editor_composer::default_mode::insert_volume_for(h, existing, fallback)
            } else {
                Composer::resolve_insert_volume(h, existing, inherit, fallback)
            };
            let id = existing.unwrap_or_else(|| h.add_moment(*at, volume));
            if let Some(lane) = dawsu_editor_composer::default_mode::place_hit(h, id, lane, volume, None, default_mode) {
                if let Some(strike) = &row.strike {
                    h.set_strike(id, &lane, strike.clone());
                }
                placed += 1;
            }
        }
        Ok::<_, Infallible>(())
    });
    if placed > 0 {
        composer.history.commit();
        composer.audition_requests.push(members[0].clone());
    } else {
        composer.history.cancel();
    }
    placed
}

pub(crate) fn toggle_step_hit_group(composer: &mut Composer, file: &OsuFile, row: &PaintRow, ms: f64) -> bool {
    if !ms.is_finite() || ms < 0.0 {
        return false;
    }
    let (members, sounds) = (lanes_at(composer, row.members), lanes_at(composer, row.sounds));
    if members.is_empty() {
        return false;
    }
    if let Some(id) = nearest_moment(composer.hitsounds(), ms, 4.0) {
        let present: Vec<SampleIdentity> = members.iter().filter(|m| composer.hitsounds().moments()[id.0].has_hit(m)).cloned().collect();
        if !present.is_empty() {
            composer.history.begin("Remove step hit");
            let _ = composer.history.edit(true, |h| {
                for lane in &present {
                    h.remove_hit(id, lane);
                }
                Ok::<_, Infallible>(())
            });
            composer.history.commit();
            for lane in present {
                composer.selected.remove(&HitKey { moment: id.0, lane });
            }
            return true;
        }
    }
    // Every snap mode goes through the composer's snap: Objects lands on the closest object.
    let target = composer.snap(SongTime::from_ms(ms));
    let (inherit, fallback, default_mode) = (composer.inherit_moment_volume, composer.insert_volume, composer.default_hitsound_mode);
    let preview_existing = nearest_moment(composer.hitsounds(), target.ms(), 4.0).or_else(|| nearest_moment(composer.hitsounds(), ms, 4.0));
    let preview_ms = preview_existing.map_or(target.ms(), |id| composer.hitsounds().moments()[id.0].time().ms());
    let chosen_lane = choose_member_lane(composer.hitsounds(), file, preview_ms, &sounds, None);
    if default_mode && !dawsu_editor_composer::default_mode::is_default_skin_lane(composer.hitsounds(), &chosen_lane) {
        return false;
    }
    let mut audition_lane = None;
    composer.history.begin("Add step hit");
    let _ = composer.history.edit(true, |h| {
        let existing = nearest_moment(h, target.ms(), 4.0).or_else(|| nearest_moment(h, ms, 4.0));
        let volume = if default_mode {
            dawsu_editor_composer::default_mode::insert_volume_for(h, existing, fallback)
        } else {
            Composer::resolve_insert_volume(h, existing, inherit, fallback)
        };
        let id = existing.unwrap_or_else(|| h.add_moment(target, volume));
        audition_lane = dawsu_editor_composer::default_mode::place_hit(h, id, chosen_lane.clone(), volume, None, default_mode);
        if let (Some(lane), Some(strike)) = (&audition_lane, &row.strike) {
            h.set_strike(id, lane, strike.clone());
        }
        Ok::<_, Infallible>(())
    });
    if let Some(lane) = audition_lane {
        composer.history.commit();
        composer.audition_requests.push(lane);
        true
    } else {
        composer.history.cancel();
        false
    }
}
