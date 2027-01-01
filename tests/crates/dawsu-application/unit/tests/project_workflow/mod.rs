use super::*;
use dawsu_test_support::Scratch;
use std::time::{Duration, Instant};

mod cleanup_guards;
mod cleanup_sweep;
mod collision;
mod cut_off_sound;
mod drum_kit_files;
mod drum_round_trip;
mod editor_session;
mod export_on_save;
mod generate_and_lanes;
mod generated_hits;
mod keep_my_edits;
mod kit_restore;
mod listen_saved;
mod ordinary_lane_restart;
mod osu_saved;
mod pending_files;
mod publish;
mod renamed;
mod sample_remix;
mod satellites_clean;
mod save_left_out;
mod save_recovery;
mod silent_normal;
mod silent_selected;
mod silent_switch;
mod slot_remix;
mod starter_and_gain_recovery;
/// HS mode: the circle needs a sample mix of two files, which Save renders; the slider's tail
/// asks for a soft and a drum clap, a mix whose index needs a green line that has no room there.
fn mix_and_unwritable(scratch: &Scratch, second: &str) -> (Document, Hitsounds, project::Project) {
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("a.osu");
    std::fs::write(&map, LEFT_OUT_MAP).unwrap();
    wav(&folder.join("a.wav"), 8192);
    wav(&folder.join("b.wav"), 4096);
    // A file in the folder that is not audio, for the test whose mix must fail.
    if second == "broken.wav" {
        std::fs::write(folder.join(second), b"not audio").unwrap();
    }
    let document = Document::read(&map).unwrap();
    let mut hits = document.composer.hitsounds().clone();
    hits.set_moment_state(dawsu_hitsounding::MomentId(0), 80, [(SampleIdentity::File("a.wav".into()), 80), (SampleIdentity::File(second.into()), 40)]);
    let tail = hits.moments().iter().position(|m| matches!(m.place(), dawsu_hitsounding::Place::SliderNode { node: 1, .. })).unwrap();
    hits.add_hit(dawsu_hitsounding::MomentId(tail), skin(SampleSet::Soft, Hitsound::Clap));
    hits.add_hit(dawsu_hitsounding::MomentId(tail), skin(SampleSet::Drum, Hitsound::Clap));
    let project = project::Project::load(&scratch.path("projects"), None, &document.path).unwrap();
    (document, hits, project)
}

fn prepare(
    scratch: &Scratch,
    document: &Document,
    hits: &Hitsounds,
    hs: bool,
    project: Option<&project::Project>,
    diagnostics: &mut Vec<OutputProblem>,
) -> Result<PreparedSave, String> {
    prepare_save(
        PrepareSaveInput {
            file: document.compile_base.clone(),
            hits,
            written: &document.written,
            expected: document.file.original_bytes().to_vec(),
            path: &document.path,
            backups: scratch.path("backups"),
            hs,
            owned: &BTreeSet::new(),
            defaults: Path::new(""),
            pending: &document.pending,
            project,
            review: false,
            clean_redundant_greenlines: false,
            silent_hitnormals: Default::default(),
            beat_divisor_override: None,
        },
        &|| false,
        diagnostics,
        &mut |_, _| {},
    )
}

/// Under a timing line with custom index 2, a circle cannot ask for the skin's index 0 on its own
/// line: it needs a green line of its own.
const INDEXED_MAP: &[u8] =
    b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\n\r\n[TimingPoints]\r\n0,500,4,2,2,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";
/// [`INDEXED_MAP`] with a green line at 3005 ms, where a circle at 3000 ms is read: it has no room for a green line of
/// its own (ADR 0042 point 4), so Save leaves index 0 there out.
const LEFT_OUT_INDEXED_MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\n\r\n[TimingPoints]\r\n0,500,4,2,2,70,1,0\r\n3005,-100,4,2,2,70,0,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";

fn record_json(app: &Application) -> serde_json::Value {
    serde_json::to_value(stored(app).unwritten).unwrap()
}

fn tail_hits(app: &Application) -> Vec<(SampleIdentity, i32)> {
    let hits = app.document().unwrap().composer.hitsounds();
    let tail = hits.moment(tail_id(hits));
    tail.hits().map(|lane| (lane.clone(), tail.hit_volume(lane))).collect()
}

/// Saves with the tail left out, edits on, and restores a recovery copy taken then. With
/// `reopened`, the map is opened again between the Save and the edit.
fn restore_after_partial_save(scratch: &Scratch, reopened: bool) -> (Application, Vec<(SampleIdentity, i32)>) {
    let (mut app, map) = open_left_out_fixture(scratch, true);
    app.shell.data_root = scratch.path("data");
    let drawn = tail_hits(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    if reopened {
        app = reopen(&app, &map);
        app.shell.data_root = scratch.path("data");
    }
    app.doc_session.document.as_mut().unwrap().composer.apply("Later edit", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 33));
    (restored_copy(&mut app), drawn)
}

