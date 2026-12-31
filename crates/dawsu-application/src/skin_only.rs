//! Which file a lane plays (`sample_path`), and Playback › Skin sounds only: hear the map as
//! players with osu!'s "Ignore beatmap hitsounds" do. Every hit keeps its sampleset, addition and
//! volume, but custom indices and custom filenames are ignored, so each sound plays the skin's
//! sound for its set and addition.
//!
//! Only the playback clip lookup reads the flag. Save, Export, bounce and checks never do, and
//! the skin clips it decodes live here, apart from the document's own clips.

use crate::{Application, default_sounds, find_case_insensitive, lane_name, pending, safe_child};
use dawsu_audio::AudioClip;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SliderSound, Sound};
use dawsu_hitsounding::{Hitsounds, Lane, LaneSource};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The session flag and the skin's sounds decoded when it turned on (one per sampleset and
/// sound; a sound that could not be read is left out).
#[derive(Default)]
pub(crate) struct SkinOnly {
    on: bool,
    clips: HashMap<SampleIdentity, Arc<AudioClip>>,
}

/// Every skin sound: each sampleset's hitnormal, additions and slider sounds at index 0.
fn skin_sounds() -> impl Iterator<Item = SampleIdentity> {
    let sounds = [
        Sound::Hit(Hitsound::Normal),
        Sound::Hit(Hitsound::Whistle),
        Sound::Hit(Hitsound::Finish),
        Sound::Hit(Hitsound::Clap),
        Sound::Slider(SliderSound::Slide),
        Sound::Slider(SliderSound::Whistle),
        Sound::Slider(SliderSound::Tick),
    ];
    [SampleSet::Normal, SampleSet::Soft, SampleSet::Drum]
        .into_iter()
        .flat_map(move |set| sounds.into_iter().map(move |sound| SampleIdentity::Standard { set, sound, index: CustomIndex::new(0) }))
}

/// What a lane plays when beatmap samples are ignored: the skin's sound for its set and
/// addition at index 0, or the normal hitnormal for a custom filename. This is `Lane::plays_as`
/// of the same lane taken from the skin, so it follows the pinned lazer rule in
/// `dawsu_hitsounding::rules` (beatmap files only from index 1, the skin otherwise).
pub(crate) fn skin_identity(lane: &Lane) -> SampleIdentity {
    Lane { identity: lane.identity.clone(), source: LaneSource::Skin }.plays_as()
}

/// The skin sound a played sample turns into while the flag is on, or `None` when it already
/// is a skin sound. A mapset file shared by several lanes takes the first sampleset lane's sound.
fn skin_for(hits: &Hitsounds, played: &SampleIdentity) -> Option<SampleIdentity> {
    let SampleIdentity::File(name) = played else {
        return None;
    };
    let mut lanes = hits.lanes().iter().filter(|lane| matches!(&lane.source, LaneSource::File(file) if file == name));
    let first = lanes.next()?;
    let lane = std::iter::once(first).chain(lanes).find(|lane| matches!(lane.identity, SampleIdentity::Standard { .. })).unwrap_or(first);
    Some(skin_identity(lane))
}

/// The file a lane plays: a pending file's kept copy, the mapset's file, or the skin's sound
/// (the default sounds folder's file, else the one dawsu! ships).
pub(crate) fn sample_path(lane: &Lane, folder: &Path, pending: &pending::Pending, defaults: &Path, defaults_list: &[String]) -> Result<PathBuf, String> {
    match &lane.source {
        LaneSource::File(name) => match pending.get(name) {
            Some(file) => Ok(file.path.clone()),
            None => safe_child(folder, name),
        },
        LaneSource::Skin => {
            let name = lane_name(&lane.plays_as());
            ["wav", "ogg", "mp3"]
                .iter()
                .find_map(|ext| find_case_insensitive(defaults_list, &format!("{name}.{ext}")).and_then(|n| safe_child(defaults, n).ok()))
                // The chosen default sounds folder lacks it: osu!'s own sound, shipped with dawsu!.
                .or_else(|| default_sounds::path(&format!("{name}.wav")))
                .ok_or_else(|| format!("Sample unavailable: {}", lane_name(&lane.identity)))
        }
    }
}

