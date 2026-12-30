//! Copied hits come along to another difficulty of the open song. They land there at the song times
//! they had, and only where they sound the same: no hit silently plays another sound.

use crate::mapset_overview::path_key;
use crate::presentation::paste_status;
use crate::{Application, Document, app_drum_vst::VST_DRUM_LANE_PREFIX, drum_vst::default_skin_midi_note, lane_name, safe_child};
use dawsu_audio::AudioClip;
use dawsu_editor_composer::PasteAt;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::Hitsounds;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Sounds at Copy or Cut, kept alongside the composer's clipboard. Not saved anywhere.
pub(crate) struct Carried {
    /// The difficulty they were copied in, also after several switches.
    origin: PathBuf,
    /// What each of their lanes played there.
    sounds: HashMap<SampleIdentity, Heard>,
}

/// What a lane plays in a difficulty.
#[derive(Clone)]
struct Heard {
    plays: SampleIdentity,
    /// `None` for a sound that could not be read, and for a blank file.
    clip: Option<Arc<AudioClip>>,
    unreadable: bool,
    /// The checksum of a file that no Save wrote into the mapset yet.
    unsaved: Option<String>,
    /// A drum instrument plays it. Other difficulties have their own.
    instrument: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Refusal {
    Missing,
    Unreadable,
    Different,
    Instrument,
}

impl Refusal {
    fn words(self) -> &'static str {
        match self {
            Self::Unreadable => "could not read",
            Self::Missing => "no saved file here for",
            Self::Different => "another sound here for",
            Self::Instrument => "a drum instrument plays",
        }
    }
}

impl Heard {
    /// Why hits that sounded like this may not go where the lane is `here`. In the difficulty they
    /// come from (`home`) a lane stays the same lane, unless its sound was never saved.
    fn refusal(&self, lane: &SampleIdentity, here: &Self, home: bool) -> Option<Refusal> {
        if !home && (self.instrument || here.instrument) {
            return Some(Refusal::Instrument);
        }
        if !home && (self.unreadable || here.unreadable) {
            return Some(Refusal::Unreadable);
        }
        let is_file = |plays: &SampleIdentity| matches!(plays, SampleIdentity::File(_));
        match (is_file(&self.plays), is_file(&here.plays)) {
            (true, false) => Some(Refusal::Missing),
            // The file was missing already, so the hit relied on what plays in its place.
            (false, false) if !home && is_file(lane) => Some(Refusal::Missing),
            (false, false) => None,
            _ if home && self.unsaved.is_none() => None,
            (false, true) => Some(Refusal::Different),
            (true, true) => (!self.sounds_like(here)).then_some(Refusal::Different),
        }
    }

    fn sounds_like(&self, here: &Self) -> bool {
        match (&self.clip, &here.clip) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || (a.channels, a.sample_rate) == (b.channels, b.sample_rate) && a.samples == b.samples,
            (None, None) => self.plays == here.plays && self.unsaved == here.unsaved,
            _ => false,
        }
    }
}

impl Application {
    /// Freeze the sound before Cut removes hits or Undo can take away a kit.
    pub(crate) fn copy_hits(&mut self, cut: bool) {
        let Some(doc) = self.doc_session.document.as_mut() else { return };
        if !doc.composer.copy() {
            return;
        }
        let copied = doc.composer.copied_hits().expect("successful copy");
        let doc = self.document().expect("open document");
        let hits = doc.composer.hitsounds();
        let struck: Vec<_> = copied.struck_lanes().collect();
        let mut sounds = HashMap::new();
        for lane in copied.lanes() {
            if !sounds.contains_key(lane) {
                let instrument = self.instrument_plays(hits, lane) || self.waits_for_instrument(lane, struck.contains(&lane));
                sounds.insert(lane.clone(), self.heard(doc, hits, lane, instrument));
            }
        }
        let doc = self.doc_session.document.as_mut().expect("open document");
        doc.carried = Some(Carried { origin: doc.path.clone(), sounds });
        if cut {
            doc.composer.remove_selected();
        }
    }

    /// Hands the clipboard of the open difficulty to `opened`, which takes its place. Call this once
    /// nothing can stop the open any more.
    /// `renamed` has the files osu! renamed, as (old, new).
    pub(super) fn carry_copied_hits(&self, opened: &mut Document, song: Option<&Path>, renamed: &[(PathBuf, PathBuf)]) {
        let Some(open) = self.document() else { return };
        let same = |a: Option<&Path>, b: Option<&Path>| a.zip(b).is_some_and(|(a, b)| same_path(a, b));
        let folder = open.path.parent();
        let open_song = folder.zip(open.file.general("AudioFilename")).and_then(|(folder, name)| safe_child(folder, &name).ok());
        if !same(folder, opened.path.parent()) || !same(open_song.as_deref(), song) {
            return;
        }
        let Some(Carried { origin, sounds }) = &open.carried else { return };
        let Some(copied) = open.composer.copied_hits() else { return };
        let origin = renamed.iter().find(|(old, _)| same_path(old, origin)).map_or(origin, |(_, new)| new).clone();
        opened.composer.set_copied_hits(copied);
        opened.carried = Some(Carried { origin, sounds: sounds.clone() });
    }