/// Writes a recovery copy of the open map and restores it in a second app with the same folders.
fn restored_copy(app: &mut Application) -> Application {
    app.poll();
    let offer = app.write_recovery_copy().unwrap().unwrap();
    let mut restored = Application::create(Preferences::default(), false, None, None, false, app.shell.data_root.clone());
    restored.doc_session.project_root = app.doc_session.project_root.clone();
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    restored
}

/// The map as a new app opens it, with the projects of an earlier one.
fn cold(scratch: &Scratch, path: &Path) -> Application {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.to_path_buf());
    app
}

const TONE: &[u8] = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40";

fn hitnormal(index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: dawsu_foundation::CustomIndex::new(index) }
}

/// The project fixture with two new hitnormal layers, 2 and 3, both pending.
fn two_layers(scratch: &Scratch, project: bool) -> (Application, PathBuf, PathBuf) {
    two_layers_in(scratch, project, None)
}

/// With `data_root`, the session keeps its data apart from the shared headless folder.
fn two_layers_in(scratch: &Scratch, project: bool, data_root: Option<PathBuf>) -> (Application, PathBuf, PathBuf) {
    let folder = scratch.path("mapset");
    let defaults = scratch.path("skin");
    for directory in [&folder, &defaults] {
        std::fs::create_dir_all(directory).unwrap();
    }
    let map = folder.join("test.osu");
    let text = include_str!("../../../project-fixture.osu").replace("Title:", "Artist:Artist\nCreator:Mapper\nTitle:");
    std::fs::write(&map, text).unwrap();
    for name in ["normal-hitnormal.wav", "normal-hitclap.wav"] {
        std::fs::write(defaults.join(name), TONE).unwrap();
    }
    let mut app = Application::headless();
    if let Some(data_root) = data_root {
        app.shell.data_root = data_root;
    }
    if project {
        app.doc_session.project_root = Some(scratch.path("projects"));
    }
    app.shell.preferences.default_samples = defaults;
    open(&mut app, map.clone());
    app.editor_view.active_lane = app.document().unwrap().composer.lanes.iter().position(|lane| lane == &hitnormal(0)).unwrap();
    app.command("addNumberedLayer");
    app.command("addNumberedLayer");
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    let pending = &app.document().unwrap().pending;
    assert!(pending.get("normal-hitnormal2.wav").is_some() && pending.get("normal-hitnormal3.wav").is_some());
    (app, map, folder)
}

#[allow(clippy::disallowed_methods)]
fn mapset(folder: &Path) -> Vec<String> {
    dawsu_osu_format::list_folder(folder).unwrap()
}

/// Layer 2 alone plays on the circle; layer 3 stays unused.
fn use_layer_2(app: &mut Application) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Use layer 2", |hits| {
        let circle = dawsu_hitsounding::MomentId(0);
        for lane in hits.moment(circle).hits().cloned().collect::<Vec<_>>() {
            hits.remove_hit(circle, &lane);
        }
        hits.add_hit(circle, hitnormal(2));
    });
}

fn claims(app: &Application, folder: &Path) -> Vec<String> {
    let dir = app.shell.data_root.join("pending-names").join(pending::mapset_key(&folder.canonicalize().unwrap()));
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| entries.flatten().filter(|entry| entry.path().is_file()).map(|entry| entry.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

fn ledger(app: &Application) -> Vec<String> {
    app.document().unwrap().pending.ledger().unwrap().entries().unwrap().into_iter().map(|file| file.name).collect()
}

fn back_to_skin(app: &mut Application) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Back to the skin", |hits| {
        let circle = dawsu_hitsounding::MomentId(0);
        hits.remove_hit(circle, &hitnormal(2));
        hits.add_hit(circle, hitnormal(0));
    });
}

/// Layer 2 joins the skin's hitnormal at another volume: the `.osu` plays a mix, and the
/// layer's file, which a hit still plays, leaves the mapset at the next Save.
fn mix_with_skin(app: &mut Application) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Mix", |hits| {
        hits.add_hit(dawsu_hitsounding::MomentId(0), hitnormal(0));
        hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &hitnormal(2), 40);
    });
}

/// A file dawsu! wrote that nothing plays, on the ledger: the next cleanup takes it out.
fn unused_file(app: &Application, folder: &Path) -> (Vec<u8>, String) {
    let mut bytes = TONE.to_vec();
    *bytes.last_mut().unwrap() = 0x61;
    std::fs::write(folder.join("normal-hitclap7.wav"), &bytes).unwrap();
    let sha256 = dawsu_foundation::digest::sha256_hex(&bytes);
    app.document().unwrap().pending.ledger().unwrap().add(&[pending::PendingSample { name: "normal-hitclap7.wav".into(), sha256: sha256.clone() }]).unwrap();
    (bytes, sha256)
}

/// Polls until the cleanup job is done.
fn finish_sweep(app: &mut Application) {
    until(app, "the cleanup", |app| app.jobs.sweep.is_none());
}
