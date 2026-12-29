//! The Silent hitnormals switch beside Save: one setting for Save, Export and Copy hitsounds. osu!
//! always plays a hitnormal, also on a hit drawn without one. On, that hitnormal is a blank file, so
//! only the drawn sounds are heard. Off, the skin's hitnormal plays under them. When the mapper picks
//! drums (`silent_rows`), only the hits that play one of those have a blank.

use crate::pending::{Pending, listing};
use crate::{AdditionOnlyNormal, Application, ExportOptions, safe_child, sample_checks::is_blank_wav};
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_hitsounding::hs::hs_groups;
use dawsu_hitsounding::index_packing::only_additions;
use dawsu_hitsounding::{Decompiled, Hitsounds, LaneSource, Moment, MomentId, Place, decompile, rules};
use dawsu_osu_format::OsuFile;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

/// Whether `lane` plays the mapper's own numbered file.
pub(crate) fn own_file(hits: &Hitsounds, lane: &SampleIdentity) -> bool {
    matches!(lane, SampleIdentity::Standard { index, .. } if index.get() > 0)
        && matches!(hits.lane(lane).map(|lane| &lane.source), Some(LaneSource::File(name)) if rules::read_sample_file_name(name).as_ref() == Some(lane))
}

/// Which hits drawn without a hitnormal get a silent one. A drawn hitnormal is always heard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SilentHitnormals {
    /// The switch is off.
    Off,
    /// Every one with a file of the mapper's own.
    #[default]
    All,
    /// The ones that play one of these sounds, which can be osu!'s own. The others are as with `Off`.
    Selected(BTreeSet<SampleIdentity>),
}

impl SilentHitnormals {
    /// What Copy and Export were asked for.
    pub(crate) fn asked(policy: AdditionOnlyNormal, lanes: Option<&BTreeSet<SampleIdentity>>) -> Self {
        match (lanes, policy) {
            (Some(lanes), _) => Self::Selected(lanes.clone()),
            (None, AdditionOnlyNormal::Silent) => Self::All,
            (None, _) => Self::Off,
        }
    }

    /// Whether a hit with these sounds of `hits` gets a silent hitnormal.
    pub(crate) fn silences<'a>(&self, hits: &Hitsounds, sounds: impl Iterator<Item = &'a SampleIdentity>) -> bool {
        let sounds: Vec<&SampleIdentity> = sounds.collect();
        only_additions(sounds.iter().copied())
            && match self {
                Self::Off => false,
                Self::All => sounds.iter().any(|lane| own_file(hits, lane)),
                Self::Selected(lanes) => sounds.iter().any(|lane| lanes.contains(*lane)),
            }
    }

    /// How many of the hits that Save writes get one. Loose hits that Hitsounds mode puts on one
    /// circle count as one.
    pub(crate) fn count(&self, hits: &Hitsounds, file: &OsuFile, hs: bool) -> usize {
        if *self == Self::Off {
            return 0;
        }
        let placed = hits.moments().iter().filter(|moment| moment.place() != Place::NoObject && self.silences(hits, moment.hits())).count();
        let groups = if hs { hs_groups(file, hits) } else { Default::default() };
        let circles = groups.values().filter(|members| self.silences(hits, members.iter().flat_map(|id| hits.moment(*id).hits()))).count();
        placed + circles
    }

    /// What plays under the hits that get none. The switch goes before `chosen`, the choice kept with
    /// the map.
    pub(crate) fn policy(&self, chosen: AdditionOnlyNormal) -> AdditionOnlyNormal {
        match (self, chosen) {
            (Self::All, _) => AdditionOnlyNormal::Silent,
            (_, AdditionOnlyNormal::Silent) => AdditionOnlyNormal::Difficulty,
            (_, chosen) => chosen,
        }
    }

    pub(crate) fn lanes(&self) -> Option<BTreeSet<SampleIdentity>> {
        match self {
            Self::Selected(lanes) => Some(lanes.clone()),
            _ => None,
        }
    }

    pub(crate) fn export(&self, mut options: ExportOptions) -> ExportOptions {
        options.addition_only_normal = self.policy(options.addition_only_normal);
        options.copy.silent_lanes = self.lanes();
        options
    }

    /// Whether an Export with `options` is one that this still asks for.
    pub(crate) fn is_in(&self, options: &ExportOptions) -> bool {
        self.policy(options.addition_only_normal) == options.addition_only_normal && self.lanes() == options.copy.silent_lanes
    }
}

