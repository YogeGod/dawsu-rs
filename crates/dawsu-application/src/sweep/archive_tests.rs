//! What must hold for both clean-ups, the one after Save and the one after Export: a file stays
//! while anything that could need it cannot be read, or while its bytes are not the checked ones.

use super::*;
use crate::export_manifest::{CommitCleanup, ExportOwnershipManifest, KeepContext, load_manifest, manifest_path, run_commit_cleanup, save_manifest};
use crate::project::{LaneLayout, Project, SessionSettings};
use dawsu_test_support::Scratch;
use std::fs;

const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
const CLAP: &str = "soft-hitclap2.wav";
const BYTES: &[u8] = b"RIFFa mix that no hit plays any more";

#[derive(Clone, Copy, Debug, PartialEq)]
enum After {
    Save,
    Export,
}

const BOTH: [After; 2] = [After::Save, After::Export];

/// `[Open]` and `[Sibling]`, and one mix that dawsu! wrote and nothing plays now.
struct Set {
    scratch: Scratch,
    root: PathBuf,
    after: After,
}

impl Set {
    fn new(name: &str, after: After) -> Self {
        let scratch = Scratch::new(&format!("{name}-{after:?}"));
        let root = scratch.path("mapset");
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        for map in ["Open.osu", "Sibling.osu"] {
            fs::write(root.join(map), MAP).unwrap();
        }
        fs::write(root.join(CLAP), BYTES).unwrap();
        let set = Self { scratch, root, after };
        let sha256 = sha256_hex(BYTES);
        match after {
            After::Save => {
                let pending = pending::Pending::for_mapset(&set.data(), &set.root);
                pending.ledger().unwrap().add(&[pending::PendingSample { name: CLAP.into(), sha256 }]).unwrap();
            }
            After::Export => {
                let mut manifest = ExportOwnershipManifest::default();
                manifest.owned_samples.insert(CLAP.into(), sha256);
                save_manifest(&set.data(), &set.root, &manifest).unwrap();
            }
        }
        set
    }

    fn data(&self) -> PathBuf {
        self.scratch.path("data")
    }

    fn projects(&self) -> PathBuf {
        self.scratch.path("projects")
    }

    fn project(&self, map: &str, edit: impl FnOnce(&mut SessionSettings)) {
        let mut project = Project::load(&self.projects(), None, &self.root.join(map)).unwrap();
        let mut settings = project.settings.clone();
        edit(&mut settings);
        project.save(settings).unwrap();
    }

    /// Runs the clean-up and returns its problem.
    fn clean(&self) -> Option<String> {
        self.clean_with(false)
    }

    fn clean_with(&self, take_over_samples: bool) -> Option<String> {
        let presence = Arc::new(pending::Presence::enter(&self.data(), &self.root).unwrap());
        let open = self.root.join("Open.osu");
        match self.after {
            After::Save => {
                run(Request {
                    closing: false,
                    root: self.root.clone(),
                    data_root: self.data(),
                    project_root: Some(self.projects()),
                    open,
                    pending: pending::Pending::for_mapset(&self.data(), &self.root),
                    hit_files: BTreeSet::new(),
                    undo_files: BTreeSet::new(),
                    saved_kit: Vec::new(),
                    can_list: true,
                    presence,
                    opens: 0,
                })
                .problem
            }
            After::Export => {
                run_commit_cleanup(CommitCleanup {
                    stamp: crate::export::transaction::fingerprint(&self.data(), &self.root).unwrap(),
                    data_root: self.data(),
                    mapset_root: self.root.clone(),
                    backups: self.scratch.path("backups"),
                    manifest: load_manifest(&self.data(), &self.root),
                    active: BTreeSet::new(),
                    retained: BTreeSet::new(),
                    take_over_samples,
                    keep: KeepContext { project_root: Some(self.projects()), open, presence: Some(presence) },
                })
                .error
            }
        }
    }

    fn is_dawsus(&self) -> bool {
        match self.after {
            After::Save => {
                let entries = pending::Pending::for_mapset(&self.data(), &self.root).ledger().unwrap().strict_entries().unwrap();
                entries.iter().any(|entry| entry.name == CLAP)
            }
            After::Export => load_manifest(&self.data(), &self.root).owned_samples.contains_key(CLAP),
        }
    }

