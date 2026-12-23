use super::*;
use crate::compile::{ProblemKind, SaveProblem};
use crate::rules::ClientRules;

impl Hitsounds {
    /// Gives slider bodies the volume `drawn` asks for where `problems` holds their head back for a
    /// sample mix: compile then writes neither, since only the mix has the head's index and volume.
    /// `self` is read back from what compile wrote. The heads keep the volume of their mix.
    pub fn set_body_volumes_beside_mixes(&mut self, drawn: &Hitsounds, problems: &[SaveProblem]) {
        for problem in problems.iter().filter(|p| matches!(p.kind, ProblemKind::NeedsSampleMix(_))) {
            let Place::SliderNode { object, node: 0 } = problem.place else { continue };
            let Some(volume) = drawn.bodies.iter().find(|b| b.object == object && b.volume_changed()).map(|b| b.volume) else { continue };
            if let Some(body) = self.bodies.iter_mut().find(|b| b.object == object) {
                body.volume = volume;
                body.own_line = true;
            }
            if let Some(head) = self.moments.iter().position(|m| m.place == problem.place) {
                self.count_as_changed(MomentId(head));
            }
        }
    }

    /// Lets the body of the slider that starts at `start` have a green line of its own. False when
    /// it may already.
    pub(crate) fn separate_body(&mut self, start: Place) -> bool {
        let Place::SliderNode { object, node: 0 } = start else { return false };
        self.bodies.iter_mut().find(|body| body.object == object).is_some_and(|body| !std::mem::replace(&mut body.own_line, true))
    }

    /// Makes a moment count as changed, also when the file plays its hits already. A slider head
    /// then has its own volume for compile and for the check after it, not the volume of its body.
    pub fn count_as_changed(&mut self, id: MomentId) {
        self.moments[id.0].baseline = None;
    }
}

impl SliderBody {
    pub(crate) fn set_tick_bank(&mut self, set: SampleSet) {
        self.tick = with_set(&self.tick, set);
        for (lane, _) in &mut self.tick_samples {
            *lane = with_set(lane, set);
        }
    }

    pub fn playable_lanes(&self) -> impl Iterator<Item = SampleIdentity> + '_ {
        std::iter::once(self.slide.clone()).chain(self.whistle.then(|| self.whistle_lane())).chain(self.tick_events().map(|(_, lane, _)| lane.clone()))
    }

    pub fn tick_events(&self) -> impl Iterator<Item = (SongTime, &SampleIdentity, i32)> {
        self.ticks.iter().copied().zip(&self.tick_samples).map(|(time, (lane, owner))| {
            let volume = match *owner {
                // Rendered ticks restore at least 5%, even on a quieter unedited body.
                TickOwner::Body(_) if self.volume_changed() => self.volume,
                TickOwner::Body(volume) | TickOwner::Repeat { volume, .. } | TickOwner::Timing(volume) => volume,
            };
            (time, lane, volume)
        })
    }

    /// The slide in the parts `client` plays it in: each with its start and its lane.
    pub(crate) fn slide_parts(&self, client: ClientRules) -> impl Iterator<Item = (SongTime, SampleIdentity)> + '_ {
        let numbers = if client == ClientRules::Stable { self.slide_numbers.as_slice() } else { &[] };
        let numbered = |&(at, index): &(SongTime, CustomIndex)| match &self.slide {
            SampleIdentity::Standard { set, sound, .. } => Some((at, SampleIdentity::Standard { set: *set, sound: *sound, index })),
            SampleIdentity::File(_) => None,
        };
        std::iter::once((self.start, self.slide.clone())).chain(numbers.iter().filter_map(numbered))
    }

    pub fn object(&self) -> ObjectId {
        self.object
    }
    pub fn start(&self) -> SongTime {
        self.start
    }
    pub fn end(&self) -> SongTime {
        self.end
    }
    pub fn volume(&self) -> i32 {
        self.volume
    }
    pub fn slide(&self) -> &SampleIdentity {
        &self.slide
    }
    /// The slider whistle's lane: lazer plays the slider whistle from the slider's addition bank,
    /// which may differ from the slide's set.
    pub fn whistle_lane(&self) -> SampleIdentity {
        self.whistle_lane.clone()
    }
    /// The chosen whistle sample set. Auto is inherited from the slide's set.
    pub fn whistle_set(&self) -> Option<SampleSet> {
        self.whistle_set.or_else(|| {
            // The older slide-only edit preserves what the whistle plays. Expose the explicit
            // set that compile will write if keeping that sound breaks the inheritance.
            let effective = set_of(&self.whistle_lane);
            (self.set() != effective).then_some(effective).flatten()
        })
    }

    /// The body's sample set: the set of its slide and ticks.
    pub fn set(&self) -> Option<SampleSet> {
        set_of(&self.slide)
    }
    pub fn whistle(&self) -> bool {
        self.whistle
    }
    pub fn ticks(&self) -> &[SongTime] {
        &self.ticks
    }
    pub fn tick(&self) -> &SampleIdentity {
        &self.tick
    }
    pub fn is_changed(&self) -> bool {
        (self.set(), self.volume, self.whistle) != self.decompiled || self.whistle_set_changed()
    }
    pub(crate) fn whistle_changed(&self) -> bool {
        self.whistle != self.decompiled.2
    }
    pub(crate) fn whistle_set_changed(&self) -> bool {
        self.whistle_set != self.decompiled_whistle.0 || self.whistle_lane != self.decompiled_whistle.1
    }
    pub(crate) fn set_changed(&self) -> bool {
        self.set() != self.decompiled.0
    }
    pub(crate) fn volume_changed(&self) -> bool {
        self.volume != self.decompiled.1
    }

    /// The body's editable sound now.
    pub fn state(&self) -> BodyState {
        BodyState { set: self.set(), volume: self.volume, whistle: self.whistle, whistle_set: self.whistle_set, whistle_lane: self.whistle_lane.clone() }
    }

    /// The body's sound as decompile found it.
    pub fn decompiled_state(&self) -> BodyState {
        let (set, volume, whistle) = self.decompiled;
        BodyState { set, volume, whistle, whistle_set: self.decompiled_whistle.0, whistle_lane: self.decompiled_whistle.1.clone() }
    }
}
