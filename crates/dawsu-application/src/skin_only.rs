//! Which file a lane plays (`sample_path`, moved here from lib.rs to keep it under its LOC
//! ceiling), and Playback › Skin sounds only (IDEA-7): hear the map as players with osu!'s "Ignore beatmap
//! hitsounds" do. Every hit keeps its sampleset, addition and volume, but custom indices and
//! custom filenames are ignored, so each sound plays the skin's sound for its set and addition.
//!
//! Only the playback clip lookup reads the flag. Save, Export, bounce and checks never do, and
//! the skin clips it decodes live here, apart from the document's own clips.

use crate::{Application, default_sounds, find_case_insensitive, lane_name, pending, safe_child};
use dawsu_audio::AudioClip;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Hitsounds, Lane, LaneSource};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The session flag and the skin clips decoded for it (a clip that could not be read is `None`,
/// so it is not tried again until the flag is switched).
#[derive(Default)]
pub(crate) struct SkinOnly {
    on: bool,
    clips: Mutex<HashMap<SampleIdentity, Option<Arc<AudioClip>>>>,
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
    let lane = std::iter::once(first)
        .chain(lanes)
        .find(|lane| matches!(lane.identity, SampleIdentity::Standard { .. }))
        .unwrap_or(first);
    Some(skin_identity(lane))
}

/// The file a lane plays: a pending file's kept copy, the mapset's file, or the skin's sound
/// (the default sounds folder's file, else the one dawsu! ships).
pub(crate) fn sample_path(
    lane: &Lane,
    folder: &Path,
    pending: &pending::Pending,
    defaults: &Path,
    defaults_list: &[String],
) -> Result<PathBuf, String> {
    match &lane.source {
        LaneSource::File(name) => match pending.get(name) {
            Some(file) => Ok(file.path.clone()),
            None => safe_child(folder, name),
        },
        LaneSource::Skin => {
            let name = lane_name(&lane.plays_as());
            ["wav", "ogg", "mp3"]
                .iter()
                .find_map(|ext| {
                    find_case_insensitive(defaults_list, &format!("{name}.{ext}"))
                        .and_then(|n| safe_child(defaults, n).ok())
                })
                // The chosen default sounds folder lacks it: osu!'s own sound, shipped with dawsu!.
                .or_else(|| default_sounds::path(&format!("{name}.wav")))
                .ok_or_else(|| format!("Sample unavailable: {}", lane_name(&lane.identity)))
        }
    }
}

impl Application {
    /// Playback › Skin sounds only is on.
    pub fn skin_sounds_only(&self) -> bool {
        self.skin_only.on
    }

    /// Switches Skin sounds only and reschedules playback. Nothing is written to disk.
    pub fn set_skin_sounds_only(&mut self, on: bool) {
        if self.skin_only.on == on {
            return;
        }
        self.skin_only.on = on;
        // A fresh start reads the default sounds folder again.
        self.skin_only.clips.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.sync_audio();
        self.bump_view_revision();
    }

    /// The clip playback uses for the played sample `played` of `hits`: the document's clip,
    /// or with Skin sounds only on, the skin's sound for a mapset file's set and addition.
    /// `scheduled_audio_and_midi` (app_playback.rs) passes it to `build_cues` as `clip_for`.
    // Until app_playback.rs calls it (IDEA-7 wiring line); harmless after, remove it then.
    #[allow(dead_code)]
    pub(crate) fn playback_clip(&self, hits: &Hitsounds, played: &SampleIdentity) -> Option<Arc<AudioClip>> {
        if !self.skin_only.on {
            return self.samples.get(played).cloned();
        }
        let Some(skin) = skin_for(hits, played) else {
            return self.samples.get(played).cloned();
        };
        if let Some(clip) = self.samples.get(&skin) {
            return Some(clip.clone());
        }
        let mut clips = self.skin_only.clips.lock().unwrap_or_else(|e| e.into_inner());
        clips
            .entry(skin.clone())
            .or_insert_with(|| {
                let defaults = &self.preferences.default_samples;
                let defaults_list = if defaults.is_dir() { crate::pending::sample_folder(defaults) } else { Vec::new() };
                let lane = Lane { identity: skin, source: LaneSource::Skin };
                // A skin lane never reads the mapset folder or the pending files.
                sample_path(&lane, Path::new(""), &crate::pending::Pending::default(), defaults, &defaults_list)
                    .ok()
                    .and_then(|path| dawsu_audio::decode(&path).ok())
            })
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use crate::app_playback::cue_schedule::build_cues;
    use crate::*;
    use dawsu_audio::ScheduledSound;
    use dawsu_foundation::CustomIndex;
    use dawsu_test_support::Scratch;

    /// Soft sampleset on custom index 2; one circle with a clap (hitnormal plays too).
    const MAP: &[u8] = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,2,2,100,1,0\n[HitObjects]\n256,192,1000,1,8,0:0:0:0:\n";

    fn wave(frames: u16) -> Vec<u8> {
        let data = frames as u32 * 2;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + data).to_le_bytes());
        bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data");
        bytes.extend(data.to_le_bytes());
        bytes.extend((0..frames).flat_map(|i| ((i % 300) as i16 * 100).to_le_bytes()));
        bytes
    }

    fn soft(sound: Hitsound, index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
    }

    /// A map with `soft-hitclap2.wav` (100 frames) in its folder and a default sounds folder with
    /// `soft-hitclap.wav` (300 frames) and `soft-hitnormal.wav` (500 frames).
    fn open(scratch: &Scratch) -> Application {
        let folder = scratch.path("map");
        let defaults = scratch.path("defaults");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&defaults).unwrap();
        std::fs::write(folder.join("soft-hitclap2.wav"), wave(100)).unwrap();
        std::fs::write(defaults.join("soft-hitclap.wav"), wave(300)).unwrap();
        std::fs::write(defaults.join("soft-hitnormal.wav"), wave(500)).unwrap();
        let map = folder.join("Map.osu");
        std::fs::write(&map, MAP).unwrap();
        let mut app = Application::headless();
        app.preferences.default_samples = defaults;
        app.request_open(map);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.busy {
            app.poll();
            assert!(std::time::Instant::now() < deadline, "open job timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.error.is_none(), "{:?}", app.error);
        app
    }

    /// The frame counts of the sounds playback schedules, as the WIRE'd closure gives them.
    fn played_frames(app: &Application) -> Vec<usize> {
        let hits = app.document().unwrap().composer.hitsounds();
        let (sounds, _) = build_cues(app, hits, &[], |id| app.playback_clip(hits, id));
        let mut frames: Vec<usize> = sounds.iter().map(|s: &ScheduledSound| s.clip.samples.len() / s.clip.channels).collect();
        frames.sort_unstable();
        frames
    }

    #[test]
    fn a_custom_index_clap_plays_the_skin_clap_only_while_skin_sounds_only_is_on() {
        let scratch = Scratch::new("skin-only-clap");
        let mut app = open(&scratch);
        let hits = app.document().unwrap().composer.hitsounds().clone();
        let clap2 = hits.lane(&soft(Hitsound::Clap, 2)).expect("soft clap 2 lane");
        assert_eq!(clap2.source, LaneSource::File("soft-hitclap2.wav".into()));
        // Force the on-demand decode: a map whose lanes never play the skin clap has none loaded.
        app.samples.remove(&soft(Hitsound::Clap, 0));

        assert!(!app.skin_sounds_only());
        assert_eq!(played_frames(&app), [100, 500], "off: the mapset clap and the skin hitnormal");

        let revision = app.view_revision;
        app.set_skin_sounds_only(true);
        assert!(app.skin_sounds_only());
        assert_ne!(app.view_revision, revision, "the switch is a UI-visible change");
        assert_eq!(played_frames(&app), [300, 500], "on: the default soft-hitclap; hitnormal still plays");
        assert_eq!(skin_only::skin_identity(clap2), soft(Hitsound::Clap, 0));

        app.set_skin_sounds_only(false);
        assert_eq!(played_frames(&app), [100, 500], "off again: the mapset clap");
    }

    #[test]
    fn skin_sounds_only_leaves_the_document_and_its_clips_alone() {
        let scratch = Scratch::new("skin-only-untouched");
        let mut app = open(&scratch);
        let hits_before = app.document().unwrap().composer.hitsounds().clone();
        let version = app.document().unwrap().composer.history.version();
        let clips_before: Vec<(SampleIdentity, Arc<AudioClip>)> =
            app.samples.iter().map(|(id, clip)| (id.clone(), clip.clone())).collect();
        app.set_skin_sounds_only(true);
        let _ = played_frames(&app);
        // Save and Export read the document and `samples`; neither changed.
        assert_eq!(app.document().unwrap().composer.hitsounds(), &hits_before);
        assert_eq!(app.document().unwrap().composer.history.version(), version);
        assert_eq!(app.samples.len(), clips_before.len());
        for (id, clip) in clips_before {
            assert!(Arc::ptr_eq(&app.samples[&id], &clip), "{id:?} kept its clip");
        }
        let map = std::fs::read(scratch.path("map").join("Map.osu")).unwrap();
        assert_eq!(map, MAP, "nothing is written to disk");
    }
}
