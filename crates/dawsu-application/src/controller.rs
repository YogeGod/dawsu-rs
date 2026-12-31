use dawsu_editor::tools::{PointerButton, PointerInput, ToolKind};
use dawsu_editor::volume_ramp::{RampShape, ramp};
use dawsu_editor_composer::Composer;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Hitsounds, Moment, MomentId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::convert::Infallible;

pub(super) enum ControllerStroke {
    Drag {
        start: i32,
        /// Each bar, with where it stood when the stroke began (`VolumeBar::current_reference`).
        originals: Vec<(VolumeBar, i32)>,
    },
    Paint {
        last: (f64, i32),
        originals: HashMap<usize, VolumeBar>,
        scope: Option<BTreeSet<SampleIdentity>>,
        active_lane: Option<SampleIdentity>,
        zoom: f64,
        anchor: Option<(MomentId, f64)>,
    },
    Spread(VolumeSpread),
    Transform(crate::controller_transform::VolumeTransformStroke),
}

fn moment_in_scope(hits: &Hitsounds, moment: &Moment, scope: Option<&BTreeSet<SampleIdentity>>) -> bool {
    match scope {
        None => moment.hits().next().is_some(),
        Some(lanes) => moment.hits().any(|lane| lanes.contains(hits.lane_slot(lane).unwrap_or(lane))),
    }
}

pub(super) struct VolumeBar {
    pub(super) moment: MomentId,
    pub(super) shared: i32,
    pub(super) gains: Vec<(SampleIdentity, i32)>,
    pub(super) scoped_only: bool,
    primary_lane: Option<SampleIdentity>,
    /// Default mode: the bar sets its hits with `default_mode::set_default_volumes`.
    pub(super) default_mode: bool,
}

/// The `(lane, volume)` of each hit a Volume-lane stroke on moment `id` sets: the hits in `scope`
/// (all hits when `None`). In Default mode the skin hits go as one group and a kept hit only when
/// `scope` names its row or, with no scope, `selected` (the hits selected on the moment) has it.
fn stroke_gains(
    hits: &Hitsounds,
    id: MomentId,
    scope: Option<&BTreeSet<SampleIdentity>>,
    default_mode: bool,
    selected: &BTreeSet<SampleIdentity>,
) -> Vec<(SampleIdentity, i32)> {
    let moment = hits.moment(id);
    let in_scope = |lane: &SampleIdentity| scope.is_none_or(|lanes| lanes.contains(hits.lane_slot(lane).unwrap_or(lane)));
    let lanes: Vec<SampleIdentity> = if default_mode {
        // No lane scope: the hits selected on the moment name the hits (none selected: a moment edit).
        let in_selection = |lane: &SampleIdentity| selected.contains(lane);
        let picked: Option<&dyn Fn(&SampleIdentity) -> bool> = if scope.is_some() {
            Some(&in_scope)
        } else if selected.is_empty() {
            None
        } else {
            Some(&in_selection)
        };
        dawsu_editor_composer::default_mode::volume_targets(hits, id, picked)
    } else {
        moment.hits().filter(|lane| in_scope(lane)).cloned().collect()
    };
    lanes.into_iter().map(|lane| (lane.clone(), moment.hit_volume(&lane))).collect()
}

/// Group once in ascending moment order for drag, spread and transform.
pub(super) fn selected_lanes(composer: &Composer) -> BTreeMap<usize, BTreeSet<SampleIdentity>> {
    let mut groups = BTreeMap::new();
    for key in composer.selected.items() {
        groups.entry(key.moment).or_insert_with(BTreeSet::new).insert(key.lane.clone());
    }
    groups
}

impl VolumeBar {
    pub(super) fn new(
        id: MomentId,
        moment: &Moment,
        scope: Option<&BTreeSet<SampleIdentity>>,
        active_lane: Option<&SampleIdentity>,
        hits: &Hitsounds,
        default_mode: bool,
        selected: &BTreeSet<SampleIdentity>,
    ) -> Option<Self> {
        if scope.is_some() || default_mode {
            // Default mode: every bar is scoped to the hits the stroke sets, so a kept hit outside it keeps its volume.
            let gains = stroke_gains(hits, id, scope, default_mode, selected);
            if gains.is_empty() {
                return None;
            }
            // The bar's height: the active lane (or its slot) if the stroke sets it, else the first scoped hit.
            let (primary_lane, shared) = active_lane
                .and_then(|active| gains.iter().find(|(lane, _)| lane == active || hits.lane_slot(lane).unwrap_or(lane) == active))
                .or_else(|| gains.first())
                .map(|(lane, gain)| (Some(lane.clone()), *gain))
                .unwrap_or_else(|| (None, moment.reference_volume()));
            Some(Self { moment: id, shared, gains, scoped_only: true, primary_lane, default_mode })
        } else {
            Some(Self {
                moment: id,
                shared: moment.volume(),
                gains: moment.hits().map(|lane| (lane.clone(), moment.hit_volume(lane))).collect(),
                scoped_only: false,
                primary_lane: None,
                default_mode,
            })
        }
    }