impl Application {
    pub fn skin_sounds_only(&self) -> bool {
        self.playback.skin_only.on
    }

    /// Switches Skin sounds only and reschedules playback. Nothing is written to disk. Turning
    /// it on reads the skin's sounds (at most 21 short files) from the default sounds folder.
    pub fn set_skin_sounds_only(&mut self, on: bool) {
        if self.playback.skin_only.on == on {
            return;
        }
        self.playback.skin_only.on = on;
        self.playback.skin_only.clips.clear();
        if on {
            let defaults = &self.shell.preferences.default_samples;
            let defaults_list = if defaults.is_dir() { pending::sample_folder(defaults) } else { Vec::new() };
            for skin in skin_sounds() {
                let lane = Lane { identity: skin.clone(), source: LaneSource::Skin };
                // A skin lane never reads the mapset folder or the pending files.
                let clip = sample_path(&lane, Path::new(""), &pending::Pending::default(), defaults, &defaults_list)
                    .ok()
                    .and_then(|path| dawsu_audio::decode(&path).ok());
                if let Some(clip) = clip {
                    self.playback.skin_only.clips.insert(skin, clip);
                }
            }
        }
        self.sync_audio();
        self.bump_view_revision();
    }

    /// The clip any listening uses for the played sample `played` of `hits`, whose own clips are
    /// `clips`: honors playback-only Map Preview skin audio for default/skin sounds (and for every
    /// sound while Skin sounds only is on). Save, Export, bounce, checks and sound grouping never
    /// call it.
    pub(crate) fn listen_clip<'a>(
        &'a self,
        hits: &Hitsounds,
        clips: &'a HashMap<SampleIdentity, Arc<AudioClip>>,
        played: &SampleIdentity,
    ) -> Option<&'a Arc<AudioClip>> {
        if !self.playback.skin_only.on {
            if matches!(played, SampleIdentity::Standard { .. })
                && let Some(override_clip) = self.playback.preview_skin_audio.get(played)
            {
                return override_clip;
            }
            return clips.get(played);
        }
        // A skin sound with no clip of its own (a lane shown after the map was read, such as a
        // drum row's osu! target) plays the flag's clip for it.
        let skin = skin_for(hits, played).unwrap_or_else(|| played.clone());
        if let Some(override_clip) = self.playback.preview_skin_audio.get(&skin) {
            return override_clip;
        }
        clips.get(&skin).or_else(|| self.playback.skin_only.clips.get(&skin))
    }

    /// Whether hits on lanes routed to the drum VST3 play on it: not while Skin sounds only is
    /// on, which plays every hit as the skin's sound for its osu! hitsound (a drum row's target).
    pub(crate) fn drum_vst_plays_routed_hits(&self) -> bool {
        !self.playback.skin_only.on
    }

    /// The clip main playback uses (the clip lookup `build_cues` gets in app_playback.rs).
    pub(crate) fn playback_clip(&self, hits: &Hitsounds, played: &SampleIdentity) -> Option<Arc<AudioClip>> {
        if let Some(clip) = self.sample_editor_live_lane_clip(hits, played) {
            return Some(clip.clone());
        }
        self.listen_clip(hits, &self.playback.samples, played).cloned()
    }

    /// The clip a lane's audition and the media preview play: routes through `listen_clip` so both
    /// playback-only Map Preview skin audio and Skin sounds only match timeline playback, while
    /// leaving `clip_for_lane` (Save/Export/Sound Grouping) completely untouched.
    pub(crate) fn listen_clip_for_lane(&self, lane: &SampleIdentity) -> Option<&Arc<AudioClip>> {
        let hits = self.document()?.composer.hitsounds();
        let played = hits.lane(lane)?.plays_as();
        if let Some(clip) = self.sample_editor_live_lane_clip(hits, &played) {
            return Some(clip);
        }
        self.listen_clip(hits, &self.playback.samples, &played)
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-application/unit/skin_only.rs"]
mod tests;
