//! "Remove unused sounds…": the open difficulty's lanes without hits, and the mapset's audio files
//! that no difficulty, storyboard, project or recovery copy plays. The check runs off the editor
//! thread and changes nothing. Files are copied under their own names to a folder of
//! `data_root/removed-unused` before they go.

use crate::presentation::default_mode_skin_lane;
use crate::sweep::{KeepRules, is_kept_by_rules, map_stamps, project_texts, sweep_uses};
use crate::{Application, layers, pending, recovery};
use dawsu_foundation::SampleIdentity;
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

const OTHER_SESSION: &str = "Another dawsu! window has this mapset open. Close it first.";
/// Sounds osu! plays from the mapset by name alone, as part of the beatmap skin.
const SKIN_SOUNDS: [&str; 34] = [
    "applause",
    "back-button-",
    "check-o",
    "click-",
    "combobreak",
    "comboburst",
    "count",
    "failsound",
    "gameover",
    "gos",
    "heartbeat",
    "key-",
    "loading",
    "match-",
    "menu",
    "metronome",
    "multi-skipped",
    "nightcore-",
    "pause-",
    "pippidon",
    "readys",
    "sectionfail",
    "sectionpass",
    "seeya",
    "select-",
    "shutter",
    "sliderbar",
    "spinnerbonus",
    "spinnerspin",
    "spinner-osu",
    "taiko-",
    "triangles",
    "welcome",
    "whoosh",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnusedLane {
    pub lane: SampleIdentity,
    pub label: String,
    /// One of the 12 basic osu! lanes in a difficulty without any hits: without them there is
    /// nothing to draw on.
    pub needed_to_start: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnusedFile {
    /// Its path in the mapset folder.
    pub name: String,
    pub bytes: u64,
    /// Only an Undo step still plays it: Undo would bring its hits back without sound.
    pub undo_only: bool,
}

/// What nothing uses, and the state of the map it was checked against.
#[derive(Clone, Debug, PartialEq)]
pub struct UnusedSounds {
    map: PathBuf,
    revision: u64,
    stamps: Vec<(PathBuf, u64, Option<SystemTime>)>,
    pub lanes: Vec<UnusedLane>,
    pub files: Vec<UnusedFile>,
}

/// Everything the check needs from the open difficulty.
pub struct UnusedSoundsRequest {
    root: PathBuf,
    data_root: PathBuf,
    project_root: Option<PathBuf>,
    hit_files: BTreeSet<String>,
    /// The loaded drum stem's file name, wherever it is.
    stem: Option<String>,
    undo_files: BTreeSet<String>,
    /// The keysound tracks as text: an instrument may play a file of the mapset.
    keysounds: String,
    presence: Option<Arc<pending::Presence>>,
    found: UnusedSounds,
}

/// Copies `files` under their own names into a new folder, so a removed sound is easy to find again.
fn keep_copies(data_root: &Path, root: &Path, files: &[String]) -> Result<PathBuf, String> {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let mapset = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let folder = data_root.join("removed-unused").join(format!("{} {now}", mapset.chars().take(60).collect::<String>().trim()));
    for name in files {
        let from = crate::safe_child(root, name)?;
        let to = folder.join(name.replace('\\', "/"));
        std::fs::create_dir_all(to.parent().unwrap_or(&folder)).map_err(|e| format!("Could not make a folder for the copies: {e}"))?;
        dawsu_foundation::safe_write::copy_new(&from, &to).map_err(|e| format!("Could not copy {name}, so nothing was removed: {e}"))?;
    }
    Ok(folder)
}

fn is_audio(name: &str) -> bool {
    Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| ["wav", "ogg", "mp3", "flac"].iter().any(|a| e.eq_ignore_ascii_case(a)))
}

/// Whether osu! plays the file `name` of a mapset without a hit or an event that asks for it.
pub(crate) fn plays_by_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    // The same names have pictures.
    is_audio(name) && !name.contains(['/', '\\']) && SKIN_SOUNDS.iter().any(|skin| lower.starts_with(skin))
}

