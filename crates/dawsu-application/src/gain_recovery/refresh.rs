//! A hit that an earlier session saved as a mix keeps that mix for as long as nobody edits the hit.
//! Its sounds can change without an edit: a drum row gets a new sound in its own osu! file. The mix
//! is then out of date, and Save has to make it again.

use super::{Assets, AuthoredMoment, Recovery, Voice};
use crate::pending::{Pending, listing};
use crate::project::{lane_identity, lane_key};
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::{Decompiled, Hitsounds, Moment, MomentId, Place, decompile};
use dawsu_osu_format::OsuFile;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

/// The open difficulty: its hits, and the file as it was opened, which every Save starts from.
pub(crate) struct Opened<'a> {
    pub(crate) hits: &'a Hitsounds,
    pub(crate) file: &'a OsuFile,
    pub(crate) root: &'a Path,
    pub(crate) pending: &'a Pending,
    pub(crate) defaults: &'a Path,
}

impl AuthoredMoment {
    fn is_mixed(&self) -> bool {
        !self.sources.is_empty() && self.sources != self.output
    }

    /// Whether osu! plays this sound of the hit from its own file. A new sound in that file is heard
    /// at once.
    fn plays_itself(&self, source: &Voice) -> bool {
        self.output.iter().any(|played| (&played.lane, played.volume, &played.digest) == (&source.lane, source.volume, &source.digest))
    }

    /// Whether `moment` is this hit, as the mapper drew it.
    fn is(&self, moment: &Moment) -> bool {
        let node = match moment.place() {
            Place::NoObject => return false,
            Place::SliderNode { node, .. } => Some(node),
            Place::Circle(_) | Place::SpinnerEnd(_) => None,
        };
        let drawn = |voice: &Voice| lane_identity(&voice.lane).is_some_and(|lane| moment.has_hit(&lane) && moment.hit_volume(&lane) == voice.volume);
        node == self.node && moment.hits().count() == self.sources.len() && self.sources.iter().all(drawn)
    }
}

impl Recovery {
    /// Whether a saved mix has the sound of the file with this name (lower case, no extension).
    pub(crate) fn mixes_from(&self, stem: &str) -> bool {
        let named = |voice: &&Voice| voice.lane.to_lowercase().contains(&format!("|{stem}."));
        self.current.iter().chain(&self.pending).flat_map(|revision| &revision.moments).any(|moment| {
            let layers = moment.source_moments.iter().flat_map(|group| &group.voices);
            layers.chain(&moment.sources).filter(named).any(|voice| !moment.plays_itself(voice))
        })
    }

    /// The hits nobody edited that the difficulty `saved` plays through a mix. They are found by
    /// their time: `saved` can have circles that the opened file, which `hits` belong to, does not.
    pub(super) fn mixed_hits<'r>(&'r self, saved: &[u8], hits: &Hitsounds) -> Vec<(&'r AuthoredMoment, MomentId)> {
        let Some(revision) = self.for_digest(&sha256_hex(saved)) else { return Vec::new() };
        let mut at = HashMap::<u64, Vec<MomentId>>::new();
        for (index, moment) in hits.moments().iter().enumerate().filter(|(_, moment)| !moment.is_changed()) {
            at.entry(moment.time().ms().to_bits()).or_default().push(MomentId(index));
        }
        let mixed = revision.moments.iter().filter(|moment| moment.is_mixed());
        mixed
            .flat_map(|moment| {
                let there = at.get(&moment.authored_time_bits.unwrap_or(moment.time_bits)).into_iter().flatten();
                there.filter(|&&id| moment.is(hits.moment(id))).map(move |&id| (moment, id)).collect::<Vec<_>>()
            })
            .collect()
    }

    /// The hits with a mark on each one whose mix is out of date, so Save makes that mix again, or
    /// `None` when all are good. That is a mix with a sound that has other audio now, and one that an
    /// earlier Save of this session made again: the opened file still plays the one before.
    pub(crate) fn refresh_mixes(&self, saved: &[u8], opened: &Opened<'_>, cancel: &dyn Fn() -> bool) -> Result<Option<Hitsounds>, String> {
        let &Opened { hits, file, root, pending, defaults } = opened;
        let mixed = self.mixed_hits(saved, hits);
        if mixed.is_empty() {
            return Ok(None);
        }
        let Decompiled::Done(as_opened) = decompile(file, &listing(root, pending)?, cancel, &mut |_, _| {}) else { return Err("Save cancelled".into()) };
        let at: HashMap<Place, &Moment> = as_opened.moments().iter().map(|moment| (moment.place(), moment)).collect();
        let mut assets = Assets::new(root, pending, defaults, &[]);
        let mut marked = None;
        for (record, id) in mixed {
            if cancel() {
                return Err("Save cancelled".into());
            }
            let Some(plays) = at.get(&hits.moment(id).place()) else { continue };
            let recorded: BTreeSet<_> = record.output.iter().map(|voice| voice.lane.clone()).collect();
            let mut outdated = plays.hits().map(lane_key).collect::<BTreeSet<_>>() != recorded;
            for source in record.sources.iter().filter(|source| !record.plays_itself(source)) {
                if outdated {
                    break;
                }
                let lane = lane_identity(&source.lane).ok_or("Invalid stored sample identity")?;
                let now = assets.voice(hits, &lane, source.volume)?;
                // A default sound can differ on another computer. Its mix stays as it was made.
                outdated = now.digest != source.digest && !(now.skin && source.is_default());
            }
            if outdated {
                marked.get_or_insert_with(|| hits.clone()).compare_with(id, plays);
            }
        }
        Ok(marked)
    }
}