    pub(super) fn current_reference(&self, moment: &Moment) -> i32 {
        if !self.scoped_only {
            return moment.reference_volume();
        }
        self.primary_lane
            .as_ref()
            .filter(|lane| moment.has_hit(lane))
            .map(|lane| moment.hit_volume(lane))
            .or_else(|| self.gains.iter().find(|(lane, _)| moment.has_hit(lane)).map(|(lane, _)| moment.hit_volume(lane)))
            .unwrap_or(self.shared)
    }

    /// Moves the moment (or only its scoped lanes) to `volume` from where it stood when the stroke
    /// began, so a hit that stopped at 5 or 100 earlier in the stroke gets its difference back.
    fn move_to(&self, hits: &mut Hitsounds, volume: i32) {
        if !self.scoped_only {
            hits.set_volume(self.moment, self.shared);
            for (lane, gain) in &self.gains {
                hits.set_hit_volume(self.moment, lane, *gain);
            }
            hits.move_volume(self.moment, volume);
            return;
        }
        let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
        let delta = volume.clamp(floor, 100) - self.shared;
        let values: Vec<_> = self.gains.iter().map(|(lane, gain)| (lane.clone(), (gain + delta).clamp(floor, 100))).collect();
        set_gains(hits, self.moment, &values, self.default_mode);
    }
}

/// Sets each `(lane, volume)` of moment `id`. Default mode: through
/// `default_mode::set_default_volumes`, so the skin hits keep one volume and a kept hit not in
/// `values` keeps its own.
pub(super) fn set_gains(hits: &mut Hitsounds, id: MomentId, values: &[(SampleIdentity, i32)], default_mode: bool) {
    if default_mode {
        dawsu_editor_composer::default_mode::set_default_volumes(hits, id, values);
        return;
    }
    for (lane, volume) in values {
        hits.set_hit_volume(id, lane, *volume);
    }
    dawsu_editor_composer::collapse_uniform_moment_volume(hits, id);
}

pub(super) struct VolumeSpread {
    start_y: f64,
    mean: f64,
    bars: Vec<VolumeBar>,
}

impl VolumeSpread {
    fn new(
        composer: &Composer,
        targets: BTreeMap<usize, BTreeSet<SampleIdentity>>,
        start_y: f64,
        scope: Option<&BTreeSet<SampleIdentity>>,
        active_lane: Option<&SampleIdentity>,
    ) -> Option<Self> {
        let hits = composer.hitsounds();
        let bars: Vec<_> = targets
            .into_iter()
            .filter_map(|(index, lanes)| {
                let moment = hits.moments().get(index)?;
                VolumeBar::new(MomentId(index), moment, scope, active_lane, hits, composer.default_hitsound_mode, &lanes)
            })
            .collect();
        let gains = bars.iter().flat_map(|bar| bar.gains.iter().map(|(_, gain)| *gain));
        let count = gains.clone().count();
        if count == 0 {
            return None;
        }
        let mean = gains.map(f64::from).sum::<f64>() / count as f64;
        Some(Self { start_y, mean, bars })
    }

    fn matches(&self, composer: &Composer, scale: impl Fn(i32) -> i32) -> bool {
        self.bars.iter().all(|bar| {
            let current = &composer.hitsounds().moments()[bar.moment.0];
            (bar.scoped_only || current.volume() == scale(bar.shared)) && bar.gains.iter().all(|(lane, gain)| current.hit_volume(lane) == scale(*gain))
        })
    }

    fn apply(&self, composer: &mut Composer, y: f64) {
        let factor = (1.0 + (self.start_y - y) / 60.0).clamp(0.0, 4.0);
        // A spread never takes a sound under 5% (R15); one that was already quieter is not pushed lower.
        let scale = |gain: i32| {
            let floor = f64::from(gain.min(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR));
            (self.mean + (f64::from(gain) - self.mean) * factor).round_ties_even().clamp(floor, 100.0) as i32
        };
        if self.matches(composer, scale) {
            return;
        }
        let _ = composer.history.edit(true, |hits| {
            for bar in &self.bars {
                if !bar.scoped_only {
                    hits.set_volume(bar.moment, scale(bar.shared));
                }
                let values: Vec<_> = bar.gains.iter().map(|(lane, gain)| (lane.clone(), scale(*gain))).collect();
                set_gains(hits, bar.moment, &values, bar.default_mode);
            }
            Ok::<_, Infallible>(())
        });
    }
}

