//! Default Hitsounding mode constraint engine: keeps interactive edits within osu!stable-native
//! default skin combinations (zero custom sample mixes, one volume for the skin hits of a moment).
//!
//! Rules enforced on every edited moment when `Composer::default_hitsound_mode` is enabled:
//! - New hits (click, paint, toggle) go only on default skin hit lanes (`Standard { set, sound:
//!   Sound::Hit(_), index: 0 }`, or unshadowed skin index `1` canonicalized to `0`).
//! - Hits that already exist on other lanes (custom index 2+, a map file) are kept: a move, nudge
//!   or paste puts them back as they are, and a move across the "Other lanes in this map" divider
//!   onto such a row makes that lane's hit (owner decision, 2026-12-11). Placing a skin hit on a
//!   moment never strips them; the rules below apply to the skin hits of the moment only.
//!   Such a kept hit stays unchanged, its own volume and color too: placing, nudging, moving or
//!   pasting a skin hit onto its moment never resets it to the moment volume. A volume edit on the
//!   moment or on its skin hits sets the skin hits only; a kept hit takes one only when the edit
//!   names it (its row in the scope, or the hit selected) (`volume_targets`, `set_default_volume`).
//! - At most one `hitnormal` bank per moment: placing a different `hitnormal` smart-swaps the old
//!   one (even when `protect_normals == true`, since a `hitnormal` stays on the moment).
//! - At most one addition bank shared across `hitwhistle`, `hitfinish`, and `hitclap` on a moment:
//!   placing an addition from bank `S` re-banks any existing additions on that moment to `S`, and
//!   ensures a default `hitnormal` exists (using `fallback_normal_set`, i.e., `S`) so
//!   `MixReason::NoHitnormal` cannot occur.
//! - One uniform volume for the skin hits of a moment via `Hitsounds::set_volume(id,
//!   target_volume)`, so the skin hits cannot cause `MixReason::VolumesDiffer`. A kept hit on
//!   another lane keeps its own volume as a per-hit override. A skin hit put back on a moment
//!   whose only hits are kept ones takes that moment's volume (`insert_volume_for`), not its own.

use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::{Hitsounds, LaneSource, MomentId};

/// All 12 canonical default osu! skin hit lanes (`Normal`, `Soft`, `Drum` × `Normal`, `Whistle`, `Finish`, `Clap`).
pub fn canonical_default_lanes() -> Vec<SampleIdentity> {
    let mut out = Vec::with_capacity(12);
    for set in [SampleSet::Normal, SampleSet::Soft, SampleSet::Drum] {
        for sound in [Hitsound::Normal, Hitsound::Whistle, Hitsound::Finish, Hitsound::Clap] {
            out.push(canonical_default_lane(set, sound));
        }
    }
    out
}

/// Canonical default skin hit lane (`index = 0`).
pub fn canonical_default_lane(set: SampleSet, sound: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
}

/// Returns `true` when `lane` is a default osu! skin hit lane (index 0, or index 1 backed by
/// `LaneSource::Skin`).
pub fn is_default_skin_lane(hits: &Hitsounds, lane: &SampleIdentity) -> bool {
    match lane {
        SampleIdentity::Standard { sound: Sound::Hit(_), index, .. } => {
            index.get() == 0 || (index.get() == 1 && hits.lane(lane).is_some_and(|l| matches!(l.source, LaneSource::Skin)))
        }
        _ => false,
    }
}

/// Resolves the unified moment volume to use when inserting in Default mode: inherits an existing
/// occupied moment's reference volume so adding a sound never splits volume or silently jumps an
/// already-tuned beat; falls back to `fallback` (clamped to `[5, 100]`) for empty/new moments.
pub fn insert_volume_for(hits: &Hitsounds, existing: Option<MomentId>, fallback: i32) -> i32 {
    let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
    if let Some(id) = existing {
        let m = hits.moment(id);
        if m.hits().next().is_some() {
            return m.reference_volume().clamp(floor, 100);
        }
    }
    fallback.clamp(floor, 100)
}

/// The (lane, volume) of each hit on moment `id` that is not a default skin hit.
fn other_lane_volumes(hits: &Hitsounds, id: MomentId) -> Vec<(SampleIdentity, i32)> {
    let m = hits.moment(id);
    m.hits().filter(|h| !is_default_skin_lane(hits, h)).map(|h| (h.clone(), m.hit_volume(h))).collect()
}

/// Sets the moment volume of `id` for its skin hits; the hits on other lanes keep `kept` volumes.
fn set_skin_volume(hits: &mut Hitsounds, id: MomentId, vol: i32, kept: Vec<(SampleIdentity, i32)>) {
    hits.set_volume(id, vol);
    for (lane, volume) in kept {
        hits.set_hit_volume(id, &lane, volume);
    }
}