    /// How many sounds `removed-samples` holds.
    #[allow(clippy::disallowed_methods)]
    fn archived(&self) -> usize {
        list_folder(&self.data().join("removed-samples")).unwrap_or_default().iter().filter(|name| name.ends_with(".wav")).count()
    }

    #[track_caller]
    fn assert_stays(&self, bytes: &[u8]) {
        assert_eq!(fs::read(self.root.join(CLAP)).unwrap(), bytes, "after {:?}", self.after);
        assert!(!self.root.join(format!(".{CLAP}{MOVING}")).exists(), "nothing is left aside after {:?}", self.after);
        assert_eq!(self.archived(), 0, "after {:?}", self.after);
    }

    #[track_caller]
    fn assert_left(&self) {
        assert!(!self.root.join(CLAP).exists(), "after {:?}", self.after);
        assert_eq!(self.archived(), 1, "after {:?}", self.after);
        assert!(!self.is_dawsus(), "after {:?}", self.after);
    }
}

/// Runs `clean` with `hook` between the check of a file and its move.
fn hooked<T>(hook: fn(&Path), clean: impl FnOnce() -> T) -> T {
    let _turn = HOOK_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *BEFORE_MOVE.lock().unwrap() = Some(hook);
    let result = clean();
    *BEFORE_MOVE.lock().unwrap() = None;
    result
}

#[test]
fn an_unused_mix_leaves_after_save_and_after_export() {
    for after in BOTH {
        let set = Set::new("archive-unused", after);
        set.project("Sibling.osu", |_| {});
        assert_eq!(set.clean(), None);
        set.assert_left();
    }
}

#[test]
fn a_sibling_project_that_cant_be_read_keeps_every_file() {
    for after in BOTH {
        let set = Set::new("archive-broken-sibling", after);
        fs::create_dir_all(set.projects()).unwrap();
        let project = Project::files(&set.projects(), &set.root.join("Sibling.osu")).swap_remove(0);
        fs::write(&project, b"{cut off").unwrap();
        let problem = set.clean().unwrap();
        assert!(problem.contains("Sibling.osu"), "{problem}");
        set.assert_stays(BYTES);
        assert!(set.is_dawsus(), "tried again later");
        // Readable again: the same clean-up goes through.
        fs::remove_file(project).unwrap();
        assert_eq!(set.clean(), None);
        set.assert_left();
    }
}

/// osu! renamed the difficulty, so its project is only found in the project folder.
#[test]
fn a_broken_project_of_a_renamed_difficulty_keeps_every_file() {
    for after in BOTH {
        let set = Set::new("archive-broken-gone", after);
        fs::create_dir_all(set.projects()).unwrap();
        let gone = set.root.join("Renamed.osu");
        let project = Project::files(&set.projects(), &gone).swap_remove(0);
        let map = serde_json::to_string(gone.to_str().unwrap()).unwrap();
        for text in [format!("{{\"version\": 1, \"map\": {map}, \"settings\": {{\"cut"), "{cut off".to_owned()] {
            fs::write(&project, text).unwrap();
            assert!(set.clean().is_some());
            set.assert_stays(BYTES);
            assert!(set.is_dawsus());
        }
    }
}

#[test]
fn a_folder_of_records_that_cant_be_listed_keeps_every_file() {
    for after in BOTH {
        for folder in ["projects", "data/recovery", "data/backups"] {
            let set = Set::new(&format!("archive-unlisted-{}", folder.replace('/', "-")), after);
            let path = set.scratch.path(folder);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"a file where a folder should be").unwrap();
            assert!(set.clean().is_some(), "{folder} after {after:?}");
            set.assert_stays(BYTES);
            assert!(set.is_dawsus(), "{folder} after {after:?}");
        }
    }
}

/// `soft-hitclap20` is another sound than `soft-hitclap2`.
#[test]
fn only_the_whole_name_in_a_sibling_project_keeps_a_file() {
    for after in BOTH {
        for (lane, stays) in [("Standard|soft-hitclap20.wav", false), ("Standard|soft-hitclap2.wav", true)] {
            let set = Set::new("archive-whole-name", after);
            set.project("Sibling.osu", |settings| {
                settings.lane_layout = Some(LaneLayout { lane_order: vec![lane.into()], ..Default::default() });
            });
            assert_eq!(set.clean(), None);
            if stays { set.assert_stays(BYTES) } else { set.assert_left() }
        }
    }
}