fn without_extension(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// Checks the mapset, off the editor thread. An unreadable difficulty or storyboard is an error, so
/// a file is never listed because its user could not be read.
#[allow(clippy::disallowed_methods)] // The whole folder: storyboards play files in subfolders.
pub fn find_unused_sounds(request: UnusedSoundsRequest) -> Result<UnusedSounds, String> {
    let UnusedSoundsRequest { root, data_root, project_root, hit_files, stem, undo_files, keysounds, presence, mut found } = request;
    if presence.as_deref().is_some_and(pending::Presence::others_live) {
        return Err(OTHER_SESSION.into());
    }
    found.stamps = map_stamps(&root);
    let listing = dawsu_osu_format::list_folder(&root).map_err(|e| format!("Reading the mapset folder: {e}"))?;
    let (used, other_mode_indexes) = sweep_uses(&data_root, &root)?;
    let mut songs = BTreeSet::new();
    for (_, read) in layers::read_beatmap_files(&root, &listing)? {
        if let Some(song) = read.file.general("AudioFilename") {
            songs.insert(song.trim().replace('\\', "/").trim_start_matches("./").to_ascii_lowercase());
        }
    }
    let mut copies = recovery::copies_play(&data_root, &root)?;
    for copy in &mut copies {
        if let SampleIdentity::File(name) = copy {
            *name = name.replace('\\', "/");
        }
    }
    let mut projects = project_texts(project_root.as_deref(), &data_root, &root, Some(&found.map));
    projects.push(keysounds);
    let rules = KeepRules { used: &used, other_mode_indexes: &other_mode_indexes, projects: &projects, own_project: None, copies: &copies };
    for name in listing.into_iter().filter(|name| is_audio(name)) {
        let lower = name.replace('\\', "/").to_ascii_lowercase();
        let base = lower.rsplit('/').next().unwrap_or(&lower);
        // A sample may be named without its extension or, by a storyboard, with its folder.
        let named = [lower.as_str(), base, without_extension(&lower), without_extension(base)];
        if songs.contains(&lower)
            || named.iter().any(|name| used.contains(*name) || hit_files.contains(*name))
            || stem.as_deref() == Some(base)
            || is_kept_by_rules(&lower, &lower, &rules, false, false)
            || is_kept_by_rules(base, base, &rules, false, false)
            || SKIN_SOUNDS.iter().any(|skin| base.starts_with(skin))
        {
            continue;
        }
        let Ok(meta) = std::fs::metadata(root.join(&name)) else { continue };
        let undo_only = named.iter().any(|name| undo_files.contains(*name));
        found.files.push(UnusedFile { name, bytes: meta.len(), undo_only });
    }
    found.files.sort_by_key(|file| file.name.to_ascii_lowercase());
    Ok(found)
}

/// The files the open difficulty's text plays: as it is on disk, with the slider ticks picked since.
/// Working them out reads the whole difficulty, and Media asks after each edit, so they are kept
/// until that text or the list of files in its folder changes.
#[derive(Default)]
pub(crate) struct PlayedOnDisk(Mutex<Option<(u64, BTreeSet<String>)>>);

impl PlayedOnDisk {
    fn names(&self, document: &crate::Document) -> BTreeSet<String> {
        let mut hasher = DefaultHasher::new();
        (document.file.to_bytes(), &document.files).hash(&mut hasher);
        let of = hasher.finish();
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, names)) = kept.as_ref().filter(|(kept_of, _)| *kept_of == of) {
            return names.clone();
        }
        let names = pending::played_names(&document.file, &document.files);
        *kept = Some((of, names.clone()));
        names
    }
}

impl Application {
    /// The mapset files the open difficulty plays, lowercased: those of the hits and sliders shown
    /// now, and those of its text, which also plays blank hitnormals, mixes and picked slider ticks.
    pub fn played_files(&self) -> BTreeSet<String> {
        let Some(document) = self.doc_session.document.as_ref() else { return BTreeSet::new() };
        let on_disk = self.doc_session.played_on_disk.names(document);
        let names = pending::hit_files(document.composer.hitsounds()).into_iter().chain(on_disk);
        names.map(|name| name.replace('\\', "/").to_ascii_lowercase()).collect()
    }

