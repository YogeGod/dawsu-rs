//! The Silent hitnormals switch beside Save (owner, 2026-12-22): one setting for Save, Export and
//! Copy hitsounds. osu! always plays a hitnormal, also on a hit the mapper drew without one. With
//! the switch on that hitnormal is a blank file, so only the drawn sounds are heard. Off, the
//! skin's hitnormal plays under them.

use crate::pending::{Pending, listing};
use crate::{AdditionOnlyNormal, Application, safe_child, sample_checks::is_blank_wav};
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_hitsounding::{Decompiled, Hitsounds, LaneSource, Moment, MomentId, Place, decompile, rules};
use dawsu_osu_format::OsuFile;
use std::collections::HashMap;
use std::path::Path;

/// Whether `lane` plays the mapper's own numbered file.
pub(crate) fn own_file(hits: &Hitsounds, lane: &SampleIdentity) -> bool {
    matches!(lane, SampleIdentity::Standard { index, .. } if index.get() > 0)
        && matches!(hits.lane(lane).map(|lane| &lane.source), Some(LaneSource::File(name)) if rules::read_sample_file_name(name).as_ref() == Some(lane))
}

/// Whether the switch decides on this hit: additions without a hitnormal, one of them an own file.
pub(crate) fn plays_alone(hits: &Hitsounds, moment: &Moment) -> bool {
    let addition = |lane: &SampleIdentity| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(role), .. } if *role != Hitsound::Normal);
    moment.hits().all(addition) && moment.hits().any(|lane| own_file(hits, lane))
}

/// How many hits the switch decides on, of those Save writes.
pub(crate) fn count(hits: &Hitsounds, hs: bool) -> usize {
    hits.moments().iter().filter(|moment| (hs || moment.place() != Place::NoObject) && plays_alone(hits, moment)).count()
}

/// `hits` with a mark on every hit that `file` plays the other way, so Save writes it again, or
/// `None` when there is none. Only a hit an earlier session saved needs the mark: Save writes the
/// others in every case.
pub(crate) fn follow(
    hits: &Hitsounds,
    file: &OsuFile,
    root: &Path,
    pending: &Pending,
    silent: bool,
    cancel: &dyn Fn() -> bool,
) -> Result<Option<Hitsounds>, String> {
    let decided = |moment: &Moment| moment.place() != Place::NoObject && !moment.is_changed() && plays_alone(hits, moment);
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
        if hitnormal.is_some_and(&mut heard) == silent {
            marked.get_or_insert_with(|| hits.clone()).compare_with(MomentId(index), saved);
        }
    }
    Ok(marked)
}

/// Whether the open difficulty has hits the switch decides on, at one view revision, history version
/// and Hitsounds mode.
pub(crate) type Decides = ((u64, u64, bool), bool);

/// The words the Save message has for these hits.
pub(crate) fn saved_text(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 hit plays alone, with a silent hitnormal.".into()),
        n => Some(format!("{n} hits play alone, with a silent hitnormal.")),
    }
}

impl Application {
    pub fn set_silent_hitnormals(&mut self, on: bool) {
        if self.shell.preferences.silent_hitnormals != on {
            self.shell.preferences.silent_hitnormals = on;
            self.save_preferences();
        }
    }

    /// The switch was flipped since the open difficulty was opened or saved, and it has hits that
    /// the next Save writes another way. The window asks many times per frame, so the hits are
    /// looked through once for each change.
    pub(crate) fn silent_switch_unsaved(&self) -> bool {
        let Some(document) = self.doc_session.document.as_ref() else { return false };
        if document.silent_hitnormals == self.shell.preferences.silent_hitnormals {
            return false;
        }
        let now = (self.editor_view.view_revision, document.composer.history.version(), document.hs_mode);
        match self.doc_session.silent_switch_decides.get() {
            Some((at, decides)) if at == now => decides,
            _ => {
                let decides = count(document.composer.hitsounds(), document.hs_mode) > 0;
                self.doc_session.silent_switch_decides.set(Some((now, decides)));
                decides
            }
        }
    }

    /// What Export and Copy hitsounds put under a hit without a hitnormal: the switch goes before
    /// `chosen`, the choice kept with the map.
    pub(crate) fn addition_only_normal(&self, chosen: AdditionOnlyNormal) -> AdditionOnlyNormal {
        match (self.shell.preferences.silent_hitnormals, chosen) {
            (true, _) => AdditionOnlyNormal::Silent,
            (false, AdditionOnlyNormal::Silent) => AdditionOnlyNormal::Difficulty,
            (false, chosen) => chosen,
        }
    }
}
