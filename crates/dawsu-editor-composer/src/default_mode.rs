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
mod tests {
    use super::*;
    use crate::Composer;
    use dawsu_editor::tools::ToolTarget;
    use dawsu_foundation::SongTime;
    use dawsu_hitsounding::compile::mix_reason;
    use dawsu_hitsounding::decompile::{Decompiled, decompile};
    use dawsu_hitsounding::model::DrumStrike;
    use dawsu_osu_format::OsuFile;

    fn test_composer() -> Composer {
        let raw = concat!(
            "osu file format v14\r\n",
            "[General]\r\nMode:0\r\n",
            "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
            "[TimingPoints]\r\n0,500,4,1,0,60,1,0\r\n",
            "[HitObjects]\r\n",
            "256,192,1000,1,0,0:0:0:0:\r\n",
            "256,192,1500,1,0,0:0:0:0:\r\n",
            "256,192,2000,1,0,0:0:0:0:\r\n",
        );
        let file = OsuFile::read(raw.as_bytes().to_vec()).file;
        let Decompiled::Done(mut hits) = decompile(&file, &[], &|| false, &mut |_, _| {}) else {
            panic!("decompile");
        };
        for lane in canonical_default_lanes() {
            hits.ensure_virtual_lane(&lane);
        }
        let mut c = Composer::new(hits);
        c.default_hitsound_mode = true;
        c
    }

    fn assert_moment_zero_mix(hits: &Hitsounds, moment_idx: usize) {
        let m = &hits.moments()[moment_idx];
        assert!(!m.has_hit_volume_overrides(), "default mode must never leave per-hit volume overrides");
        let layers: Vec<(SampleIdentity, i32)> = m.hits().map(|l| (l.clone(), m.hit_volume(l))).collect();
        if !layers.is_empty() {
            assert_eq!(mix_reason(&layers), None, "expected zero MixReason, got layers={layers:?}");
        }
    }

    fn row_of(c: &Composer, set: SampleSet, sound: Hitsound) -> usize {
        let target = canonical_default_lane(set, sound);
        c.lanes.iter().position(|l| l == &target).expect("default lane present")
    }

    #[test]
    fn default_mode_smart_swaps_hitnormal_and_addition_banks_with_zero_mix() {
        let mut c = test_composer();
        c.protect_normals = true;
        c.insert_volume = 100;

        // Moment 0 starts with normal-hitnormal @ 60%. Placing drum-hitnormal smart-swaps even with protect_normals = true.
        let drum_norm = row_of(&c, SampleSet::Drum, Hitsound::Normal);
        c.begin("Insert drum normal");
        let placed = c.insert(SongTime::from_ms(1000.0), drum_norm as i32).expect("placed");
        c.commit();
        assert_eq!(placed.lane, canonical_default_lane(SampleSet::Drum, Hitsound::Normal));
        assert!(!c.hitsounds().moments()[0].has_hit(&canonical_default_lane(SampleSet::Normal, Hitsound::Normal)));
        assert_eq!(c.hitsounds().moments()[0].volume(), 60, "inherits existing moment volume");
        assert_moment_zero_mix(c.hitsounds(), 0);

        // Add drum-whistle then soft-clap on moment 0 -> whistle re-banks to soft-whistle alongside soft-clap.
        let drum_whistle = row_of(&c, SampleSet::Drum, Hitsound::Whistle);
        let soft_clap = row_of(&c, SampleSet::Soft, Hitsound::Clap);
        c.begin("Add whistle");
        c.insert(SongTime::from_ms(1000.0), drum_whistle as i32);
        c.commit();
        c.begin("Swap additions to soft");
        c.insert(SongTime::from_ms(1000.0), soft_clap as i32);
        c.commit();

        let m0 = &c.hitsounds().moments()[0];
        assert!(m0.has_hit(&canonical_default_lane(SampleSet::Drum, Hitsound::Normal)));
        assert!(m0.has_hit(&canonical_default_lane(SampleSet::Soft, Hitsound::Whistle)));
        assert!(m0.has_hit(&canonical_default_lane(SampleSet::Soft, Hitsound::Clap)));
        assert!(!m0.has_hit(&canonical_default_lane(SampleSet::Drum, Hitsound::Whistle)));
        assert_moment_zero_mix(c.hitsounds(), 0);

        // Single undo restores drum-whistle and removes soft-clap.
        c.undo();
        let m0 = &c.hitsounds().moments()[0];
        assert!(m0.has_hit(&canonical_default_lane(SampleSet::Drum, Hitsound::Whistle)));
        assert!(!m0.has_hit(&canonical_default_lane(SampleSet::Soft, Hitsound::Clap)));
    }

    #[test]
    fn default_mode_paint_step_toggle_and_volume_edits_keep_zero_mix_and_uniform_volume() {
        let mut c = test_composer();
        let soft_clap = row_of(&c, SampleSet::Soft, Hitsound::Clap);
        let drum_finish = row_of(&c, SampleSet::Drum, Hitsound::Finish);

        // Paint stroke across 1000..=2000 places soft-clap on all 3 moments.
        let count = c.paint_hits_on_lane(soft_clap, 1000.0, 2000.0);
        assert!(count >= 3);
        // Step-toggle drum-finish onto 1500 re-banks soft-clap to drum-clap on that moment.
        assert!(c.toggle_step_hit(drum_finish, 1500.0));
        let m1 = &c.hitsounds().moments()[1];
        assert!(m1.has_hit(&canonical_default_lane(SampleSet::Drum, Hitsound::Finish)));
        assert!(m1.has_hit(&canonical_default_lane(SampleSet::Drum, Hitsound::Clap)));
        assert!(!m1.has_hit(&canonical_default_lane(SampleSet::Soft, Hitsound::Clap)));
        for i in 0..3 {
            assert_moment_zero_mix(c.hitsounds(), i);
        }

        // Per-hit volume edit in default mode unifies the whole moment instead of splitting volumes.
        let key = crate::HitKey { moment: 1, lane: canonical_default_lane(SampleSet::Drum, Hitsound::Finish) };
        c.selected.replace([key.clone()]);
        assert!(c.volume_for_selected_hits(85, false));
        assert_eq!(c.hitsounds().moments()[1].volume(), 85);
        assert_moment_zero_mix(c.hitsounds(), 1);

        c.begin("Ramp hit value");
        c.set_hit_values(&[(key, 40)]);
        c.commit();
        assert_eq!(c.hitsounds().moments()[1].volume(), 40);
        assert_moment_zero_mix(c.hitsounds(), 1);
    }