    /// The request for [`find_unused_sounds`], with the lanes that have no hits already in it.
    pub fn unused_sounds_request(&self) -> Result<UnusedSoundsRequest, String> {
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let hits = document.composer.hitsounds();
        let files = |hits| pending::hit_files(hits).into_iter().map(|name| name.replace('\\', "/"));
        let hit_files = self.played_files();
        let undo_files = document.composer.history.states().flat_map(files).filter(|name| !hit_files.contains(name)).collect();
        let empty = hits.moments().iter().all(|moment| moment.hits().next().is_none());
        // Default hitsound mode always shows its 12 lanes, so there they cannot be removed.
        let fixed = |lane: &SampleIdentity| document.composer.default_hitsound_mode && default_mode_skin_lane(lane);
        let lanes = document
            .composer
            .lanes
            .iter()
            .filter(|lane| !fixed(lane))
            .filter(|lane| document.composer.deletable(lane) == Ok(0) && !hits.bodies().iter().any(|body| body.playable_lanes().any(|played| played == **lane)))
            .map(|lane| {
                let slot = hits.lane_slot(lane).unwrap_or(lane);
                UnusedLane { lane: lane.clone(), label: crate::lane_edit::lane_label(document, slot), needed_to_start: empty && default_mode_skin_lane(slot) }
            })
            .collect();
        Ok(UnusedSoundsRequest {
            root: document.path.parent().ok_or("Missing mapset folder")?.to_path_buf(),
            data_root: self.shell.data_root.clone(),
            project_root: self.doc_session.project_root.clone(),
            hit_files,
            stem: self.drum_stem_path().and_then(Path::file_name).map(|name| name.to_string_lossy().to_ascii_lowercase()),
            undo_files,
            keysounds: serde_json::to_string(&self.keysound.keysounds.document).map_err(|e| e.to_string())?.to_ascii_lowercase(),
            presence: document.presence.clone(),
            found: UnusedSounds { map: document.path.clone(), revision: document.composer.history.version(), stamps: Vec::new(), lanes, files: Vec::new() },
        })
    }