/// A Save lists the row of a mix it retired as hidden. No hit is on a hidden row, so that alone
/// keeps no mix. A named row of the mapper's still does.
#[test]
fn a_hidden_row_of_a_retired_mix_does_not_keep_it() {
    for after in BOTH {
        let set = Set::new("archive-hidden-row", after);
        let hide = |settings: &mut SessionSettings| settings.hidden_lanes = Some(BTreeSet::from(["Standard|soft-hitclap2.wav".to_owned()]));
        set.project("Sibling.osu", |settings| {
            hide(settings);
            settings.lane_gains.insert("Standard|soft-hitclap2.wav".into(), 0.5);
        });
        assert_eq!(set.clean(), None);
        set.assert_stays(BYTES);
        set.project("Sibling.osu", |settings| settings.lane_gains.clear());
        assert_eq!(set.clean(), None);
        set.assert_left();
    }
}

#[test]
fn hidden_rows_keep_imported_sounds_and_the_mappers_samples() {
    let set = Set::new("archive-hidden-import", After::Save);
    set.project("Sibling.osu", |settings| {
        settings.hidden_lanes = Some(["File|Snare.wav", "Standard|soft-hitclap2.wav", "Skin|soft-hitclap", "File|dawsu-mix-old.wav"].map(String::from).into());
    });
    let open = set.root.join("Open.osu");
    let texts = |rows| project_texts(Some(&set.projects()), &set.data(), &set.root, Some(&open), rows).unwrap().join("\n");
    let owned = texts(HiddenRows::OnlyImported);
    assert!(owned.contains("file|snare.wav") && !owned.contains("soft-hitclap") && !owned.contains("dawsu-mix-"), "{owned}");
    let mappers = texts(HiddenRows::All);
    assert!(mappers.contains("soft-hitclap2") && mappers.contains("dawsu-mix-old"), "{mappers}");
}

/// The mapper saves another sound under the name after the clean-up checked it.
#[test]
fn a_file_edited_at_the_last_moment_stays_in_the_mapset() {
    fn edit(path: &Path) {
        if path.to_string_lossy().contains("archive-late-edit") {
            fs::write(path, b"RIFFthe mapper's own").unwrap();
        }
    }
    for after in BOTH {
        let set = Set::new("archive-late-edit", after);
        let problem = hooked(edit, || set.clean());
        set.assert_stays(b"RIFFthe mapper's own");
        if after == After::Export {
            assert!(problem.is_some_and(|problem| problem.contains(CLAP)));
        }
    }
    // Archive unused mapper samples was a choice about the sound that was there, not the new one.
    let set = Set::new("archive-late-edit-takeover", After::Export);
    fs::remove_file(manifest_path(&set.data(), &set.root)).unwrap();
    hooked(edit, || set.clean_with(true)).unwrap();
    set.assert_stays(b"RIFFthe mapper's own");
}

#[test]
fn a_file_that_cant_be_archived_goes_back_and_stays_dawsus() {
    let set = Set::new("archive-fails", After::Export);
    let removed = set.data().join("removed-samples");
    fs::create_dir_all(&removed).unwrap();
    let blocked = removed.join(crate::project::path_digest(&set.root));
    fs::write(&blocked, b"a file where the folder should be").unwrap();
    assert!(set.clean().is_some());
    set.assert_stays(BYTES);
    assert!(set.is_dawsus());
    fs::remove_file(blocked).unwrap();
    assert_eq!(set.clean(), None);
    set.assert_left();
}

/// A clean-up that was cut off left the file aside. It is not gone: it comes back first.
#[test]
fn a_file_left_aside_is_put_back_before_export_archives() {
    let set = Set::new("archive-left-aside", After::Export);
    fs::rename(set.root.join(CLAP), set.root.join(format!(".{CLAP}{MOVING}"))).unwrap();
    set.project("Sibling.osu", |settings| {
        settings.lane_gains.insert("Standard|soft-hitclap2.wav".into(), 0.5);
    });
    assert_eq!(set.clean(), None);
    set.assert_stays(BYTES);
    assert!(set.is_dawsus());
}