    #[test]
    fn default_mode_addition_on_empty_moment_creates_matching_hitnormal() {
        let mut c = test_composer();
        let soft_clap = row_of(&c, SampleSet::Soft, Hitsound::Clap);
        c.begin("Insert on fresh time");
        let placed = c.insert(SongTime::from_ms(3000.0), soft_clap as i32).expect("placed");
        c.commit();
        let m = &c.hitsounds().moments()[placed.moment];
        assert!(m.has_hit(&canonical_default_lane(SampleSet::Soft, Hitsound::Normal)));
        assert!(m.has_hit(&canonical_default_lane(SampleSet::Soft, Hitsound::Clap)));
        assert_moment_zero_mix(c.hitsounds(), placed.moment);
    }

    #[test]
    fn default_mode_changing_only_hitnormal_set_preserves_unselected_addition_bank_and_rejects_custom_paint() {
        let mut c = test_composer();
        let soft_clap = row_of(&c, SampleSet::Soft, Hitsound::Clap);
        c.begin("Add soft clap");
        c.insert(SongTime::from_ms(1000.0), soft_clap as i32).unwrap();
        c.commit();

        // Moment 0 now has normal-hitnormal + soft-hitclap. Select only normal-hitnormal and switch to Drum.
        c.selected.replace([crate::HitKey { moment: 0, lane: canonical_default_lane(SampleSet::Normal, Hitsound::Normal) }]);
        assert!(c.set_selection_sample_set(SampleSet::Drum));
        let m = &c.hitsounds().moments()[0];
        assert!(m.has_hit(&canonical_default_lane(SampleSet::Drum, Hitsound::Normal)));
        assert!(m.has_hit(&canonical_default_lane(SampleSet::Soft, Hitsound::Clap)), "unselected addition bank must stay Soft");
        assert_moment_zero_mix(c.hitsounds(), 0);

        // Painting or step-toggling a non-default custom lane must not create empty moments or undo steps.
        let custom = SampleIdentity::File("custom-snare.wav".to_owned());
        c.lanes.push(custom);
        let custom_row = c.lanes.len() - 1;
        let moments_before = c.hitsounds().moments().len();
        let pos_before = c.history.position();
        assert_eq!(c.paint_hits_on_lane(custom_row, 4000.0, 4500.0), 0);
        assert!(!c.toggle_step_hit(custom_row, 4250.0));
        assert_eq!(c.hitsounds().moments().len(), moments_before);
        assert_eq!(c.history.position(), pos_before);
    }

    /// Draws a default Soft clap at `ms` as one step.
    fn insert_soft_clap(c: &mut Composer, ms: f64) -> crate::HitKey {
        let row = row_of(c, SampleSet::Soft, Hitsound::Clap);
        c.begin("Insert");
        let placed = c.insert(SongTime::from_ms(ms), row as i32).expect("placed");
        c.commit();
        placed
    }

    /// Draws a default hit on the 1000 ms moment and gives it a color and a strike.
    fn draw_colored(c: &mut Composer, set: SampleSet, sound: Hitsound) {
        let lane = canonical_default_lane(set, sound);
        let row = row_of(c, set, sound);
        c.begin("Insert");
        c.insert(SongTime::from_ms(1000.0), row as i32).expect("placed");
        c.commit();
        c.apply("fixture", |h| {
            assert!(h.set_hit_color(MomentId(0), &lane, Some("#123456")));
            assert!(h.set_strike(MomentId(0), &lane, DrumStrike { velocity: 40, row_id: None }));
        });
    }

    /// The color and the velocity of the default hit on the 1000 ms moment, when it is there.
    fn look_of(c: &Composer, set: SampleSet, sound: Hitsound) -> Option<(Option<&str>, Option<u8>)> {
        let lane = canonical_default_lane(set, sound);
        let m = &c.hitsounds().moments()[0];
        m.has_hit(&lane).then(|| (m.hit_color(&lane), m.strike(&lane).map(|strike| strike.velocity)))
    }

    #[test]
    fn default_mode_changing_the_hitnormal_keeps_the_color_and_strike_of_the_clap() {
        let mut c = test_composer();
        draw_colored(&mut c, SampleSet::Soft, Hitsound::Clap);
        c.selected.replace([crate::HitKey { moment: 0, lane: canonical_default_lane(SampleSet::Normal, Hitsound::Normal) }]);
        assert!(c.set_selection_sample_set(SampleSet::Drum));
        assert_eq!(look_of(&c, SampleSet::Drum, Hitsound::Normal), Some((None, None)), "the hitnormal is a Drum one");
        assert_eq!(look_of(&c, SampleSet::Soft, Hitsound::Clap), Some((Some("#123456"), Some(40))));
    }

    #[test]
    fn default_mode_a_whistle_that_changes_its_bank_keeps_its_color_and_strike() {
        let mut c = test_composer();
        draw_colored(&mut c, SampleSet::Drum, Hitsound::Whistle);
        insert_soft_clap(&mut c, 1000.0);
        assert_eq!(look_of(&c, SampleSet::Soft, Hitsound::Clap), Some((None, None)), "the drawn clap has no color of its own");
        assert_eq!(look_of(&c, SampleSet::Soft, Hitsound::Whistle), Some((Some("#123456"), Some(40))));
    }

    #[test]
    fn a_selected_hit_that_changes_its_bank_keeps_its_color_and_strike() {
        let kept = [false, true].map(|default_mode| {
            let mut c = test_composer();
            c.default_hitsound_mode = default_mode;
            draw_colored(&mut c, SampleSet::Soft, Hitsound::Clap);
            c.selected.replace([crate::HitKey { moment: 0, lane: canonical_default_lane(SampleSet::Soft, Hitsound::Clap) }]);
            assert!(c.set_selection_sample_set(SampleSet::Drum));
            let look = look_of(&c, SampleSet::Drum, Hitsound::Clap).expect("the clap is a Drum one");
            (default_mode, look.0.map(str::to_owned), look.1)
        });
        assert_eq!(kept, [false, true].map(|default_mode| (default_mode, Some("#123456".to_owned()), Some(40))));
    }

