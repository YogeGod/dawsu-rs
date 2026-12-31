use super::tests::attach_mock;
use crate::Application;
use crate::vst3::{self, VelocityExportMode, Vst3DrumExportPlan};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::MomentId;
use dawsu_test_support::Scratch;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAP: &[u8] =
    b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n";

fn lane(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
}

fn wait(app: &mut Application) {
    crate::tests::wait(app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

fn open(scratch: &Scratch, map: &Path) -> Application {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    crate::tests::open(&mut app, map);
    app
}

/// Opens a copied map whose three notes are Kick (drum-hitnormal, volumes 40 and 90 when
/// `layered`, else 40 and 40) and Kick + Snare (soft-hitclap), with a mock Drum VST3 routed to both.
fn kick_and_snare(scratch: &Scratch, layered: bool, existing: &[(&str, &[u8])]) -> (Application, PathBuf) {
    let mapset = scratch.path("mapset");
    std::fs::create_dir_all(&mapset).unwrap();
    std::fs::write(mapset.join("Map.osu"), MAP).unwrap();
    for (name, bytes) in existing {
        std::fs::write(mapset.join(name), bytes).unwrap();
    }
    let mut app = open(scratch, &mapset.join("Map.osu"));
    let normal = lane(SampleSet::Normal, Hitsound::Normal, 0);
    let kick = lane(SampleSet::Drum, Hitsound::Normal, 0);
    let snare = lane(SampleSet::Soft, Hitsound::Clap, 0);
    let doc = app.doc_session.document.as_mut().unwrap();
    doc.composer.apply("Drum rows", |hits| {
        for (m, target, volume) in [(0, &kick, 40), (1, &kick, if layered { 90 } else { 40 }), (2, &kick, 40), (2, &snare, 40)] {
            hits.remove_hit(MomentId(m), &normal);
            hits.add_hit_with_volume(MomentId(m), target.clone(), volume);
        }
    });
    attach_mock(&mut app, HashMap::from([(kick, 36), (snare, 38)]), &[]);
    (app, mapset)
}

fn bounce(app: &mut Application) -> Vst3DrumExportPlan {
    let mode = VelocityExportMode::Tiered { max_interval: 20 };
    let (plan, _) = app
        .render_drum_vst_to_wavs_with(mode, |_, _, plan, dir| {
            vst3::execute_vst3_drum_export_with_options(plan, dir, 44_100, true, None, |events, raw_path, _opts| {
                let note = events.iter().find(|e| e.status & 0xf0 == 0x90).unwrap();
                let raw: Vec<u8> = [f32::from(note.data1) / 128., f32::from(note.data2) / 128., 0.25, -0.25].iter().flat_map(|s| s.to_le_bytes()).collect();
                std::fs::write(raw_path, raw).unwrap();
                Ok(false)
            })
            .map_err(|e| e.to_string())
        })
        .unwrap();
    plan
}

fn save(app: &mut Application, backups: PathBuf) {
    app.save_with_backups(backups);
    wait(app);
    if app.save_problem_review() {
        app.answer_save_review(true);
        wait(app);
    }
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

fn assert_on(app: &Application, moment: usize, lane: &SampleIdentity) {
    let hits = app.document().unwrap().composer.hitsounds();
    assert!(hits.moment(MomentId(moment)).has_hit(lane), "moment {moment} is not on {lane:?}");
}

#[test]
fn kick_and_snare_bounce_into_drum_hitnormal_and_soft_hitclap() {
    let scratch = Scratch::new("drum-bounce-osu-names");
    let (mut app, mapset) = kick_and_snare(&scratch, false, &[]);
    let plan = bounce(&mut app);
    let mut files: Vec<&str> = plan.jobs.iter().map(|j| j.filename.as_str()).collect();
    files.sort_unstable();
    assert_eq!(files, ["drum-hitnormal.wav", "soft-hitclap.wav"]);
    assert!(!mapset.join("drum-hitnormal.wav").exists(), "nothing is written before Save");

    let kick_file = lane(SampleSet::Drum, Hitsound::Normal, 1);
    let snare_file = lane(SampleSet::Soft, Hitsound::Clap, 1);
    for (moment, lane) in [(0, &kick_file), (1, &kick_file), (2, &kick_file), (2, &snare_file)] {
        assert_on(&app, moment, lane);
    }
    assert!(app.clip_for_lane(&kick_file).is_some(), "the note plays the bounced file");
    assert!(app.shell.status.contains("Files: soft-hitclap.wav (volume 40), drum-hitnormal.wav (volume 40)."), "{}", app.shell.status);

    save(&mut app, scratch.path("backups"));
    assert!(mapset.join("drum-hitnormal.wav").is_file());
    assert!(mapset.join("soft-hitclap.wav").is_file(), "{:?}", std::fs::read_dir(&mapset).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>());
    // The saved notes point at the files: opened again, they sit on custom index 1.
    let reopened = open(&scratch, &mapset.join("Map.osu"));
    for (moment, lane) in [(0, &kick_file), (1, &kick_file), (2, &kick_file), (2, &snare_file)] {
        assert_on(&reopened, moment, lane);
    }
}

#[test]
fn velocity_layers_take_their_own_index_and_existing_files_are_never_replaced() {
    let scratch = Scratch::new("drum-bounce-osu-layers");
    let existing: &[u8] = b"KNOWN_MAPSET_WAV_BYTES";
    let (mut app, mapset) = kick_and_snare(&scratch, true, &[("drum-hitnormal.wav", existing)]);
    let (_, names) = app.plan_drum_vst_render_with_osu_names(VelocityExportMode::Tiered { max_interval: 20 }).unwrap();
    let first = names.iter().find(|n| n.lane == "drum-hitnormal").unwrap();
    assert_eq!(first.skipped, ["drum-hitnormal.wav"], "the mapset file is passed over");

    bounce(&mut app);
    assert_on(&app, 0, &lane(SampleSet::Drum, Hitsound::Normal, 2));
    assert_on(&app, 1, &lane(SampleSet::Drum, Hitsound::Normal, 3));
    assert!(app.shell.status.contains("drum-hitnormal2.wav (volume 40), drum-hitnormal3.wav (volume 90)"), "{}", app.shell.status);
    save(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(mapset.join("drum-hitnormal.wav")).unwrap(), existing);
    assert!(mapset.join("drum-hitnormal2.wav").is_file() && mapset.join("drum-hitnormal3.wav").is_file());
}

#[test]
fn layered_conversion_keeps_a_free_snare_when_the_matching_index_is_taken_or_used_solo() {
    for solo in [true, false] {
        let scratch = Scratch::new("occupied-layer");
        let mut existing: Vec<(&str, &[u8])> = vec![("drum-hitnormal.wav", b"kick")];
        if !solo {
            existing.push(("soft-hitclap2.ogg", b"taken"));
        }
        let (mut app, _) = kick_and_snare(&scratch, true, &existing);
        if solo {
            app.doc_session.document.as_mut().unwrap().composer.apply("Solo snare", |h| {
                h.remove_hit(MomentId(1), &lane(SampleSet::Drum, Hitsound::Normal, 0));
                h.add_hit_with_volume(MomentId(1), lane(SampleSet::Soft, Hitsound::Clap, 0), 40);
            });
        }
        let (plan, _) = app.plan_drum_vst_render_with_sources(VelocityExportMode::Tiered { max_interval: 20 }).unwrap();
        assert!(plan.jobs.iter().any(|j| j.filename == "soft-hitclap.wav"), "{plan:?}");
    }
}

#[test]
fn occupied_conversion_review_matches_staged_files_and_protects_sibling_slots() {
    use crate::bounce_plan::BounceAudioFormat;
    use std::collections::BTreeMap;
    let scratch = Scratch::new("occupied-conversion-review");
    let sibling = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,3:0:2:0:\n";
    let original = b"occupied";
    let (mut app, root) = kick_and_snare(&scratch, true, &[("drum-hitnormal.wav", original), ("Sibling.osu", sibling)]);
    let mode = VelocityExportMode::Tiered { max_interval: 20 };
    let review = || app.review_drum_conversion(mode, BounceAudioFormat::Wav16, false, false).unwrap().recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    let checked = review();
    assert_eq!(checked.rows(), review().rows());
    assert_eq!(checked.rows().len(), 3);
    assert!(app.document().unwrap().pending.is_empty());
    assert!(checked.rows().iter().all(|r| r["filename"] != "drum-hitnormal2.wav"), "sibling slot claimed: {:?}", checked.rows());
    assert!(checked.rows().iter().any(|r| r["siblings"][0] == "Sibling.osu"));
    let plan = bounce(&mut app);
    let staged: BTreeMap<_, _> = app.document().unwrap().pending.files().map(|f| (f.name.clone(), std::fs::read(&f.path).unwrap())).collect();
    assert_eq!(staged.len(), checked.rows().len());
    assert_eq!(staged.values().collect::<std::collections::BTreeSet<_>>().len(), 3);
    assert!(staged.contains_key("soft-hitclap3.wav"));
    for (row, job) in checked.rows().iter().zip(&plan.jobs) {
        assert_eq!(row["filename"], job.filename);
        assert_eq!(row["pitch"], job.pitch);
        assert_eq!(row["velocity"], job.midi_velocity);
        assert_eq!(row["usageCount"], job.hit_count);
        assert!(staged.contains_key(&job.filename));
        assert!(!root.join(&job.filename).exists());
    }
    save(&mut app, scratch.path("backups"));
    assert_eq!(std::fs::read(root.join("drum-hitnormal.wav")).unwrap(), original);
    assert_eq!(std::fs::read(root.join("Sibling.osu")).unwrap(), sibling);
    assert!(!root.join("drum-hitnormal2.wav").exists());
    let wavs = || {
        std::fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "wav"))
            .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()))
            .collect::<BTreeMap<_, _>>()
    };
    let first = wavs();
    assert_eq!(first.len(), 4);
    let map = root.join("Map.osu");
    let saved = std::fs::read(&map).unwrap();
    save(&mut app, scratch.path("backups"));
    assert_eq!(wavs(), first);
    assert_eq!(std::fs::read(&map).unwrap(), saved);
    let mut reopened = open(&scratch, &map);
    let mut routes = HashMap::new();
    for hit in &plan.assignments {
        let slot = dawsu_hitsounding::rules::read_sample_file_name(&hit.filename).unwrap();
        let moment = reopened.document().unwrap().composer.hitsounds().moments().iter().find(|m| m.time().ms() == hit.time_ms).unwrap();
        assert!(moment.has_hit(&slot), "{slot:?} at {}", hit.time_ms);
        assert_eq!(moment.hit_volume(&slot), i32::from(hit.original_volume));
        routes.insert(slot, hit.pitch);
    }
    attach_mock(&mut reopened, routes, &[]);
    let repeated = bounce(&mut reopened);
    let files = |plan: &Vst3DrumExportPlan| plan.jobs.iter().map(|j| (j.pitch, j.midi_velocity, j.filename.clone())).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(files(&repeated), files(&plan));
    assert!(reopened.document().unwrap().pending.is_empty());
    save(&mut reopened, scratch.path("backups"));
    assert_eq!(wavs(), first);
    assert_eq!(std::fs::read(root.join("Sibling.osu")).unwrap(), sibling);
    assert_eq!(std::fs::read(&map).unwrap(), saved);
    // Same length, different audio on the independent kick layer.
    let changed = root.join("drum-hitnormal4.wav");
    let mut replacement = first["drum-hitnormal4.wav"].clone();
    *replacement.last_mut().unwrap() ^= 1;
    std::fs::write(&changed, &replacement).unwrap();
    let revised = bounce(&mut reopened);
    assert_eq!(reopened.document().unwrap().pending.files().count(), 1);
    assert_eq!(files(&revised).intersection(&files(&plan)).count(), 2);
    assert_eq!(std::fs::read(&changed).unwrap(), replacement);
    for (name, bytes) in staged {
        if name == "drum-hitnormal4.wav" {
            continue;
        }
        assert_eq!(std::fs::read(root.join(&name)).unwrap_or_else(|e| panic!("{name}: {e}")), bytes);
    }
}