/// Before the first skin hit goes on moment `id`: `volume` becomes the volume of its skin hits.
pub(crate) fn prepare_skin_volume(hits: &mut Hitsounds, id: MomentId, volume: i32) {
    if !hits.moment(id).hits().any(|lane| is_default_skin_lane(hits, lane)) {
        let kept = other_lane_volumes(hits, id);
        set_skin_volume(hits, id, volume, kept);
    }
}

/// Sets a Default-mode volume edit on moment `id` (owner rule, 2026-12-11). `lane` is the hit the
/// edit is on (`None`: the whole moment). An edit on a skin hit or on the moment sets the skin hits
/// only, so a kept hit on another lane keeps its own volume; an edit on a kept hit sets only that
/// hit. A moment without skin hits takes a moment edit on all its hits.
pub fn set_default_volume(hits: &mut Hitsounds, id: MomentId, lane: Option<&SampleIdentity>, volume: i32) {
    match lane {
        Some(lane) if !is_default_skin_lane(hits, lane) => hits.set_hit_volume(id, lane, volume),
        _ if !hits.moment(id).hits().any(|h| is_default_skin_lane(hits, h)) => hits.set_volume(id, volume),
        _ => {
            let kept = other_lane_volumes(hits, id);
            set_skin_volume(hits, id, volume, kept);
        }
    }
}

/// The hits of moment `id` a Default-mode volume edit sets (owner rule, 2026-12-11). `picked`
/// names the hits the edit is on (a lane scope or the selection); `None` is a moment edit. The skin
/// hits go as one group when the edit names one of them or is a moment edit; a kept hit goes only
/// when the edit names it. A moment edit on a moment without skin hits sets all its hits.
pub fn volume_targets(hits: &Hitsounds, id: MomentId, picked: Option<&dyn Fn(&SampleIdentity) -> bool>) -> Vec<SampleIdentity> {
    let m = hits.moment(id);
    let has_skin = m.hits().any(|h| is_default_skin_lane(hits, h));
    let skin_picked = match picked {
        None => true,
        Some(picked) => m.hits().any(|h| is_default_skin_lane(hits, h) && picked(h)),
    };
    m.hits()
        .filter(|h| match picked {
            _ if is_default_skin_lane(hits, h) => skin_picked,
            None => !has_skin,
            Some(picked) => picked(h),
        })
        .cloned()
        .collect()
}

/// Sets each `(lane, volume)` of moment `id` as a Default-mode edit (`set_default_volume`), so the
/// skin hits keep one volume and a kept hit not in `edits` keeps its own.
pub fn set_default_volumes(hits: &mut Hitsounds, id: MomentId, edits: &[(SampleIdentity, i32)]) {
    for (lane, volume) in edits {
        set_default_volume(hits, id, Some(lane), *volume);
    }
    crate::collapse_uniform_moment_volume(hits, id);
}

/// A hit with its color and its strike.
type SkinHit = (SampleIdentity, Option<String>, Option<dawsu_hitsounding::model::DrumStrike>);

/// The default skin hits of moment `id`.
fn skin_hits(hits: &Hitsounds, id: MomentId) -> Vec<SkinHit> {
    let m = hits.moment(id);
    m.hits().filter(|h| is_default_skin_lane(hits, h)).map(|h| (h.clone(), m.hit_color(h).map(str::to_owned), m.strike(h).cloned())).collect()
}

/// Puts `lane` on moment `id` with the color and strike the hit of its role had in `before`: the
/// hit of the same bank counts, otherwise the first one with a color or a strike.
fn put_back_skin_hit(hits: &mut Hitsounds, id: MomentId, lane: SampleIdentity, volume: i32, before: &[SkinHit]) {
    let SampleIdentity::Standard { set, sound, .. } = lane else { return };
    let from = |bank: Option<SampleSet>| {
        before.iter().find(|(old, color, strike)| match *old {
            SampleIdentity::Standard { set: s, sound: r, .. } if r == sound => bank.map_or(color.is_some() || strike.is_some(), |bank| s == bank),
            _ => false,
        })
    };
    hits.add_hit_with_volume(id, lane.clone(), volume);
    if let Some((_, color, strike)) = from(Some(set)).or_else(|| from(None)) {
        if let Some(color) = color {
            hits.set_hit_color(id, &lane, Some(color));
        }
        if let Some(strike) = strike {
            hits.set_strike(id, &lane, strike.clone());
        }
    }
}

