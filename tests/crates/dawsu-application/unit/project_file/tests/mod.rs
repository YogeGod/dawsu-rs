//! Task 1 to 3 and 5 of the project file plan: the round trip, refused files, no paths, and
//! putting the finished file in place.

use super::*;
use crate::project::{Project, SessionSettings};
use dawsu_hitsounding::copy::own_changes::{OwnChanges, Parts};
use dawsu_test_support::Scratch;
use serde_json::{Value, json};
use std::path::PathBuf;

mod bad_files;
mod choke_sessions;
mod discovery;
mod keysound_versions;
mod local_notes;
mod moved;
mod no_paths;
mod other_defaults;
mod portable;
mod round_trip;
mod saving;
mod store_list;
mod to_osu;
mod working_folder;

const RUN: &dyn Fn() -> bool = &|| false;

/// Two computers: `here` packs, `there` opens.
struct Computer {
    data: PathBuf,
    projects: PathBuf,
}

impl Computer {
    fn new(scratch: &Scratch, name: &str) -> Self {
        let data = scratch.path(name);
        Self { projects: data.join("projects"), data }
    }

    fn roots(&self) -> DataRoots<'_> {
        DataRoots { data: &self.data, projects: &self.projects, legacy: None }
    }

    fn pack(&self, map: &Path, out: &Path) -> Result<Packed, String> {
        let request = PackRequest { map, roots: self.roots(), open_keysounds: None, origin: None, plugins: &[] };
        pack_project(&request, out, RUN, &mut |_, _| {})
    }

    fn open(&self, file: &Path, folder: &Path) -> Result<Opened, String> {
        self.open_with(file, folder, LocalPlaces::default())
    }

    fn open_with(&self, file: &Path, folder: &Path, places: LocalPlaces<'_>) -> Result<Opened, String> {
        let request = OpenRequest { file, folder, roots: self.roots(), places, limits: OszLimits::default() };
        open_project(&request, RUN, &mut |_, _| {})
    }

    fn session(&self, map: &Path) -> SessionSettings {
        Project::load(&self.projects, None, &map.canonicalize().unwrap()).unwrap().settings
    }

    fn save_session(&self, map: &Path, change: impl FnOnce(&mut SessionSettings)) {
        let mut project = Project::load(&self.projects, None, &map.canonicalize().unwrap()).unwrap();
        let mut settings = project.settings.clone();
        change(&mut settings);
        project.save(settings).unwrap();
    }
}

const MAP_TEXT: &str = "osu file format v14\r\n\r\n[General]\r\nAudioFilename: audio.mp3\r\nSampleSet: Normal\r\n\r\n[Metadata]\r\nTitle:Song\r\nArtist:Artist\r\nCreator:Mapper\r\nVersion:Hard\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";

/// A mapset folder with two difficulties, a song, a picture in a subfolder and a video.
fn mapset(scratch: &Scratch) -> PathBuf {
    let folder = scratch.path("Songs/1 Artist - Song");
    std::fs::create_dir_all(folder.join("sb")).unwrap();
    std::fs::write(folder.join("hard.osu"), MAP_TEXT).unwrap();
    std::fs::write(folder.join("easy.osu"), MAP_TEXT.replace("Hard", "Easy")).unwrap();
    std::fs::write(folder.join("audio.mp3"), b"song").unwrap();
    std::fs::write(folder.join("sb/bg.png"), b"picture").unwrap();
    std::fs::write(folder.join("video.mp4"), b"video").unwrap();
    folder.join("hard.osu")
}

/// Every file under `dir` as its `/` path and bytes.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &Path, prefix: &str, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.map(Result::unwrap) {
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type().unwrap().is_dir() {
                walk(&entry.path(), &format!("{name}/"), out);
            } else {
                out.insert(name, std::fs::read(entry.path()).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, "", &mut out);
    out
}

/// The entries of a project file.
fn entries(file: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut archive = ProjectArchive::open(file, OszLimits::default()).unwrap();
    let names: Vec<String> = archive.names().map(str::to_owned).collect();
    names.into_iter().map(|name| (name.clone(), archive.read(&name, u64::MAX).unwrap())).collect()
}

/// Writes a project file from entries, as someone else's program could.
fn write_file(file: &Path, entries: &BTreeMap<String, Vec<u8>>) {
    let mut writer = dawsu_osu_format::ArchiveWriter::create(file, OszLimits::default()).unwrap();
    for (name, bytes) in entries {
        writer.add_bytes(name, bytes).unwrap();
    }
    writer.finish().unwrap();
}

/// Changes one JSON entry.
fn edit(entries: &mut BTreeMap<String, Vec<u8>>, name: &str, change: impl FnOnce(&mut Value)) {
    let mut value: Value = serde_json::from_slice(&entries[name]).unwrap();
    change(&mut value);
    entries.insert(name.to_owned(), serde_json::to_vec(&value).unwrap());
}

/// Export wrote the map with a clap, and the mapper changed the hitnormal of the first hit.
fn last_export_record() -> Vec<u8> {
    let own = OwnChanges::from_entries([((0, 0), Parts::NORMAL)]);
    crate::export::last_export::encode(MAP_TEXT.replace("1000,1,0,", "1000,1,8,").as_bytes(), &own).unwrap()
}

/// Puts one of each record in `computer`'s data folder for the mapset of `map`, with sounds that
/// only the data folder has.
fn fill_records(computer: &Computer, map: &Path) -> String {
    let map = map.canonicalize().unwrap();
    let folder = map.parent().unwrap();
    let roots = computer.roots();
    let kept = b"RIFF kept sound";
    let sha256 = dawsu_foundation::digest::sha256_hex(kept);
    let write = |path: PathBuf, value: Value| stores::create(&path, &serde_json::to_vec(&value).unwrap()).unwrap();
    stores::create(&computer.data.join("pending-samples").join(format!("{sha256}.wav")), kept).unwrap();
    write(
        stores::MapsetStore::SharedBase.path(&roots, folder),
        json!({"version": 1, "enabled": true, "source_difficulty": "hard.osu", "moments": [{"time_ms": 1000, "hits": [{"sample": "Skin|soft-hitclap", "volume": 60}]}]}),
    );
    write(
        stores::MapsetStore::VolumeCurves.path(&roots, folder),
        json!({"version": 1, "curves": {"hard.osu": {"points": [{"timeMs": 1000, "volume": 40, "curve": "step"}]}}}),
    );
    write(stores::MapsetStore::CreatedSamples.path(&roots, folder), json!({"files": [{"name": "soft-hitclap2.wav", "sha256": sha256}]}));
    write(stores::MapsetStore::ExportManifest.path(&roots, folder), json!({"version": 1, "ownedSamples": {"soft-hitclap3.wav": sha256}}));
    write(
        stores::MapsetStore::SavedHits.path(&roots, folder),
        json!({"entries": [{"set_id": "set", "audio": "a", "files": [{"member_id": "m", "name": "drum-hitclap4.wav", "sha256": sha256}], "done": true}]}),
    );
    write(stores::generated_path(&roots, &map), json!({"version": 1, "file_name": "Hitsounds.osu", "sha256": sha256, "mixes": ["normal-hitnormal9.wav"]}));
    stores::create(&stores::last_export_path(&roots, &map).unwrap(), &last_export_record()).unwrap();
    sha256
}