    fn normal_index(index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(index) }
    }

    /// The test composer plus an index-2 hitnormal (volume 30, a color) on the 1000 ms moment.
    fn composer_with_index_2_hit() -> (Composer, SampleIdentity) {
        let mut c = test_composer();
        let normal2 = normal_index(2);
        c.apply("fixture", |h| h.add_hit_with_volume_and_color(MomentId(0), normal2.clone(), 30, Some("#123456")));
        c.lanes.push(normal2.clone());
        (c, normal2)
    }

    /// The (volume, color) of the `lane` hit at `ms`, when there is one.
    fn hit_at(c: &Composer, ms: f64, lane: &SampleIdentity) -> Option<(i32, Option<String>)> {
        let m = c.hitsounds().moments().iter().find(|m| (m.time().ms() - ms).abs() < 1.0 && m.has_hit(lane))?;
        Some((m.hit_volume(lane), m.hit_color(lane).map(str::to_owned)))
    }

    /// Fix round 3 item 1: default mode shows index-2 rows, so a move or nudge there keeps the hit.
    #[test]
    fn default_mode_nudge_keeps_an_index_2_hit_with_its_volume_and_color() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let before = hit_at(&c, 1000.0, &normal2).expect("fixture hit");
        c.selected.replace([crate::HitKey { moment: 0, lane: normal2.clone() }]);
        c.nudge_ms(250.0);
        assert_eq!(hit_at(&c, 1250.0, &normal2), Some(before), "the nudged index-2 hit keeps its lane, volume and color");
        assert_eq!(c.selected.items().len(), 1, "the moved hit stays selected");
    }

    #[test]
    fn default_mode_move_of_a_skin_hit_and_an_index_2_hit_on_one_moment_keeps_both() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let skin = canonical_default_lane(SampleSet::Normal, Hitsound::Normal);
        let before = hit_at(&c, 1000.0, &normal2).expect("fixture hit");
        c.selected.replace([crate::HitKey { moment: 0, lane: skin.clone() }, crate::HitKey { moment: 0, lane: normal2.clone() }]);
        c.nudge_ms(250.0);
        assert!(hit_at(&c, 1250.0, &skin).is_some(), "the skin hit moved");
        assert_eq!(hit_at(&c, 1250.0, &normal2), Some(before), "the smart-swap did not strip the index-2 hit");
    }

    /// Fix round 4 item 1 (owner answer A): a skin hit placed on a moment with an index-2 hit
    /// keeps that hit, for place, nudge, drag move and paste.
    fn assert_index_2_hit_kept(c: &Composer, normal2: &SampleIdentity) {
        let m = &c.hitsounds().moments()[0];
        assert!(m.has_hit(normal2), "the index-2 hit at 1000 ms is still there");
        assert_eq!(m.hit_color(normal2), Some("#123456"), "it keeps its color");
        assert_eq!(m.hit_volume(normal2), 30, "it keeps its own volume");
    }

    /// Fix round 5 item 3: a skin hitnormal of another bank does not smart-swap an index-2 hitnormal.
    #[test]
    fn default_mode_drum_hitnormal_keeps_an_index_2_hitnormal() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let row = row_of(&c, SampleSet::Drum, Hitsound::Normal);
        c.begin("Insert");
        c.insert(SongTime::from_ms(1000.0), row as i32).expect("placed");
        c.commit();
        assert!(c.hitsounds().moments()[0].has_hit(&canonical_default_lane(SampleSet::Drum, Hitsound::Normal)));
        assert_index_2_hit_kept(&c, &normal2);
    }

    /// Fix round 5 item 4: Ctrl+Enter (move_selection_to) rebuilds the skin hits of the
    /// destination moment and leaves its index-2 hit as it is.
    #[test]
    fn default_mode_move_selection_to_keeps_an_index_2_hit_on_the_moment() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let row = row_of(&c, SampleSet::Soft, Hitsound::Clap);
        c.begin("Insert");
        let placed = c.insert(SongTime::from_ms(1500.0), row as i32).expect("placed");
        c.commit();
        c.selected.replace([crate::HitKey { moment: placed.moment, lane: placed.lane }]);
        assert_eq!(c.move_selection_to(1000.0), Ok(true));
        assert!(c.hitsounds().moments()[0].has_hit(&canonical_default_lane(SampleSet::Soft, Hitsound::Clap)), "the clap moved");
        assert_index_2_hit_kept(&c, &normal2);
    }

    /// Fix round 5 item 7: a map-file hit on the moment is kept like an index-2 hit.
    #[test]
    fn default_mode_place_keeps_a_file_lane_hit_on_the_moment() {
        let mut c = test_composer();
        let snare = SampleIdentity::File("custom-snare.wav".to_owned());
        c.apply("fixture", |h| h.add_hit_with_volume_and_color(MomentId(0), snare.clone(), 30, Some("#123456")));
        let row = row_of(&c, SampleSet::Soft, Hitsound::Clap);
        c.begin("Insert");
        c.insert(SongTime::from_ms(1000.0), row as i32).expect("placed");
        c.commit();
        assert_index_2_hit_kept(&c, &snare);
    }

    #[test]
    fn default_mode_place_keeps_an_index_2_hit_on_the_moment() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let row = row_of(&c, SampleSet::Soft, Hitsound::Clap);
        c.begin("Insert");
        c.insert(SongTime::from_ms(1000.0), row as i32).expect("placed");
        c.commit();
        assert!(c.hitsounds().moments()[0].has_hit(&canonical_default_lane(SampleSet::Soft, Hitsound::Clap)));
        assert_index_2_hit_kept(&c, &normal2);
    }

    #[test]
    fn default_mode_nudge_onto_a_moment_keeps_its_index_2_hit() {
        let (mut c, normal2) = composer_with_index_2_hit();
        // The skin clap of a new 1500 ms hit, nudged onto 1000 ms.
        let placed = insert_soft_clap(&mut c, 1500.0);
        c.selected.replace([placed]);
        c.nudge_ms(-500.0);
        assert!(c.hitsounds().moments()[0].has_hit(&canonical_default_lane(SampleSet::Soft, Hitsound::Clap)), "the clap moved");
        assert_index_2_hit_kept(&c, &normal2);
    }

    #[test]
    fn default_mode_drag_move_onto_a_moment_keeps_its_index_2_hit() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let placed = insert_soft_clap(&mut c, 2000.0);
        c.begin("Move hits");
        c.move_items_in_view(&[placed], -1000.0, 0, None);
        c.commit();
        assert!(c.hitsounds().moments()[0].has_hit(&canonical_default_lane(SampleSet::Soft, Hitsound::Clap)), "the clap moved");
        assert_index_2_hit_kept(&c, &normal2);
    }

    #[test]
    fn default_mode_paste_onto_a_moment_keeps_its_index_2_hit() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let soft_clap = canonical_default_lane(SampleSet::Soft, Hitsound::Clap);
        let placed = insert_soft_clap(&mut c, 2000.0);
        c.selected.replace([crate::HitKey { moment: placed.moment, lane: soft_clap.clone() }]);
        c.copy();
        assert_eq!(c.paste(1000.0), crate::PasteReport { added: 1, skipped: 0 });
        assert!(c.hitsounds().moments()[0].has_hit(&soft_clap));
        assert_index_2_hit_kept(&c, &normal2);
    }

    /// Fix round 4 item 3: the index-2 hit first (primary) in the selection; a one-pass
    /// `put_back` would place it, then let the skin hit's smart-swap strip it.
    #[test]
    fn default_mode_move_with_the_index_2_hit_first_keeps_both() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let skin = canonical_default_lane(SampleSet::Normal, Hitsound::Normal);
        let before = hit_at(&c, 1000.0, &normal2).expect("fixture hit");
        c.selected.replace([crate::HitKey { moment: 0, lane: normal2.clone() }, crate::HitKey { moment: 0, lane: skin.clone() }]);
        c.nudge_ms(250.0);
        // Skin first: the skin hit keeps 60; a one-pass put_back would give it the index-2 hit's 30.
        assert_eq!(hit_at(&c, 1250.0, &skin).map(|(volume, _)| volume), Some(60), "the skin hit moved with its volume");
        assert_eq!(hit_at(&c, 1250.0, &normal2), Some(before), "the index-2 hit survived the move");
    }

    #[test]
    fn default_mode_paste_with_the_index_2_hit_first_keeps_both() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let skin = canonical_default_lane(SampleSet::Normal, Hitsound::Normal);
        let before = hit_at(&c, 1000.0, &normal2).expect("fixture hit");
        c.selected.replace([crate::HitKey { moment: 0, lane: normal2.clone() }, crate::HitKey { moment: 0, lane: skin.clone() }]);
        c.copy();
        assert_eq!(c.paste(3000.0), crate::PasteReport { added: 2, skipped: 0 });
        assert_eq!(hit_at(&c, 3000.0, &skin).map(|(volume, _)| volume), Some(60), "the skin hit was pasted with its volume");
        assert_eq!(hit_at(&c, 3000.0, &normal2), Some(before), "the index-2 hit was pasted and kept");
    }

    #[test]
    fn default_mode_row_move_across_the_divider_keeps_the_hit() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let skin = canonical_default_lane(SampleSet::Normal, Hitsound::Normal);
        let rows = [row_of(&c, SampleSet::Normal, Hitsound::Normal), c.lanes.len() - 1];
        // Down: the skin hit at 1500 ms goes onto the index-2 row under the divider.
        c.selected.replace([crate::HitKey { moment: 1, lane: skin.clone() }]);
        c.move_rows_in_view(&rows, 1);
        assert!(hit_at(&c, 1500.0, &normal2).is_some(), "the hit moved down onto the index-2 row");
        // Up: the index-2 hit at 1000 ms goes onto the skin row.
        c.selected.replace([crate::HitKey { moment: 0, lane: normal2.clone() }]);
        c.move_rows_in_view(&rows, -1);
        assert!(hit_at(&c, 1000.0, &skin).is_some(), "the hit moved up onto the skin row");
    }

    /// R-B3-HIDDEN-HITS-FOLLOWUP item 1: every Volume edit on the moment or its skin hits sets the
    /// skin hits only; the kept index-2 hit (30, a color) stays as it is, and undo restores 60.
    #[test]
    fn default_mode_volume_edits_on_skin_hits_keep_the_kept_hit_volume() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let skin = canonical_default_lane(SampleSet::Normal, Hitsound::Normal);
        let kept = hit_at(&c, 1000.0, &normal2).expect("fixture hit");
        let skin_key = crate::HitKey { moment: 0, lane: skin.clone() };
        let volumes = |c: &Composer| (c.hitsounds().moments()[0].hit_volume(&skin), hit_at(c, 1000.0, &normal2));
        type Edit = fn(&mut Composer, &crate::HitKey, &SampleIdentity);
        let edits: [(&str, i32, Edit); 9] = [
            ("selected hits", 85, |c, _, _| assert!(c.volume_for_selected_hits(85, false))),
            ("all lanes", 85, |c, _, _| assert!(c.volume_for_lanes(85, false, None))),
            ("all lanes, relative", 85, |c, _, _| assert!(c.volume_for_lanes(25, true, None))),
            ("moment at", 85, |c, _, _| assert!(c.set_moment_volume_at(1000.0, 85, None))),
            ("paint stroke", 85, |c, k, _| {
                c.begin("Paint");
                c.set_hit_values(&[(k.clone(), 85)]);
                c.commit();
            }),
            ("ramp over both rows", 85, |c, k, kept| {
                c.begin("Ramp");
                c.set_values(&[(k.clone(), 85), (crate::HitKey { moment: 0, lane: kept.clone() }, 85)]);
                c.commit();
            }),
            ("scale selected hits", 90, |c, _, _| assert!(c.scale_volume_for_selected_hits(150.0))),
            ("scale all lanes", 90, |c, _, _| assert!(c.scale_volume_for_lanes(150.0, None))),
            ("scale by volume", 90, |c, _, _| assert!(c.scale_by_volume(crate::VolumeScope::Selected, 0, 100, 150.0))),
        ];
        for (name, expected, edit) in edits {
            c.selected.replace([skin_key.clone()]);
            edit(&mut c, &skin_key, &normal2);
            let (skin_volume, kept_after) = volumes(&c);
            assert_eq!(skin_volume, expected, "{name}: the skin hits took the edit");
            assert_eq!(kept_after, Some(kept.clone()), "{name}: the kept index-2 hit keeps its own volume and color");
            c.undo();
            assert_eq!(volumes(&c), (60, Some(kept.clone())), "{name}: undo restores both");
        }
    }

    /// R-B3-HIDDEN-HITS-FOLLOWUP item 1: a Volume edit on the kept index-2 hit sets only that hit.
    #[test]
    fn default_mode_volume_edit_on_the_kept_hit_sets_only_that_hit() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let skin = canonical_default_lane(SampleSet::Normal, Hitsound::Normal);
        let key = crate::HitKey { moment: 0, lane: normal2.clone() };
        c.selected.replace([key.clone()]);
        assert!(c.volume_for_selected_hits(80, false));
        assert_eq!(hit_at(&c, 1000.0, &normal2), Some((80, Some("#123456".to_owned()))));
        assert_eq!(c.hitsounds().moments()[0].hit_volume(&skin), 60, "the skin hit is unchanged");
        c.begin("Paint");
        c.set_hit_values(&[(key, 50)]);
        c.commit();
        assert_eq!(hit_at(&c, 1000.0, &normal2).map(|(v, _)| v), Some(50));
        assert_eq!(c.hitsounds().moments()[0].hit_volume(&skin), 60, "the skin hit is unchanged");
        c.undo();
        c.undo();
        assert_eq!(hit_at(&c, 1000.0, &normal2).map(|(v, _)| v), Some(30), "undo restores the kept hit");
    }

    /// Item 1: a lane-scoped or all-lanes Volume edit with only the kept hit picked sets only that
    /// hit (Volume lane stroke scoped to its row, selection volume with only it selected).
    #[test]
    fn default_mode_scoped_volume_edits_on_the_kept_hit_set_only_that_hit() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let skin = canonical_default_lane(SampleSet::Normal, Hitsound::Normal);
        let scope = std::collections::BTreeSet::from([normal2.clone()]);
        c.selected.replace([crate::HitKey { moment: 0, lane: normal2.clone() }]);
        let checks: [(&str, bool); 3] = [
            ("volume lane stroke", c.set_moment_volume_at(1000.0, 80, Some(&scope))),
            ("lane scope", c.volume_for_lanes(70, false, Some(&scope))),
            ("all lanes, only the kept hit selected", c.volume_for_lanes(65, false, None)),
        ];
        for (name, changed) in checks {
            assert!(changed, "{name}: the edit changed something");
        }
        assert_eq!(hit_at(&c, 1000.0, &normal2).map(|(v, _)| v), Some(65), "the kept hit took the edits");
        assert_eq!(c.hitsounds().moments()[0].hit_volume(&skin), 60, "the skin hit is unchanged");
    }

    /// A moment edit on a moment whose only hit is kept changes that hit (else it would do nothing).
    #[test]
    fn default_mode_moment_volume_edit_on_a_kept_only_moment_sets_its_hit() {
        let mut c = test_composer();
        let snare = SampleIdentity::File("custom-snare.wav".to_owned());
        c.apply("fixture", |h| {
            let id = h.add_moment(SongTime::from_ms(3000.0), 30);
            h.add_hit_with_volume(id, snare.clone(), 30);
        });
        assert!(c.set_moment_volume_at(3000.0, 70, None));
        assert_eq!(hit_at(&c, 3000.0, &snare).map(|(v, _)| v), Some(70));
    }

    /// Moment 0 in Default mode: hitnormal and clap at 60, the kept index-2 hit at 30 (a color).
    /// Returns the composer and the (hitnormal, clap, kept) lanes.
    fn composer_with_clap_and_index_2_hit() -> (Composer, [SampleIdentity; 3]) {
        let (mut c, normal2) = composer_with_index_2_hit();
        let skin = canonical_default_lane(SampleSet::Normal, Hitsound::Normal);
        let clap = canonical_default_lane(SampleSet::Normal, Hitsound::Clap);
        c.apply("fixture", |h| h.add_hit_with_volume(MomentId(0), clap.clone(), 60));
        (c, [skin, clap, normal2])
    }

    /// The (hitnormal, clap, kept) volumes on moment 0.
    fn three_volumes(c: &Composer, lanes: &[SampleIdentity; 3]) -> (i32, i32, i32) {
        let m = &c.hitsounds().moments()[0];
        (m.hit_volume(&lanes[0]), m.hit_volume(&lanes[1]), m.hit_volume(&lanes[2]))
    }

    /// A Volume edit under test; it gets the (hitnormal, clap, kept) lanes.
    type LaneEdit = fn(&mut Composer, &[SampleIdentity; 3]) -> bool;

    /// Runs each edit with `selected` picked, checks the volumes it leaves, then checks undo.
    fn check_edits(c: &mut Composer, lanes: &[SampleIdentity; 3], selected: &[usize], edits: &[(&str, (i32, i32, i32), LaneEdit)]) {
        for (name, expected, edit) in edits {
            c.selected.replace(selected.iter().map(|&i| crate::HitKey { moment: 0, lane: lanes[i].clone() }));
            assert!(edit(c, lanes), "{name}: the edit changed something");
            assert_eq!(three_volumes(c, lanes), *expected, "{name}");
            c.undo();
            assert_eq!(three_volumes(c, lanes), (60, 60, 30), "{name}: undo restores all three");
        }
    }

    /// Fix round 1 item 2: Scale with only the kept hit selected scales that hit only.
    #[test]
    fn default_mode_scale_with_only_the_kept_hit_selected_sets_only_that_hit() {
        let (mut c, lanes) = composer_with_clap_and_index_2_hit();
        check_edits(
            &mut c,
            &lanes,
            &[2],
            &[
                ("scale all lanes", (60, 60, 45), |c, _| c.scale_volume_for_lanes(150.0, None)),
                ("scale by volume, selected", (60, 60, 45), |c, _| c.scale_by_volume(crate::VolumeScope::Selected, 0, 100, 150.0)),
            ],
        );
    }

    /// Fix round 1 item 3: a scope that names a skin lane and the kept lane edits both, and the
    /// skin hits stay one volume.
    #[test]
    fn default_mode_scope_naming_a_skin_lane_and_the_kept_lane_edits_both() {
        let (mut c, lanes) = composer_with_clap_and_index_2_hit();
        fn both(l: &[SampleIdentity; 3]) -> std::collections::BTreeSet<SampleIdentity> {
            std::collections::BTreeSet::from([l[0].clone(), l[2].clone()])
        }
        check_edits(
            &mut c,
            &lanes,
            &[0],
            &[
                ("lane scope", (80, 80, 80), |c, l| c.volume_for_lanes(80, false, Some(&both(l)))),
                ("lane scope, relative", (75, 75, 45), |c, l| c.volume_for_lanes(15, true, Some(&both(l)))),
                ("volume lane stroke", (80, 80, 80), |c, l| c.set_moment_volume_at(1000.0, 80, Some(&both(l)))),
                ("scale lane scope", (90, 90, 45), |c, l| c.scale_volume_for_lanes(150.0, Some(&both(l)))),
            ],
        );
    }

    /// Fix round 1 item 4: hitnormal, clap and the kept hit all selected: every scope edits all
    /// three, each from its own volume, and the skin hits stay one volume.
    #[test]
    fn default_mode_volume_edit_with_all_three_hits_selected_edits_each() {
        let (mut c, lanes) = composer_with_clap_and_index_2_hit();
        check_edits(
            &mut c,
            &lanes,
            &[0, 1, 2],
            &[
                ("all lanes", (85, 85, 55), |c, _| c.volume_for_lanes(25, true, None)),
                ("all lanes, absolute", (80, 80, 80), |c, _| c.volume_for_lanes(80, false, None)),
                ("selected lanes", (85, 85, 55), |c, l| c.volume_for_lanes(25, true, Some(&l.iter().cloned().collect()))),
                ("selected hits", (85, 85, 55), |c, _| c.volume_for_selected_hits(25, true)),
            ],
        );
    }

    /// Fix round 1 item 5: a lane-scoped Scale on the skin row scales the skin hits only; on the
    /// kept row it scales the kept hit only.
    #[test]
    fn default_mode_lane_scoped_scale_sets_the_scoped_row_only() {
        let (mut c, lanes) = composer_with_clap_and_index_2_hit();
        check_edits(
            &mut c,
            &lanes,
            &[0],
            &[
                ("scale by volume, skin row", (90, 90, 30), |c, _| c.scale_by_volume(crate::VolumeScope::SelectedLanes, 0, 100, 150.0)),
                ("scale skin lane", (90, 90, 30), |c, l| c.scale_volume_for_lanes(150.0, Some(&std::collections::BTreeSet::from([l[0].clone()])))),
            ],
        );
        check_edits(
            &mut c,
            &lanes,
            &[2],
            &[
                ("scale by volume, kept row", (60, 60, 45), |c, _| c.scale_by_volume(crate::VolumeScope::SelectedLanes, 0, 100, 150.0)),
                ("scale kept lane", (60, 60, 45), |c, l| c.scale_volume_for_lanes(150.0, Some(&std::collections::BTreeSet::from([l[2].clone()])))),
            ],
        );
    }

    /// Fix round 2 (tests#2 M1): Scale by volume on "All hits" is a moment edit (the kept hit keeps
    /// its volume, whatever is selected); the min..max range checks each hit's own volume.
    #[test]
    fn default_mode_scale_by_volume_all_and_range_keep_the_kept_hit() {
        let (mut c, lanes) = composer_with_clap_and_index_2_hit();
        let all: LaneEdit = |c, _| c.scale_by_volume(crate::VolumeScope::All, 0, 100, 150.0);
        check_edits(&mut c, &lanes, &[], &[("all hits, none selected", (90, 90, 30), all)]);
        check_edits(&mut c, &lanes, &[2], &[("all hits, kept hit selected", (90, 90, 30), all)]);
        check_edits(
            &mut c,
            &lanes,
            &[0, 1, 2],
            &[
                ("selected, range 50..100", (90, 90, 30), |c, _| c.scale_by_volume(crate::VolumeScope::Selected, 50, 100, 150.0)),
                ("all hits, range 50..100", (90, 90, 30), |c, _| c.scale_by_volume(crate::VolumeScope::All, 50, 100, 150.0)),
            ],
        );
    }

    /// Fix round 1 item 6: a moment edit to the skin hits' own volume changes nothing.
    #[test]
    fn default_mode_moment_volume_edit_to_the_same_volume_is_a_no_op() {
        let (mut c, lanes) = composer_with_clap_and_index_2_hit();
        let version = c.history.version();
        assert!(!c.set_moment_volume_at(1000.0, 60, None));
        assert_eq!((three_volumes(&c, &lanes), c.history.version()), ((60, 60, 30), version));
    }

    /// Fix round 3 item 3: a default-mode paste of an index-2 hit places it and counts it.
    #[test]
    fn default_mode_paste_of_an_index_2_hit_places_and_counts_it() {
        let (mut c, normal2) = composer_with_index_2_hit();
        let before = hit_at(&c, 1000.0, &normal2).expect("fixture hit");
        c.selected.replace([crate::HitKey { moment: 0, lane: normal2.clone() }]);
        c.copy();
        let report = c.paste(3000.0);
        assert_eq!(report, crate::PasteReport { added: 1, skipped: 0 });
        assert_eq!(hit_at(&c, 3000.0, &normal2), Some(before));
        let selected = c.selected_keys_in_order();
        assert_eq!(selected.len(), 1);
        assert!(c.hitsounds().moments()[selected[0].moment].has_hit(&selected[0].lane), "the selection holds the real hit");
    }

    /// Fix round 3 item 2: an index-1 skin hit is the same default lane; paste keeps it and skips.
    #[test]
    fn default_mode_paste_onto_an_index_1_skin_hit_keeps_it_and_reports_the_skip() {
        let raw = concat!(
            "osu file format v14\r\n",
            "[General]\r\nMode:0\r\n",
            "[TimingPoints]\r\n0,500,4,1,0,60,1,0\r\n",
            "[HitObjects]\r\n",
            "256,192,1000,1,0,0:0:0:0:\r\n",
            "256,192,1500,1,0,0:0:1:0:\r\n",
        );
        let file = OsuFile::read(raw.as_bytes().to_vec()).file;
        let Decompiled::Done(hits) = decompile(&file, &[], &|| false, &mut |_, _| {}) else {
            panic!("decompile");
        };
        let mut c = Composer::new(hits);
        c.default_hitsound_mode = true;
        let (normal0, normal1) = (normal_index(0), normal_index(1));
        let at = |c: &Composer, ms: f64| c.hitsounds().moments().iter().position(|m| (m.time().ms() - ms).abs() < 1.0).unwrap();
        let kept = at(&c, 1500.0);
        assert!(is_default_skin_lane(c.hitsounds(), &normal1), "fixture: index 1 plays the skin sample");
        c.apply("fixture", |h| {
            h.set_hit_color(MomentId(kept), &normal1, Some("#00FF00"));
        });
        let before = hit_at(&c, 1500.0, &normal1).expect("fixture index-1 hit");
        c.selected.replace([crate::HitKey { moment: at(&c, 1000.0), lane: normal0 }]);
        c.copy();

        let report = c.paste(1500.0);

        assert_eq!(report, crate::PasteReport { added: 0, skipped: 1 });
        assert_eq!(hit_at(&c, 1500.0, &normal1), Some(before), "the index-1 hit keeps its volume and color");
    }

    #[test]
    fn a_copied_hit_leaves_the_volume_of_the_skin_hits_alone() {
        let mut c = test_composer();
        let custom = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: dawsu_foundation::CustomIndex::new(2) };
        c.apply("fixture", |hits| {
            hits.add_hit_with_volume(MomentId(0), custom.clone(), 90);
        });
        c.add_edit_lanes(vec![custom.clone()]);
        // Copies what `lane` has at 1000 ms to 1500 ms.
        let copy = |c: &mut Composer, lane: &SampleIdentity| {
            c.set_range(Some(dawsu_editor::tools::TimeRange { from: SongTime::from_ms(900.0), to: SongTime::from_ms(1100.0), from_row: 0, to_row: 0 }));
            c.range_lanes = [lane.clone()].into();
            assert!(c.edit_marked_range(crate::RangeOperation::Copy, 500.0));
        };
        let at_1500 = |c: &Composer| {
            let m = &c.hitsounds().moments()[1];
            let mut hits: Vec<_> = m.hits().map(|lane| (lane.clone(), m.hit_volume(lane))).collect();
            hits.sort_by_key(|(_, volume)| *volume);
            hits
        };
        let normal = canonical_default_lane(SampleSet::Normal, Hitsound::Normal);
        let there = [(normal.clone(), 60), (custom.clone(), 90)];
        copy(&mut c, &custom);
        assert_eq!(at_1500(&c), there);
        copy(&mut c, &custom);
        assert_eq!(at_1500(&c), there, "the second copy finds the hit there already");
        c.apply("fixture", |hits| hits.set_hit_volume(MomentId(0), &normal, 95));
        copy(&mut c, &normal);
        assert_eq!(at_1500(&c), there, "a hit that is there already keeps its volume");

        // A skin hit takes over the volume of the skin hits that are there, as with Paste.
        let clap = canonical_default_lane(SampleSet::Normal, Hitsound::Clap);
        c.apply("fixture", |hits| {
            hits.add_hit_with_volume(MomentId(0), clap.clone(), 95);
        });
        copy(&mut c, &clap);
        assert_eq!(at_1500(&c).iter().map(|(_, volume)| *volume).collect::<Vec<_>>(), [60, 60, 90]);

        c.selected.replace([crate::HitKey { moment: 1, lane: custom.clone() }]);
        assert!(c.set_selection_sample_set(SampleSet::Drum));
        assert_eq!(at_1500(&c).iter().map(|(_, volume)| *volume).collect::<Vec<_>>(), [60, 60, 90], "another set for the custom hit only");

        // Where nothing is yet, each hit keeps its own volume, whichever comes first.
        for lanes in [[custom.clone(), normal.clone()], [normal.clone(), custom.clone()]] {
            let mut c = test_composer();
            c.apply("fixture", |hits| {
                hits.add_hit_with_volume(MomentId(0), custom.clone(), 90);
            });
            c.selected.replace(lanes.map(|lane| crate::HitKey { moment: 0, lane }));
            assert!(c.move_selection_start(5000.0));
            let m = c.hitsounds().moments().iter().find(|m| m.time().ms() == 5000.0).unwrap();
            assert_eq!([&normal, &custom].map(|lane| m.hit_volume(lane)), [60, 90]);
        }
    }

    #[test]
    fn a_skin_hit_that_becomes_a_file_leaves_the_other_skin_hits_a_hitnormal() {
        // Index 1 without a file plays the skin. Only drum-hitnormal.wav is there.
        let raw = "osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,1,1,60,1,0\r\n[HitObjects]\r\n256,192,1000,1,8,0:0:0:0:\r\n";
        let file = OsuFile::read(raw.as_bytes().to_vec()).file;
        let Decompiled::Done(hits) = decompile(&file, &["drum-hitnormal.wav".into()], &|| false, &mut |_, _| {}) else { panic!("decompile") };
        let mut c = Composer::new(hits);
        c.default_hitsound_mode = true;
        let index_1 = |set, role| SampleIdentity::Standard { set, sound: Sound::Hit(role), index: dawsu_foundation::CustomIndex::new(1) };
        let normal = index_1(SampleSet::Normal, Hitsound::Normal);
        assert!(c.hitsounds().moments()[0].has_hit(&normal), "{:?}", c.hitsounds().moments()[0].hits().collect::<Vec<_>>());
        c.selected.replace([crate::HitKey { moment: 0, lane: normal }]);
        assert!(c.set_selection_sample_set(SampleSet::Drum));
        let hits = c.hitsounds();
        let skin: Vec<_> = hits.moments()[0].hits().filter(|lane| is_default_skin_lane(hits, lane)).collect();
        assert!(skin.iter().any(|lane| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. })), "{skin:?}");
    }

    fn index_1(set: SampleSet, role: Hitsound) -> SampleIdentity {
        SampleIdentity::Standard { set, sound: Sound::Hit(role), index: dawsu_foundation::CustomIndex::new(1) }
    }

    /// One circle at 1000 ms with `sounds`, at 40 % and with the sample number 1. That number plays the
    /// skin where the mapset, `files`, has no sound of its own.
    fn circle_with_index_1(sounds: i32, files: &[&str]) -> Composer {
        let raw = format!(
            "osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,1,1,40,1,0\r\n[HitObjects]\r\n256,192,1000,1,{sounds},0:0:0:0:\r\n"
        );
        let files: Vec<String> = files.iter().map(ToString::to_string).collect();
        let Decompiled::Done(hits) = decompile(&OsuFile::read(raw.into_bytes()).file, &files, &|| false, &mut |_, _| {}) else { panic!("decompile") };
        let mut c = Composer::new(hits);
        c.default_hitsound_mode = true;
        c
    }

    fn volumes_at(c: &Composer, moment: usize) -> Vec<(SampleIdentity, i32)> {
        let m = &c.hitsounds().moments()[moment];
        m.hits().map(|lane| (lane.clone(), m.hit_volume(lane))).collect()
    }

    #[test]
    fn a_new_set_for_one_addition_leaves_the_other_hits_as_they_are() {
        use SampleSet::{Drum, Normal, Soft};
        // The clap becomes a file of the mapset. The whistle stays Normal.
        let mut c = circle_with_index_1(2 | 8, &["drum-hitclap.wav"]);
        c.selected.replace([crate::HitKey { moment: 0, lane: index_1(Normal, Hitsound::Clap) }]);
        assert!(c.set_selection_sample_set(Drum));
        let skin = |set, role| canonical_default_lane(set, role);
        assert_eq!(volumes_at(&c, 0), [(skin(Normal, Hitsound::Normal), 40), (skin(Normal, Hitsound::Whistle), 40), (index_1(Drum, Hitsound::Clap), 40)]);

        // A clap of the mapset becomes one of the skin. It takes the volume of the hitnormal.
        let clap = index_1(Normal, Hitsound::Clap);
        let mut c = circle_with_index_1(8, &["normal-hitclap.wav"]);
        c.apply("fixture", |hits| hits.set_hit_volume(MomentId(0), &clap, 80));
        c.selected.replace([crate::HitKey { moment: 0, lane: clap }]);
        assert!(c.set_selection_sample_set(Soft));
        assert_eq!(volumes_at(&c, 0), [(skin(Normal, Hitsound::Normal), 40), (skin(Soft, Hitsound::Clap), 40)]);
    }

    #[test]
    fn a_skin_hit_with_the_sample_number_1_stays_selected() {
        // Default mode writes it with the number 0.
        let (normal, soft) = (index_1(SampleSet::Normal, Hitsound::Normal), canonical_default_lane(SampleSet::Soft, Hitsound::Normal));
        let mut c = circle_with_index_1(0, &[]);
        c.selected.replace([crate::HitKey { moment: 0, lane: normal.clone() }]);
        assert!(c.set_selection_sample_set(SampleSet::Soft));
        assert_eq!(c.selected.items().iter().collect::<Vec<_>>(), [&crate::HitKey { moment: 0, lane: soft }], "after another set");

        let mut c = circle_with_index_1(0, &[]);
        c.selected.replace([crate::HitKey { moment: 0, lane: normal }]);
        assert!(c.move_selection_start(5000.0));
        let selected: Vec<f64> = c.selected.items().iter().map(|key| c.hitsounds().moments()[key.moment].time().ms()).collect();
        assert_eq!(selected, [5000.0], "after a move");
    }

    #[test]
    fn undo_of_a_pasted_file_does_not_select_the_skin_hit_there() {
        let (file, skin) = (index_1(SampleSet::Normal, Hitsound::Clap), canonical_default_lane(SampleSet::Normal, Hitsound::Clap));
        let mut c = circle_with_index_1(8, &["normal-hitclap.wav"]);
        c.add(2000.0, skin.clone(), 40, 1.0);
        c.selected.replace([crate::HitKey { moment: 0, lane: file.clone() }]);
        c.copy();
        assert_eq!(c.paste(2000.0).added, 1);
        c.undo();
        assert!(c.selected.is_empty(), "the skin clap was there before");
        c.redo();
        c.remove_selected();
        let there: Vec<_> = volumes_at(&c, 1).into_iter().map(|(lane, _)| lane).collect();
        assert_eq!(there, [skin, file]);
    }

    #[test]
    fn a_skin_hit_copied_onto_a_custom_hit_takes_its_volume_as_with_paste() {
        let (custom, clap) = (SampleIdentity::File("kick.wav".into()), canonical_default_lane(SampleSet::Normal, Hitsound::Clap));
        let fixture = || {
            let mut c = test_composer();
            c.apply("fixture", |hits| {
                hits.set_volume(MomentId(0), 80);
                hits.add_hit_with_volume(MomentId(0), clap.clone(), 80);
                let there: Vec<_> = hits.moments()[1].hits().cloned().collect();
                for lane in there {
                    hits.remove_hit(MomentId(1), &lane);
                }
                hits.add_hit_with_volume(MomentId(1), custom.clone(), 40);
            });
            c.selected.replace([crate::HitKey { moment: 0, lane: clap.clone() }]);
            c
        };
        let clap_at_1500 = |c: &Composer| volumes_at(c, 1).into_iter().find(|(lane, _)| *lane == clap).map(|(_, volume)| volume);
        let mut pasted = fixture();
        pasted.copy();
        pasted.paste(1500.0);
        assert_eq!(clap_at_1500(&pasted), Some(40));
        let mut moved = fixture();
        assert!(moved.move_selection_start(1500.0));
        assert_eq!(clap_at_1500(&moved), Some(40));
    }
}