/// Inserts `lane` on moment `id` under osu!stable Default Hitsounding smart-swap rules.
/// Returns the canonical `SampleIdentity` placed, or `None` if `lane` is not a default skin hit.
pub fn apply_default_insert(
    hits: &mut Hitsounds,
    id: MomentId,
    lane: &SampleIdentity,
    fallback_normal_set: SampleSet,
    target_volume: i32,
) -> Option<SampleIdentity> {
    if !is_default_skin_lane(hits, lane) {
        return None;
    }
    let SampleIdentity::Standard { set, sound: Sound::Hit(role), .. } = *lane else {
        return None;
    };
    let canonical = canonical_default_lane(set, role);
    let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
    let vol = target_volume.clamp(floor, 100);

    // Hits on other lanes (custom index 2+, a map file) stay as they are (owner decision,
    // 2026-12-11): the swaps below touch skin hits only.
    let skin = |hits: &Hitsounds, h: &SampleIdentity| is_default_skin_lane(hits, h);

    let before = skin_hits(hits, id);

    // Canonicalize any existing index-1 skin hits on this moment to index 0.
    let idx1_skin: Vec<(SampleIdentity, SampleIdentity)> = hits
        .moment(id)
        .hits()
        .filter_map(|h| match *h {
            SampleIdentity::Standard { set: s, sound: Sound::Hit(r), index } if index.get() == 1 && skin(hits, h) => {
                Some((h.clone(), canonical_default_lane(s, r)))
            }
            _ => None,
        })
        .collect();
    for (old, canon) in idx1_skin {
        hits.remove_hit(id, &old);
        put_back_skin_hit(hits, id, canon, vol, &before);
    }

    match role {
        Hitsound::Normal => {
            // Smart-swap any existing hitnormal from another bank.
            let other_normals: Vec<SampleIdentity> = hits
                .moment(id)
                .hits()
                .filter(|h| matches!(h, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }) && *h != &canonical && skin(hits, h))
                .cloned()
                .collect();
            for old in other_normals {
                hits.remove_hit(id, &old);
            }
            hits.add_hit_with_volume(id, canonical.clone(), vol);
        }
        Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap => {
            // Re-bank any existing additions from another bank onto `set`.
            let other_additions: Vec<(SampleIdentity, Hitsound)> = hits
                .moment(id)
                .hits()
                .filter_map(|h| match *h {
                    SampleIdentity::Standard { set: s, sound: Sound::Hit(r @ (Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap)), .. }
                        if s != set && skin(hits, h) =>
                    {
                        Some((h.clone(), r))
                    }
                    _ => None,
                })
                .collect();
            for (old, r) in other_additions {
                hits.remove_hit(id, &old);
                // The hit you insert replaces the one of its own role, and takes nothing from it.
                if r != role {
                    put_back_skin_hit(hits, id, canonical_default_lane(set, r), vol, &before);
                }
            }
            hits.add_hit_with_volume(id, canonical.clone(), vol);

            // Ensure a default hitnormal exists so `MixReason::NoHitnormal` cannot occur.
            let has_normal = hits.moment(id).hits().any(|h| matches!(h, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }) && skin(hits, h));
            if !has_normal {
                hits.add_hit_with_volume(id, canonical_default_lane(fallback_normal_set, Hitsound::Normal), vol);
            }
        }
    }

    // One volume for the skin hits, so they never differ; hits on other lanes keep theirs.
    let kept = other_lane_volumes(hits, id);
    set_skin_volume(hits, id, vol, kept);
    Some(canonical)
}

/// Places `lane` on `id` either via osu!stable Default mode smart-swap (`default_mode = true`)
/// or standard `add_hit_with_volume_and_color` (`default_mode = false`).
pub fn place_hit(hits: &mut Hitsounds, id: MomentId, lane: SampleIdentity, volume: i32, color: Option<&str>, default_mode: bool) -> Option<SampleIdentity> {
    if !default_mode {
        hits.add_hit_with_volume_and_color(id, lane.clone(), volume, color);
        return Some(lane);
    }
    let fallback_set = match lane {
        SampleIdentity::Standard { set, .. } => set,
        _ => SampleSet::Normal,
    };
    let placed = apply_default_insert(hits, id, &lane, fallback_set, volume)?;
    if let Some(c) = color {
        hits.set_hit_color(id, &placed, Some(c));
    }
    Some(placed)
}