impl ControllerStroke {
    pub(super) fn start(
        composer: &mut Composer,
        input: PointerInput,
        zoom: f64,
        scope: Option<&BTreeSet<SampleIdentity>>,
        active_lane: Option<&SampleIdentity>,
        tool: ToolKind,
    ) -> Option<Self> {
        if input.button != PointerButton::Left {
            return None;
        }
        let point = point(input);
        let default_mode = composer.default_hitsound_mode;
        let hits = composer.hitsounds();
        let moments = hits.moments();
        let (label, mut stroke) = if input.mods.alt() || tool == ToolKind::Draw {
            let click_reach_ms = (10.0 / zoom.max(1e-4)).max(5.0);
            let anchor = moments
                .iter()
                .enumerate()
                .filter(|(_, moment)| scope.is_none() || moment_in_scope(hits, moment, scope))
                .map(|(id, moment)| (MomentId(id), moment.time().ms(), (moment.time().ms() - point.0).abs()))
                .filter(|(_, _, dist)| *dist <= click_reach_ms)
                .min_by(|(_, _, a), (_, _, b)| a.total_cmp(b))
                .map(|(id, t, _)| (id, t));
            ("Paint volumes", Self::Paint { last: point, originals: HashMap::new(), scope: scope.cloned(), active_lane: active_lane.cloned(), zoom, anchor })
        } else if let Some(nearest) = moments
            .iter()
            .enumerate()
            .filter(|(_, moment)| scope.is_none() || moment_in_scope(hits, moment, scope))
            .map(|(id, moment)| (id, (moment.time().ms() - point.0).abs() * zoom))
            .filter(|(_, distance)| *distance <= 10.0)
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(id, _)| id)
        {
            let mut targets = selected_lanes(composer);
            if !targets.contains_key(&nearest) {
                targets.clear();
                targets.insert(nearest, BTreeSet::new());
            }
            if input.mods.ctrl() && targets.len() > 1 {
                ("Spread volumes", Self::Spread(VolumeSpread::new(composer, targets, input.y, scope, active_lane)?))
            } else {
                let originals: Vec<_> = targets
                    .into_iter()
                    .filter_map(|(id, lanes)| {
                        let moment = moments.get(id)?;
                        let bar = VolumeBar::new(MomentId(id), moment, scope, active_lane, hits, default_mode, &lanes)?;
                        let reference = bar.current_reference(moment);
                        Some((bar, reference))
                    })
                    .collect();
                if originals.is_empty() {
                    return None;
                }
                ("Volume", Self::Drag { start: point.1, originals })
            }
        } else if !input.mods.ctrl() {
            // Direct volume segment-grab: clicking on or near the segment connecting two adjacent
            // visible bars grabs both endpoints together preserving their slope.
            const SEGMENT_HIT_TOLERANCE_VOL: f64 = 12.0;
            let visible: Vec<_> = moments.iter().enumerate().filter(|(_, moment)| moment_in_scope(hits, moment, scope)).collect();
            let pos = visible.partition_point(|(_, moment)| moment.time().ms() < point.0);
            let left = pos.checked_sub(1).and_then(|idx| visible.get(idx)).copied();
            let right = visible.get(pos).copied();
            let ((left_id, left_m), (right_id, right_m)) = (left?, right?);
            let left_t = left_m.time().ms();
            let right_t = right_m.time().ms();
            let span = right_t - left_t;
            if !span.is_finite() || span <= 0.0 {
                return None;
            }
            let left_bar = VolumeBar::new(MomentId(left_id), left_m, scope, active_lane, hits, default_mode, &BTreeSet::new())?;
            let right_bar = VolumeBar::new(MomentId(right_id), right_m, scope, active_lane, hits, default_mode, &BTreeSet::new())?;
            let left_v = left_bar.current_reference(left_m);
            let right_v = right_bar.current_reference(right_m);
            let frac = (point.0 - left_t) / span;
            let line_v = f64::from(left_v) + f64::from(right_v - left_v) * frac;
            if (f64::from(point.1) - line_v).abs() > SEGMENT_HIT_TOLERANCE_VOL {
                return None;
            }
            ("Volume", Self::Drag { start: point.1, originals: vec![(left_bar, left_v), (right_bar, right_v)] })
        } else {
            return None;
        };
        composer.history.begin(label);
        stroke.apply(composer, input);
        Some(stroke)
    }

    pub(super) fn finish(&mut self, composer: &mut Composer, input: PointerInput) {
        if let Self::Transform(stroke) = self {
            stroke.finish_history(composer);
            return;
        }
        self.apply(composer, input);
        let unchanged = match self {
            Self::Spread(spread) => spread.matches(composer, |gain| gain),
            Self::Paint { originals, .. } => {
                let moments = composer.hitsounds().moments();
                originals.is_empty()
                    || originals.values().all(|bar| {
                        let current = &moments[bar.moment.0];
                        (bar.scoped_only || current.volume() == bar.shared) && bar.gains.iter().all(|(lane, gain)| current.hit_volume(lane) == *gain)
                    })
            }
            Self::Drag { originals, .. } => {
                let moments = composer.hitsounds().moments();
                originals.iter().all(|(bar, _)| {
                    let current = &moments[bar.moment.0];
                    (bar.scoped_only || current.volume() == bar.shared) && bar.gains.iter().all(|(lane, gain)| current.hit_volume(lane) == *gain)
                })
            }
            Self::Transform(_) => false,
        };
        if unchanged {
            composer.history.cancel();
        } else {
            composer.history.commit();
        }
    }

    pub(super) fn apply(&mut self, composer: &mut Composer, input: PointerInput) {
        let current = point(input);
        let floor = dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR;
        let values: Vec<(&VolumeBar, i32)> = match self {
            Self::Transform(_) => return,
            Self::Spread(spread) => return spread.apply(composer, input.y),
            Self::Drag { start, originals } => originals
                .iter()
                .map(|(bar, reference)| {
                    let value = if originals.len() > 1 { (reference + current.1 - *start).clamp(floor, 100) } else { current.1 };
                    (bar, value)
                })
                .collect(),
            Self::Paint { last, originals, scope, active_lane, zoom, anchor } => {
                let from = last.0.min(current.0);
                let to = last.0.max(current.0);
                let click_reach_ms = (10.0 / (*zoom).max(1e-4)).max(5.0);
                let stem_ms = (3.5 / (*zoom).max(1e-4)).max(5.0);
                let default_mode = composer.default_hitsound_mode;
                let hits = composer.hitsounds();
                let moments: Vec<_> = hits
                    .moments()
                    .iter()
                    .enumerate()
                    .filter(|(_, moment)| scope.is_none() || moment_in_scope(hits, moment, scope.as_ref()))
                    .map(|(id, moment)| (moment.time().ms(), MomentId(id)))
                    .filter(|(time, _)| (from..=to).contains(time))
                    .collect();
                if let Some((anchor_id, anchor_t)) = *anchor
                    && ((current.0 - anchor_t).abs() > click_reach_ms || moments.iter().any(|(_, id)| *id != anchor_id))
                {
                    *anchor = None;
                }
                let mut values: Vec<(MomentId, i32)> = if let Some((anchor_id, _)) = *anchor {
                    vec![(anchor_id, current.1)]
                } else if (to - from) < 1e-6 {
                    moments.iter().map(|&(_, id)| (id, current.1)).collect()
                } else {
                    ramp(&moments, *last, current, RampShape::Linear)
                };
                if values.is_empty()
                    && let Some((_, id)) = hits
                        .moments()
                        .iter()
                        .enumerate()
                        .filter(|(_, moment)| scope.is_none() || moment_in_scope(hits, moment, scope.as_ref()))
                        .map(|(id, moment)| ((moment.time().ms() - current.0).abs(), MomentId(id)))
                        .filter(|(dist, _)| *dist <= stem_ms)
                        .min_by(|(a, _), (b, _)| a.total_cmp(b))
                {
                    values.push((id, current.1));
                }
                *last = current;
                for (id, _) in &values {
                    if !originals.contains_key(&id.0)
                        && let Some(bar) =
                            VolumeBar::new(*id, &hits.moments()[id.0], scope.as_ref(), active_lane.as_ref(), hits, default_mode, &BTreeSet::new())
                    {
                        originals.insert(id.0, bar);
                    }
                }
                let originals = &*originals;
                values.into_iter().filter_map(|(id, value)| originals.get(&id.0).map(|bar| (bar, value))).collect()
            }
        };
        let moments = composer.hitsounds().moments();
        if values.iter().any(|(bar, value)| bar.current_reference(&moments[bar.moment.0]) != *value) {
            let _ = composer.history.edit(true, |hits| {
                for (bar, value) in values {
                    bar.move_to(hits, value);
                }
                Ok::<_, Infallible>(())
            });
        }
    }
}

fn point(input: PointerInput) -> (f64, i32) {
    let floor = f64::from(dawsu_hitsounding::rules::SAVED_VOLUME_FLOOR);
    (input.time.ms(), input.row_value.unwrap_or(100.0).round().clamp(floor, 100.0) as i32)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/controller.rs"]
mod tests;