/// `hits` with a mark on every hit that `file` plays the other way, so Save writes it again, or
/// `None` when there is none. Only a hit an earlier session saved needs the mark: Save writes the
/// others in every case.
pub(crate) fn follow(
    hits: &Hitsounds,
    file: &OsuFile,
    root: &Path,
    pending: &Pending,
    silent: &SilentHitnormals,
    cancel: &dyn Fn() -> bool,
) -> Result<Option<Hitsounds>, String> {
    // A hit that is heard now can have a blank from when it was not, so every hit that is drawn
    // without a hitnormal is looked at.
    let decided = |moment: &Moment| moment.place() != Place::NoObject && !moment.is_changed() && only_additions(moment.hits());
    if !hits.moments().iter().any(decided) {
        return Ok(None);
    }
    let Decompiled::Done(on_disk) = decompile(file, &listing(root, pending)?, cancel, &mut |_, _| {}) else { return Err("Save cancelled".into()) };
    let at: HashMap<Place, &Moment> = on_disk.moments().iter().map(|moment| (moment.place(), moment)).collect();
    let mut blank = HashMap::new();
    let mut heard = |lane: &SampleIdentity| {
        !*blank.entry(lane.clone()).or_insert_with(|| {
            let Some(LaneSource::File(name)) = on_disk.lane(lane).map(|lane| &lane.source) else { return false };
            let path = pending.get(name).map(|file| Ok(file.path.clone())).unwrap_or_else(|| safe_child(root, name));
            path.is_ok_and(|path| std::fs::read(path).is_ok_and(|bytes| is_blank_wav(&bytes)))
        })
    };
    let mut marked = None;
    for (index, moment) in hits.moments().iter().enumerate().filter(|(_, moment)| decided(moment)) {
        let Some(saved) = at.get(&moment.place()) else { continue };
        let hitnormal = saved.hits().find(|lane| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. }));
        if hitnormal.is_some_and(&mut heard) == silent.silences(hits, moment.hits()) {
            marked.get_or_insert_with(|| hits.clone()).compare_with(MomentId(index), saved);
        }
    }
    Ok(marked)
}

/// Whether the open difficulty has hits that a flipped switch writes another way, at one view
/// revision, history version and Hitsounds mode, and with this choice while the switch is on.
pub(crate) type Decides = ((u64, u64, bool), SilentHitnormals, bool);

/// The words the Save message has for these hits.
pub(crate) fn saved_text(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 hit plays alone, with a silent hitnormal.".into()),
        n => Some(format!("{n} hits play alone, with a silent hitnormal.")),
    }
}

impl Application {
    /// The switch and the drums picked for it.
    pub fn silent_hitnormals(&self) -> SilentHitnormals {
        if !self.shell.preferences.silent_hitnormals {
            return SilentHitnormals::Off;
        }
        self.silent_drum_lanes().map_or(SilentHitnormals::All, SilentHitnormals::Selected)
    }

    pub fn set_silent_hitnormals(&mut self, on: bool) {
        if self.shell.preferences.silent_hitnormals != on {
            self.shell.preferences.silent_hitnormals = on;
            self.save_preferences();
        }
    }

    /// The switch was flipped since the open difficulty was opened or saved, and it has hits that
    /// the next Save writes another way. Other picked drums are `silent_rows_unsaved`. The window
    /// asks many times per frame, so the hits are looked through once for each change.
    pub(crate) fn silent_switch_unsaved(&self) -> bool {
        let Some(document) = self.doc_session.document.as_ref() else { return false };
        let on = match (&document.silent_hitnormals, self.silent_hitnormals()) {
            (SilentHitnormals::Off, SilentHitnormals::Off) => return false,
            (SilentHitnormals::Off, now) => now,
            (before, SilentHitnormals::Off) => before.clone(),
            _ => return false,
        };
        let now = (self.editor_view.view_revision, document.composer.history.version(), document.hs_mode);
        let known = self.doc_session.silent_switch_decides.take().filter(|(at, choice, _)| *at == now && *choice == on);
        let known = known.unwrap_or_else(|| {
            let decides = on.count(document.composer.hitsounds(), &document.compile_base, document.hs_mode) > 0;
            (now, on, decides)
        });
        let decides = known.2;
        self.doc_session.silent_switch_decides.set(Some(known));
        decides
    }
}