/// Puts existing hits back after a move, nudge or paste. Each item is (moment, lane, the hit's own
/// volume, its color); the result holds the lane placed for each item, in the same order (`None`:
/// not placed). In Default mode a skin lane goes through the smart-swap; a hit on another lane
/// (custom index 2+, a map file) keeps its lane, volume and color instead of being dropped, and is
/// placed after the skin lanes so the smart-swap cannot strip it.
pub fn put_back_recorded(
    hits: &mut Hitsounds,
    items: &[(MomentId, SampleIdentity, i32, Option<String>)],
    default_mode: bool,
    strikes: impl IntoIterator<Item = Option<dawsu_hitsounding::model::DrumStrike>>,
) -> Vec<Option<SampleIdentity>> {
    let pending: Vec<_> = items
        .iter()
        .zip(strikes)
        .enumerate()
        .filter_map(|(i, ((id, lane, ..), strike))| {
            let strike = strike?;
            (!hits.moment(*id).has_hit(lane)).then_some((i, *id, strike))
        })
        .collect();
    let placed = put_back(hits, items, default_mode);
    for (i, id, strike) in pending {
        if let Some(lane) = &placed[i]
            && hits.moment(id).strike(lane).is_none()
        {
            hits.set_strike(id, lane, strike);
        }
    }
    placed
}

pub fn put_back(hits: &mut Hitsounds, items: &[(MomentId, SampleIdentity, i32, Option<String>)], default_mode: bool) -> Vec<Option<SampleIdentity>> {
    let skin: Vec<bool> = items.iter().map(|(_, lane, ..)| !default_mode || is_default_skin_lane(hits, lane)).collect();
    let mut placed = vec![None; items.len()];
    for pass in [true, false] {
        for (i, (id, lane, volume, color)) in items.iter().enumerate().filter(|(i, _)| skin[*i] == pass) {
            placed[i] = if pass {
                let vol = if default_mode { insert_volume_for(hits, Some(*id), *volume) } else { *volume };
                place_hit(hits, *id, lane.clone(), vol, color.as_deref(), default_mode)
            } else {
                hits.add_hit_with_volume_and_color(*id, lane.clone(), *volume, color.as_deref());
                Some(lane.clone())
            };
        }
    }
    placed
}

/// Normalizes an already-populated moment after move, paste, duplicate, or repeat so it conforms
/// to osu!stable Default Hitsounding rules (at most 1 default hitnormal, at most 1 addition bank,
/// hitnormal present whenever additions exist, and 1 uniform volume for the skin hits). Hits on
/// other lanes are left unchanged, their volume too.
pub fn enforce_default_moment(hits: &mut Hitsounds, id: MomentId, preferred_addition_set: Option<SampleSet>, target_volume: i32) {
    let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
    let vol = target_volume.clamp(floor, 100);
    // Only the skin hits are rebuilt; hits on other lanes stay as they are.
    let existing = skin_hits(hits, id);
    if existing.is_empty() {
        return;
    }

    let mut chosen_normal: Option<SampleSet> = None;
    let mut chosen_add_set: Option<SampleSet> = preferred_addition_set;
    let mut add_roles: Vec<Hitsound> = Vec::new();

    for (lane, ..) in &existing {
        if !is_default_skin_lane(hits, lane) {
            continue;
        }
        if let SampleIdentity::Standard { set, sound: Sound::Hit(role), .. } = *lane {
            match role {
                Hitsound::Normal => chosen_normal = Some(set),
                Hitsound::Whistle | Hitsound::Finish | Hitsound::Clap => {
                    if chosen_add_set.is_none() {
                        chosen_add_set = Some(set);
                    }
                    if !add_roles.contains(&role) {
                        add_roles.push(role);
                    }
                }
            }
        }
    }

    for (lane, ..) in &existing {
        hits.remove_hit(id, lane);
    }

    if chosen_normal.is_none() && !add_roles.is_empty() {
        chosen_normal = chosen_add_set;
    }
    if let Some(nset) = chosen_normal {
        put_back_skin_hit(hits, id, canonical_default_lane(nset, Hitsound::Normal), vol, &existing);
    }
    if let Some(aset) = chosen_add_set {
        for role in add_roles {
            put_back_skin_hit(hits, id, canonical_default_lane(aset, role), vol, &existing);
        }
    }
    let kept = other_lane_volumes(hits, id);
    set_skin_volume(hits, id, vol, kept);
}

/// Whether [`enforce_default_moment`] would leave the hits of moment `id` as they are.
pub(crate) fn keeps_default_rules(hits: &Hitsounds, id: MomentId) -> bool {
    let moment = hits.moment(id);
    let Some(volume) = moment.hits().find(|lane| is_default_skin_lane(hits, lane)).map(|lane| moment.hit_volume(lane)) else { return true };
    let mut kept = hits.clone();
    enforce_default_moment(&mut kept, id, None, volume);
    kept.moment(id).plays_like(moment)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-editor-composer/unit/default_mode.rs"]
mod tests;