    /// Pastes the copied hits: at the playhead in the difficulty they were copied in, and at their
    /// own song times in another one.
    pub(crate) fn paste_hits(&mut self) {
        let playhead = PasteAt::Playhead(self.position_ms());
        let Some(document) = &self.doc_session.document else { return };
        let mut refused = BTreeMap::new();
        let mut missing_clips = Vec::new();
        let at = match &document.carried {
            None => playhead,
            Some(carried) => {
                let home = same_path(&carried.origin, &document.path);
                // A lane this difficulty does not have yet gets the sound that the paste would give it.
                let mut hits = document.composer.hitsounds().clone();
                for (lane, there) in &carried.sounds {
                    hits.ensure_virtual_lane(lane);
                    let instrument = self.instrument_plays(&hits, lane) || self.plugins.drum_vst_loading && self.waits_for_instrument(lane, false);
                    let here = self.heard(document, &hits, lane, instrument);
                    if let Some(why) = there.refusal(lane, &here, home) {
                        refused.insert(lane.clone(), why);
                    } else if let (None, Some(clip), SampleIdentity::Standard { .. }) = (&here.clip, &there.clip, &here.plays) {
                        missing_clips.push((here.plays, clip.clone()));
                    }
                }
                if home { playhead } else { PasteAt::SongTimes }
            }
        };
        let left_out = match document.composer.copied_hits() {
            Some(copied) if !refused.is_empty() => copied.lanes().filter(|lane| refused.contains_key(*lane)).count(),
            _ => 0,
        };
        // The default sound of a row that is new here is read already.
        for (plays, clip) in missing_clips {
            self.playback.samples.entry(plays).or_insert(clip);
        }
        let Some(document) = &mut self.doc_session.document else { return };
        let report = document.composer.paste_copied(at, |lane| !refused.contains_key(lane));
        if left_out > 0 {
            let pasted = paste_status(report).unwrap_or_else(|| "Pasted 0 hits".into());
            self.shell.status = format!("{pasted} · {left_out} left out: {}", reasons(&refused));
        } else if let Some(text) = paste_status(report) {
            self.shell.status = text;
        }
        if at == PasteAt::SongTimes && (left_out > 0 || report.skipped > 0) {
            self.shell.notices.push(crate::project_file::moved::Notice {
                title: "Some hits were skipped".into(),
                body: self.shell.status.clone(),
                stays: false,
            });
        }
    }

    fn heard(&self, document: &Document, hits: &Hitsounds, lane: &SampleIdentity, instrument: bool) -> Heard {
        let plays = hits.lane(lane).map_or_else(|| lane.clone(), |lane| lane.plays_as());
        let clip = self.playback.samples.get(&plays).cloned();
        let unsaved = match &plays {
            SampleIdentity::File(name) => document.pending.get(name).map(|file| file.sha256.clone()),
            SampleIdentity::Standard { .. } => None,
        };
        let unreadable = clip.is_none() && matches!(&plays, SampleIdentity::File(name) if document.unreadable_samples.contains(name));
        Heard { plays, clip, unreadable, unsaved, instrument }
    }

    fn instrument_plays(&self, hits: &Hitsounds, lane: &SampleIdentity) -> bool {
        self.plugins.drum_vst.as_ref().is_some_and(|instrument| {
            instrument.routed_note_for(lane).is_some() || hits.lane(lane).is_some_and(|lane| instrument.routed_note_for(&lane.plays_as()).is_some())
        })
    }

    /// Whether the drum instrument would play the lane if it was there: it still loads, or this
    /// computer lacks it.
    fn waits_for_instrument(&self, lane: &SampleIdentity, struck: bool) -> bool {
        matches!(lane, SampleIdentity::File(name) if name.starts_with(VST_DRUM_LANE_PREFIX))
            || self.plugins.drum_vst.is_none()
                && self.plugins.drum_vst_saved.as_ref().is_some_and(|saved| saved.enabled)
                && (struck || default_skin_midi_note(lane).is_some())
    }
}

/// Each reason with the sounds it is about.
fn reasons(refused: &BTreeMap<SampleIdentity, Refusal>) -> String {
    const NAMED: usize = 3;
    let mut by_reason: BTreeMap<Refusal, Vec<String>> = BTreeMap::new();
    for (lane, why) in refused {
        by_reason.entry(*why).or_default().push(lane_name(lane));
    }
    let parts: Vec<_> = by_reason
        .into_iter()
        .map(|(why, names)| {
            let more = names.len().saturating_sub(NAMED);
            let shown = names[..names.len() - more].join(", ");
            if more == 0 { format!("{} {shown}", why.words()) } else { format!("{} {shown} and {more} more", why.words()) }
        })
        .collect();
    parts.join(" · ")
}

fn same_path(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}