    /// Removes the chosen `lanes` and `files` of `found`. Nothing goes when the map or a file on
    /// disk changed since the check.
    pub fn remove_unused_sounds(&mut self, found: &UnusedSounds, lanes: &[SampleIdentity], files: &[String]) -> Result<(), String> {
        let document = self.doc_session.document.as_ref().filter(|doc| doc.path == found.map).ok_or("Another difficulty is open now. Check again.")?;
        if document.presence.as_deref().is_some_and(pending::Presence::others_live) {
            return Err(OTHER_SESSION.into());
        }
        let root = found.map.parent().ok_or("Missing mapset folder")?;
        if document.composer.history.version() != found.revision || map_stamps(root) != found.stamps {
            return Err("The map changed since the check. Check again.".into());
        }
        let files: Vec<String> = files.iter().filter(|name| found.files.iter().any(|file| file.name == **name)).cloned().collect();
        let mut said = Vec::new();
        // Files first: a file's own lane goes with it, and Undo then restores both.
        if !files.is_empty() {
            let copies = keep_copies(&self.shell.data_root, root, &files)?;
            said.push(self.delete_mapset_samples(&found.map, &files)?);
            said.push(format!("Copies are in {}.", dawsu_foundation::display_path(&copies)));
        }
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let lanes: Vec<SampleIdentity> = found
            .lanes
            .iter()
            .filter(|unused| lanes.contains(&unused.lane) && document.composer.deletable(&unused.lane) == Ok(0))
            .map(|unused| unused.lane.clone())
            .collect();
        if !lanes.is_empty() {
            let revision = document.composer.history.version();
            self.delete_lanes(&found.map, &lanes, revision)?;
            said.push(self.shell.status.clone());
        }
        self.shell.status = said.join(" ");
        self.bump_view_revision();
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // Lists scratch mapset folders.
mod tests {
    use super::*;
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    use dawsu_test_support::Scratch;
    use std::fs;
    use std::time::{Duration, Instant};

    const HEAD: &str = "osu file format v14\n\n[General]\nAudioFilename: song.mp3\nMode: 0\n\n[Metadata]\nTitle:T\nArtist:A\nCreator:C\nVersion:";
    const TAIL: &str = "\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";

    fn clap(index: u32) -> SampleIdentity {
        SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(index) }
    }

    /// Hard plays soft-hitclap2, Easy soft-hitclap3, the storyboard sb/boom and Easy's song is easy.mp3.
    fn mapset(name: &str) -> (Scratch, Application) {
        let scratch = Scratch::new(name);
        let dir = scratch.path("mapset");
        fs::create_dir_all(dir.join("sb")).unwrap();
        fs::write(dir.join("hard.osu"), format!("{HEAD}Hard{TAIL}256,192,1000,1,8,2:2:2:0:\n256,192,1500,1,0,0:0:0:0:voice.wav\n")).unwrap();
        fs::write(dir.join("easy.osu"), format!("{HEAD}Easy{TAIL}256,192,1000,1,8,2:2:3:0:\n").replace("song.mp3", "easy.mp3")).unwrap();
        fs::write(dir.join("t.osb"), "[Events]\nSample,1000,0,\"sb\\boom.wav\",80\n").unwrap();
        let wav = crate::sample_checks::encode_pcm16_wav(&[0.3; 2_400], 44_100, 1).unwrap();
        for file in [
            "song.mp3",
            "easy.mp3",
            "soft-hitclap2.wav",
            "soft-hitclap3.wav",
            "soft-hitclap4.wav",
            "soft-hitwhistle2.wav",
            "voice.wav",
            "old kick.wav",
            "sb/boom.wav",
            "sb/bang.wav",
            "combobreak.wav",
        ] {
            fs::write(dir.join(file), &wav).unwrap();
        }
        fs::write(dir.join("bg.jpg"), b"x").unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.open_now(crate::OpenSource::Map(dir.join("hard.osu")));
        settle(&mut app);
        (scratch, app)
    }

    fn settle(app: &mut Application) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.document().is_none() || app.is_busy() || app.has_active_background_jobs() {
            app.poll();
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn find(app: &Application) -> UnusedSounds {
        find_unused_sounds(app.unused_sounds_request().unwrap()).unwrap()
    }

    fn names(found: &UnusedSounds) -> Vec<String> {
        found.files.iter().map(|f| f.name.replace('\\', "/")).collect()
    }

    #[test]
    fn only_files_nothing_in_the_mapset_plays_are_listed_and_the_check_changes_nothing() {
        let (scratch, app) = mapset("unused-list");
        let before = dawsu_osu_format::list_folder(&scratch.path("mapset")).unwrap();
        // soft-hitwhistle2 shares index 2 with a played clap, but nothing plays it.
        assert_eq!(names(&find(&app)), ["old kick.wav", "sb/bang.wav", "soft-hitclap4.wav", "soft-hitwhistle2.wav"]);
        assert_eq!(dawsu_osu_format::list_folder(&scratch.path("mapset")).unwrap(), before);
    }

    /// Save puts a blank hitnormal beside a clap that is alone. No lane has it, but osu! plays it.
    #[test]
    fn a_blank_hitnormal_counts_as_played_after_a_save_and_after_reopening() {
        let (_scratch, mut app) = mapset("unused-blank");
        let map = app.document().unwrap().path.clone();
        app.doc_session.document.as_mut().unwrap().composer.apply("Clap only", |hits| {
            hits.set_moment_state(dawsu_hitsounding::MomentId(0), 70, [(clap(4), 70)]);
        });
        app.save();
        settle(&mut app);
        if app.save_review_pending() {
            app.answer_save_review(true);
            settle(&mut app);
        }
        assert!(app.error().is_none() && !app.is_dirty(), "{:?}", app.error());
        for when in ["saved", "reopened"] {
            let played = app.played_files();
            assert!(played.contains("soft-hitnormal4.wav") && played.contains("soft-hitclap4.wav"), "{when}: {played:?}");
            assert!(!played.contains("soft-hitwhistle2.wav"), "{when}: {played:?}");
            app.open_now(crate::OpenSource::Map(map.clone()));
            settle(&mut app);
        }
    }

    /// A picked slider tick is in no hit and no lane, and before Save not in the file on disk.
    #[test]
    fn an_unsaved_slider_tick_keeps_its_file() {
        let scratch = Scratch::new("unused-tick");
        let dir = scratch.path("mapset");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("hard.osu"), format!("{HEAD}Hard{TAIL}100,100,1000,2,0,L|380:100,1,280\n")).unwrap();
        fs::write(dir.join("soft-slidertick2.wav"), crate::sample_checks::encode_pcm16_wav(&[0.3; 2_400], 44_100, 1).unwrap()).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.open_now(crate::OpenSource::Map(dir.join("hard.osu")));
        settle(&mut app);
        let file = "soft-slidertick2.wav".to_owned();
        assert!(!app.played_files().contains(&file) && names(&find(&app)).contains(&file));
        let tick = app.document().unwrap().composer.hitsounds().bodies()[0].ticks()[0].ms();
        app.set_slider_tick_override(0, tick, Some((SampleSet::Soft, 2))).unwrap();
        assert!(app.played_files().contains(&file) && !names(&find(&app)).contains(&file));
    }

    #[test]
    fn a_stem_an_unsaved_hit_and_a_recovery_copy_keep_their_files_in_subfolders_too() {
        let (scratch, mut app) = mapset("unused-kept");
        assert!(names(&find(&app)).contains(&"sb/bang.wav".into()));
        app.playback.drum_stem_path = Some(scratch.path("mapset").join("Old Kick.wav"));
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.add(1000.0, SampleIdentity::File("sb\\bang.wav".into()), 70, 1.0);
        let left = names(&find(&app));
        assert!(!left.contains(&"sb/bang.wav".into()) && !left.contains(&"old kick.wav".into()), "{left:?}");

        let rules = KeepRules {
            used: &BTreeSet::new(),
            other_mode_indexes: &BTreeSet::new(),
            projects: &[],
            own_project: None,
            copies: &[SampleIdentity::File("sb/bang.wav".into())],
        };
        assert!(is_kept_by_rules("sb/bang.wav", "sb/bang.wav", &rules, false, false));

        let dir = scratch.path("mapset");
        let request = app.unused_sounds_request().unwrap();
        let _other = pending::Presence::enter(&scratch.path("data"), &dir.canonicalize().unwrap()).unwrap();
        assert_eq!(find_unused_sounds(request).unwrap_err(), OTHER_SESSION);
    }

    #[test]
    fn chosen_files_go_with_a_copy_kept_and_the_rest_stays() {
        let (scratch, mut app) = mapset("unused-remove");
        let found = find(&app);
        app.remove_unused_sounds(&found, &[], &["old kick.wav".into(), "voice.wav".into()]).unwrap();
        let left = |name: &str| scratch.path("mapset").join(name).is_file();
        assert!(!left("old kick.wav") && left("soft-hitclap4.wav"));
        assert!(left("voice.wav"), "a file that was not listed is never removed");
        let copies = fs::read_dir(scratch.path("data/removed-unused")).unwrap().flatten().next().unwrap().path();
        assert_eq!(dawsu_osu_format::list_folder(&copies).unwrap(), ["old kick.wav"], "a copy under its own name");
        assert!(app.remove_unused_sounds(&found, &[], &["old kick.wav".into()]).is_err(), "already gone");
    }

    #[test]
    fn a_lane_without_hits_goes_in_one_undo_step_and_a_played_one_is_not_listed() {
        let (_scratch, mut app) = mapset("unused-lanes");
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.add(1000.0, clap(4), 70, 1.0);
        let place = |app: &Application| app.document().unwrap().composer.hitsounds().moments().iter().position(|m| m.has_hit(&clap(4)));
        let moment = place(&app).unwrap();
        assert!(!find(&app).files.iter().any(|f| f.name == "soft-hitclap4.wav"), "an unsaved hit plays it");
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.apply("Delete", |hits| hits.remove_hit(dawsu_hitsounding::MomentId(moment), &clap(4)));

        let found = find(&app);
        let lanes: Vec<_> = found.lanes.iter().map(|l| l.lane.clone()).collect();
        assert!(lanes.contains(&clap(4)) && !lanes.contains(&clap(2)), "{lanes:?}");
        let file = found.files.iter().find(|f| f.name == "soft-hitclap4.wav").unwrap();
        assert!(file.undo_only, "Undo brings its hit back");
        app.remove_unused_sounds(&found, &[clap(4)], &[]).unwrap();
        let hidden = |app: &Application| app.document().unwrap().composer.hitsounds().is_lane_hidden(&clap(4));
        assert!(hidden(&app));
        app.doc_session.document.as_mut().unwrap().composer.history.undo();
        assert!(!hidden(&app));
    }

    #[test]
    fn a_map_that_changed_after_the_check_removes_nothing() {
        let (scratch, mut app) = mapset("unused-stale");
        let found = find(&app);
        let easy = scratch.path("mapset/easy.osu");
        fs::write(&easy, fs::read_to_string(&easy).unwrap() + "256,192,2000,1,0,0:0:0:0:old kick.wav\n").unwrap();
        let error = app.remove_unused_sounds(&found, &[], &["old kick.wav".into()]).unwrap_err();
        assert!(error.contains("changed since the check"), "{error}");
        assert!(scratch.path("mapset/old kick.wav").is_file());
        assert!(!names(&find(&app)).contains(&"old kick.wav".to_owned()));
    }

    #[test]
    fn a_name_that_starts_with_a_space_never_removes_the_played_file_without_it() {
        let (scratch, mut app) = mapset("unused-space");
        let dir = scratch.path("mapset");
        fs::copy(dir.join("voice.wav"), dir.join(" voice.wav")).unwrap();
        let found = find(&app);
        assert!(names(&found).contains(&" voice.wav".to_owned()));
        app.remove_unused_sounds(&found, &[], &[" voice.wav".into()]).unwrap();
        let left = dawsu_osu_format::list_folder(&dir).unwrap();
        assert!(left.contains(&"voice.wav".into()) && !left.contains(&" voice.wav".into()), "{left:?}");
        let voice = SampleIdentity::File("voice.wav".into());
        assert!(app.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.has_hit(&voice)), "its hit stays");
    }
}
