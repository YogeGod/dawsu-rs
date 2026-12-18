//! Which file a lane plays (`sample_path`, moved here from lib.rs to keep it under its LOC
//! ceiling), and Playback › Skin sounds only (IDEA-7): hear the map as players with osu!'s "Ignore beatmap
//! hitsounds" do. Every hit keeps its sampleset, addition and volume, but custom indices and
//! custom filenames are ignored, so each sound plays the skin's sound for its set and addition.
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
    /// Playback › Skin sounds only is on.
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
    // Until app_playback.rs calls it (IDEA-7 wiring line); harmless after, remove it then.
    #[allow(dead_code)]
    pub(crate) fn playback_clip(&self, hits: &Hitsounds, played: &SampleIdentity) -> Option<Arc<AudioClip>> {
        if let Some(clip) = self.sample_editor_live_lane_clip(hits, played) {
            return Some(clip.clone());
        }
        self.listen_clip(hits, &self.playback.samples, played).cloned()
    }

    /// The clip a lane's audition and the media preview play: routes through `listen_clip` so both
    /// playback-only Map Preview skin audio and Skin sounds only match timeline playback, while
    /// leaving `clip_for_lane` (Save/Export/Sound Grouping) completely untouched.
    #[allow(dead_code)]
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
        open_in(scratch, "map")
    }

    fn open_in(scratch: &Scratch, name: &str) -> Application {
        let folder = scratch.path(name);
        let defaults = scratch.path("defaults");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&defaults).unwrap();
        std::fs::write(folder.join("soft-hitclap2.wav"), wave(100)).unwrap();
        std::fs::write(defaults.join("soft-hitclap.wav"), wave(300)).unwrap();
        std::fs::write(defaults.join("soft-hitnormal.wav"), wave(500)).unwrap();
        let map = folder.join("Map.osu");
        std::fs::write(&map, MAP).unwrap();
        let mut app = Application::headless();
        app.shell.preferences.default_samples = defaults;
        app.request_open(map);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.jobs.busy {
            app.poll();
            assert!(std::time::Instant::now() < deadline, "open job timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
        app
    }

    fn settle(app: &mut Application) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.jobs.busy {
            app.poll();
            assert!(std::time::Instant::now() < deadline, "job timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn frames(clip: Option<&Arc<AudioClip>>) -> Option<usize> {
        clip.map(|c| c.samples.len() / c.channels)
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
        // A map whose lanes never play the skin clap has none loaded: the flag's own clip plays.
        app.playback.samples.remove(&soft(Hitsound::Clap, 0));

        assert!(!app.skin_sounds_only());
        assert_eq!(played_frames(&app), [100, 500], "off: the mapset clap and the skin hitnormal");

        let revision = app.editor_view.view_revision;
        app.set_skin_sounds_only(true);
        assert!(app.skin_sounds_only());
        assert_ne!(app.editor_view.view_revision, revision, "the switch is a UI-visible change");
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
        let clips_before: Vec<(SampleIdentity, Arc<AudioClip>)> = app.playback.samples.iter().map(|(id, clip)| (id.clone(), clip.clone())).collect();
        app.set_skin_sounds_only(true);
        let _ = played_frames(&app);
        // Save and Export read the document and `samples`; neither changed.
        assert_eq!(app.document().unwrap().composer.hitsounds(), &hits_before);
        assert_eq!(app.document().unwrap().composer.history.version(), version);
        assert_eq!(app.playback.samples.len(), clips_before.len());
        for (id, clip) in clips_before {
            assert!(Arc::ptr_eq(&app.playback.samples[&id], &clip), "{id:?} kept its clip");
        }
        let map = std::fs::read(scratch.path("map").join("Map.osu")).unwrap();
        assert_eq!(map, MAP, "nothing is written to disk");
    }

    /// Lane audition and the media preview (`listen_clip_for_lane`, their wiring lines).
    #[test]
    fn a_lane_audition_plays_the_skin_sound_only_while_skin_sounds_only_is_on() {
        let scratch = Scratch::new("skin-only-audition");
        let mut app = open(&scratch);
        let clap2 = soft(Hitsound::Clap, 2);
        assert_eq!(frames(app.listen_clip_for_lane(&clap2)), Some(100), "off: the mapset clap");
        assert!(Arc::ptr_eq(app.listen_clip_for_lane(&clap2).unwrap(), app.clip_for_lane(&clap2).unwrap()));
        app.set_skin_sounds_only(true);
        assert_eq!(frames(app.listen_clip_for_lane(&clap2)), Some(300), "on: the default soft-hitclap");
        assert_eq!(frames(app.listen_clip_for_lane(&soft(Hitsound::Normal, 2))), Some(500), "a skin lane is unchanged");
        assert_eq!(frames(app.clip_for_lane(&clap2)), Some(100), "sound grouping still reads the mapset clap");
        app.set_skin_sounds_only(false);
        assert_eq!(frames(app.listen_clip_for_lane(&clap2)), Some(100), "off again");
    }

    /// The Overview's soloed closed difficulty plays its own hits and clips (`listen_clip` with
    /// those, its wiring line); the skin's sound comes from the flag's clips when it lacks one.
    #[test]
    fn a_closed_difficulty_plays_the_skin_sound_only_while_skin_sounds_only_is_on() {
        let scratch = Scratch::new("skin-only-closed");
        let mut app = open(&scratch);
        let hits = app.document().unwrap().composer.hitsounds().clone();
        let file = SampleIdentity::File("soft-hitclap2.wav".into());
        let closed: HashMap<SampleIdentity, Arc<AudioClip>> = HashMap::from([(file.clone(), app.playback.samples[&file].clone())]);
        assert_eq!(frames(app.listen_clip(&hits, &closed, &file)), Some(100), "off: its mapset clap");
        app.set_skin_sounds_only(true);
        assert_eq!(frames(app.listen_clip(&hits, &closed, &file)), Some(300), "on: the default soft-hitclap");
        let (sounds, _) = build_cues(&app, &hits, &[], |id| app.listen_clip(&hits, &closed, id).cloned());
        assert!(sounds.iter().any(|s| s.clip.samples.len() == 300), "the closed difficulty's cue plays the skin clap");
    }

    /// Save writes the same bytes with the flag on or off: the same edit is saved in two copies
    /// of the map, one with Skin sounds only on.
    #[test]
    fn save_writes_the_same_bytes_with_skin_sounds_only_on_or_off() {
        let scratch = Scratch::new("skin-only-save");
        let mut saved = Vec::new();
        for (name, on) in [("off", false), ("on", true)] {
            let mut app = open_in(&scratch, name);
            app.set_skin_sounds_only(on);
            // A first open starts in Grid snap: snap to the object so the edit lands on it.
            app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Objects);
            let rows = app.document().unwrap().composer.lanes.len();
            let placed = (0..rows).find(|&row| app.paint_hits_on_lane(row, 900.0, 1100.0) > 0);
            assert!(placed.is_some(), "an edit to save");
            app.save();
            settle(&mut app);
            if app.save_review_pending() {
                app.answer_save_review(true);
                settle(&mut app);
            }
            assert!(app.shell.error.is_none() && !app.is_dirty(), "{:?}", app.shell.error);
            assert_eq!(app.skin_sounds_only(), on);
            let folder = scratch.path(name);
            let mut files: Vec<(String, Vec<u8>)> = std::fs::read_dir(&folder)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.is_file())
                .map(|path| (path.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&path).unwrap()))
                .collect();
            files.sort();
            saved.push(files);
        }
        assert_ne!(saved[0].iter().find(|(n, _)| n == "Map.osu").unwrap().1, MAP, "the edit was saved");
        assert_eq!(saved[0], saved[1], "the mapset folder is byte-identical with the flag on or off");
    }
}
