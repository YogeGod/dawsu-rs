//! Cycle range only: Export changes the hits from the left marker up to the right one, and nothing
//! before or after them. The next Export of the whole song knows what the mapper changed there.

use super::left_out_tests::{SKIN, Set, difficulty, line, set};
use super::*;
use crate::app_state::JobResult;
use crate::export::{last_export, volume_curves};
use dawsu_foundation::safe_write::write_new;
use dawsu_hitsounding::volume_envelope::{CurveKind, VolumeEnvelope, VolumePoint};

const PLAIN: [&str; 3] = ["100,100,1000,1,0,0:0:0:0:", "100,100,2000,1,0,0:0:0:0:", "100,100,3000,1,0,0:0:0:0:"];
const CLAPS: [&str; 3] = ["256,192,1000,1,8,0:0:0:0:", "256,192,2000,1,8,0:0:0:0:", "256,192,3000,1,8,0:0:0:0:"];
const TIMES: [u32; 3] = [1000, 2000, 3000];
/// The hit at 2000 is in it, and the one at 3000 belongs to the next section.
const MIDDLE: (f64, f64) = (2000.0, 3000.0);
const MODES: [ExportWriteMode; 3] = [ExportWriteMode::Direct, ExportWriteMode::HitsoundOnly, ExportWriteMode::Osz];

fn one(name: &str, easy: &[&str]) -> Set {
    set(name, &difficulty(0, "HS", SKIN, &CLAPS), &[("easy", difficulty(0, "Easy", SKIN, easy))], &[])
}

/// The markers at `range`, with loop playback off, and Export of that range.
fn section(set: &mut Set, range: (f64, f64)) -> ExportOptions {
    set.app.set_locators(range.0, range.1, false);
    ranged(&set.targets, range)
}

fn ranged(targets: &[PathBuf], range: (f64, f64)) -> ExportOptions {
    ExportOptions { targets: targets.to_vec(), copy: CopyOptions { range: Some(range), ..CopyOptions::default() }, ..ExportOptions::default() }
}

fn export(set: &mut Set, options: ExportOptions) {
    let id = set.preview_with(options);
    set.plan();
    set.write(id);
}

fn export_section(set: &mut Set, range: (f64, f64)) {
    let options = section(set, range);
    export(set, options);
}

fn export_song(set: &mut Set) {
    let id = set.preview();
    set.plan();
    set.write(id);
}

/// The type field of the three hits: 8 for a clap.
fn sounds(set: &Set, target: usize) -> [String; 3] {
    let text = set.text(target);
    TIMES.map(|ms| line(&text, &format!("100,100,{ms},")).split(',').nth(4).unwrap().to_owned())
}

/// The mapper gives the hit at `ms` another type in osu!.
fn edit_hit(set: &Set, ms: u32, sound: u32) {
    let text = set.text(0);
    let hit = line(&text, &format!("100,100,{ms},"));
    let mut fields: Vec<String> = hit.split(',').map(str::to_owned).collect();
    fields[4] = sound.to_string();
    write_new(&set.targets[0], text.replace(hit, &fields.join(",")).as_bytes()).unwrap();
}

fn kept(set: &Set) -> Vec<f64> {
    set.plan().own[0].kept.iter().map(|change| change.time.ms()).collect()
}

fn record(set: &Set) -> PathBuf {
    last_export::path(&set.app.shell.data_root, &set.targets[0]).unwrap()
}

fn error(set: &Set) -> &str {
    let status = set.app.export_status();
    assert!(status.preview.is_none() && !status.running && !status.waiting);
    status.error.expect("why it stopped")
}

/// The files directly in the mapset, without the data folder that most of these tests have there.
fn mapset_files(set: &Set) -> BTreeMap<String, Vec<u8>> {
    folder(set.targets[0].parent().unwrap())
}

fn folder(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let files = std::fs::read_dir(root).unwrap().flatten().filter(|entry| entry.file_type().unwrap().is_file());
    files.map(|entry| (entry.file_name().to_string_lossy().into_owned(), std::fs::read(entry.path()).unwrap())).collect()
}

fn files_below(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    entries.flatten().flat_map(|entry| if entry.path().is_dir() { files_below(&entry.path()) } else { vec![entry.path()] }).collect()
}

#[test]
fn a_section_changes_only_its_hits_and_sections_add_up_to_the_whole_song() {
    let source = difficulty(0, "HS", SKIN, &CLAPS);
    let targets = ["Easy", "Hard", "Insane"].map(|name| (name, difficulty(0, name, SKIN, &PLAIN)));
    let mut set = set("cycle-two-of-three", &source, &targets, &[]);
    let before = [0, 1, 2].map(|target| set.text(target));
    let unused = set.scratch.path("unused-drum.wav");
    let data = b"unrelated sample";
    write_new(&unused, data).unwrap();
    let ledger = set.app.document().unwrap().pending.ledger().unwrap();
    ledger.add(&[crate::pending::PendingSample { name: "unused-drum.wav".into(), sha256: dawsu_foundation::digest::sha256_hex(data) }]).unwrap();
    set.app.set_locators(MIDDLE.0, MIDDLE.1, false);
    let options = ranged(&set.targets[..2], MIDDLE);
    export(&mut set, options);
    for (target, before) in before[..2].iter().enumerate() {
        assert_eq!(sounds(&set, target), ["0", "8", "0"]);
        for ms in [1000, 3000] {
            let hit = format!("100,100,{ms},");
            assert_eq!(line(&set.text(target), &hit), line(before, &hit), "byte for byte");
        }
    }
    assert_eq!(set.text(2), before[2], "a difficulty that is switched off");
    let backups: Vec<_> = files_below(&set.app.backups_folder()).into_iter().map(|path| std::fs::read(path).unwrap()).collect();
    assert!(before[..2].iter().all(|text| backups.iter().any(|backup| backup == text.as_bytes())), "the maps as they were");
    assert!(unused.exists(), "a partial export must not sweep unrelated files");

    let mut whole = one("cycle-whole", &PLAIN);
    export_song(&mut whole);
    let mut set = one("cycle-sections", &PLAIN);
    for (range, expected) in [((0.0, 1500.0), ["8", "0", "0"]), ((2500.0, 4000.0), ["8", "0", "8"])] {
        export_section(&mut set, range);
        assert_eq!(sounds(&set, 0), expected);
        let once = set.text(0);
        export_section(&mut set, range);
        assert_eq!(set.text(0), once);
        assert!(set.app.status().starts_with("Nothing new to export."), "{}", set.app.status());
    }
    export_section(&mut set, MIDDLE);
    assert_eq!(sounds(&set, 0), sounds(&whole, 0));
}

#[test]
fn the_section_is_for_one_export_and_leaves_the_kept_choices_alone() {
    let mut set = one("cycle-choices", &PLAIN);
    set.preview();
    let choices = set.app.document().unwrap().export_choices().cloned();
    assert!(choices.is_some());
    let options = ExportOptions {
        slider_audio: true,
        take_over_samples: true,
        tick_policy: TickPolicy::Render,
        write_mode: ExportWriteMode::HitsoundOnly,
        ..section(&mut set, MIDDLE)
    };
    let copy = CopyOptions { leniency: 1.0, copy_volumes: false, ..options.copy.clone() };
    set.preview_with(ExportOptions { copy, ..options });
    set.plan();
    assert_eq!(set.app.document().unwrap().export_choices().cloned(), choices);
    let used = &set.app.export_status().preview.unwrap().options;
    assert!(!used.slider_audio && !used.take_over_samples && !used.auto_cleanup_stale && !used.apply_volume_envelope);
    assert_eq!(used.tick_policy, TickPolicy::Ignore);
    assert_eq!(set.app.export_status().preview.unwrap().stale_archive_bytes, 0);

    let mut fresh = one("cycle-choices-none", &PLAIN);
    fresh.app.doc_session.document.as_mut().unwrap().export_choices = None;
    let options = section(&mut fresh, MIDDLE);
    fresh.preview_with(options);
    assert!(fresh.app.document().unwrap().export_choices().is_none(), "a section is no choice to keep");
}

/// Never the whole song instead.
#[test]
fn a_range_that_cannot_be_exported_is_refused_and_ends_the_check_before_it() {
    let mut set = one("cycle-refused", &PLAIN);
    let targets = set.targets.clone();
    let before = mapset_files(&set);
    let none: &[PathBuf] = &[];
    let cases = [
        ((3000.0, 2000.0), (3000.0, 2000.0), targets.as_slice(), false, "left to right"),
        ((2000.0, 2009.0), (2000.0, 2009.0), &targets, false, "left to right"),
        ((-5.0, 2000.0), (-5.0, 2000.0), &targets, false, "left to right"),
        ((f64::NAN, 2000.0), (f64::NAN, 2000.0), &targets, false, "left to right"),
        ((0.0, f64::INFINITY), (0.0, f64::INFINITY), &targets, false, "left to right"),
        ((2000.0, 3000.5), MIDDLE, &targets, false, "range changed"),
        ((1200.0, 1800.0), (1200.0, 1800.0), &targets, false, "no hits"),
        (MIDDLE, MIDDLE, none, false, "at least one difficulty"),
        (MIDDLE, MIDDLE, &targets, true, "new hitsound difficulty"),
    ];
    for (markers, range, targets, base, why) in cases {
        set.app.set_locators(2000.0, 3000.0, false);
        let first = ranged(&set.targets, MIDDLE);
        set.preview_with(first);
        assert!(set.app.export_status().preview.is_some());
        set.app.set_locators(markers.0, markers.1, false);
        let refused = set.app.request_export_preview(ExportOptions { base, ..ranged(targets, range) }).unwrap_err();
        assert!(refused.contains(why), "{refused}");
        assert_eq!(error(&set), refused);
    }
    assert_eq!(mapset_files(&set), before);

    // A marker a hair beside a hit counts as on it.
    let options = section(&mut set, (2000.0000001, 2999.0));
    assert!(set.app.check_range(&options).is_ok());
    let options = section(&mut set, (1001.0, 2000.0000001));
    assert!(set.app.check_range(&options).is_err());
}

#[test]
fn moved_markers_end_a_finished_check_and_loop_playback_does_not() {
    let mut set = one("cycle-moved", &PLAIN);
    let before = set.text(0);
    let options = section(&mut set, MIDDLE);
    let id = set.preview_with(options);
    set.app.set_cycle(true);
    assert!(!set.app.export_status().stale);
    set.app.set_locators(1999.0, 3000.0, true);
    assert!(set.app.export_status().stale);
    assert!(set.app.run_export(id).unwrap_err().contains("range changed"));
    assert!(set.app.export_target_cues(&set.targets[0]).is_err());
    assert_eq!(set.text(0), before);
    // The whole song does not depend on the markers.
    set.preview();
    set.app.set_locators(5.0, 500.0, false);
    assert!(!set.app.export_status().stale);

    // The saved markers come back when the song is decoded, which can be long after the open.
    let mut set = one("cycle-late-song", &PLAIN);
    let options = section(&mut set, MIDDLE);
    let id = set.preview_with(options);
    set.app.editor_view.pending_locators = Some((MIDDLE, (1000.0, Some(2500.0), false)));
    let generation = set.app.jobs.song_generation;
    set.app.apply_song_job_result(JobResult::SongReady { generation, song: None, waveform: Vec::new(), levels: None, warning: None });
    assert_eq!((set.app.locator_left(), set.app.locator_right()), (1000.0, 2500.0));
    assert!(set.app.export_status().stale && set.app.run_export(id).is_err());
}

#[test]
fn a_check_that_waits_or_runs_stops_when_the_markers_move_or_the_section_empties() {
    let mut set = one("cycle-moved-pending", &PLAIN);
    for waits in [true, false] {
        let options = section(&mut set, MIDDLE);
        set.app.jobs.busy = waits;
        set.app.request_export_preview(options).unwrap();
        assert_eq!((set.app.export_status().waiting, set.app.export_status().running), (waits, !waits));
        set.app.set_locators(1000.0, 3000.0, false);
        set.app.jobs.busy = false;
        assert!(error(&set).contains("range changed"));
        wait_preview(&mut set.app);
        assert!(error(&set).contains("range changed"));
    }

    // Edits while the check waits can take away the last hit of the section.
    let mut set = one("cycle-emptied", &PLAIN);
    let options = section(&mut set, MIDDLE);
    set.app.jobs.busy = true;
    set.app.request_export_preview(options).unwrap();
    set.app.doc_session.document.as_mut().unwrap().composer.apply("Clear", |hits| hits.set_moment_state(dawsu_hitsounding::MomentId(1), 70, []));
    set.app.jobs.busy = false;
    wait_preview(&mut set.app);
    assert!(error(&set).contains("no hits"));
}

#[test]
fn a_change_of_the_mapper_outside_the_section_is_remembered_and_not_counted() {
    let mut set = one("cycle-own", &PLAIN);
    export_song(&mut set);
    for ms in TIMES {
        edit_hit(&set, ms, 0);
    }
    let changed = set.text(0);
    let options = section(&mut set, MIDDLE);
    let id = set.preview_with(options);
    assert_eq!(kept(&set), [2000.0]);
    set.write(id);
    assert_eq!(set.text(0), changed, "byte for byte");
    set.preview();
    assert_eq!(kept(&set), [1000.0, 2000.0, 3000.0]);

    // The export gets the hit in the section, whether the mapper gives it that one or all of them.
    let easy = set.targets[0].clone();
    let options = section(&mut set, MIDDLE);
    export(&mut set, ExportOptions { own: OwnChoices { drop_all: BTreeSet::from([easy]), ..OwnChoices::default() }, ..options });
    assert_eq!(sounds(&set, 0), ["0", "8", "0"]);
    set.preview();
    assert_eq!(kept(&set), [1000.0, 3000.0]);
    export_song(&mut set);
    assert_eq!(sounds(&set, 0), ["0", "8", "0"]);
}

/// Without a record nothing tells what is the mapper's, and a section must not make it look known.
#[test]
fn a_section_without_a_readable_record_leaves_the_question_for_the_whole_song() {
    let own = ["100,100,1000,1,4,0:0:0:0:", "100,100,2000,1,2,0:0:0:0:", "100,100,3000,1,4,0:0:0:0:"];
    let mut set = one("cycle-first", &own);
    for _ in 0..2 {
        let options = section(&mut set, MIDDLE);
        let id = set.preview_with(options);
        assert_eq!((set.plan().own[0].unknown, kept(&set)), (1, vec![]), "only the hit in the section");
        set.write(id);
        assert_eq!(sounds(&set, 0), ["4", "8", "4"]);
        assert!(!record(&set).exists());
    }
    set.preview();
    assert_eq!(set.plan().own[0].unknown, 3);

    let easy = set.targets[0].clone();
    edit_hit(&set, 2000, 2);
    let options = section(&mut set, MIDDLE);
    let keep = OwnChoices { keep_all: BTreeSet::from([easy]), ..OwnChoices::default() };
    set.preview_with(ExportOptions { own: keep, ..options });
    assert_eq!(kept(&set), [2000.0]);

    // A record that cannot be read stays as it is.
    let mut set = one("cycle-damaged", &PLAIN);
    export_song(&mut set);
    write_new(&record(&set), b"{\"version\":1").unwrap();
    edit_hit(&set, 1000, 4);
    export_section(&mut set, MIDDLE);
    assert_eq!(std::fs::read(record(&set)).unwrap(), b"{\"version\":1");
    set.preview();
    assert_eq!(set.plan().own[0].unknown, 3);
}

#[test]
fn a_failed_section_puts_the_map_and_the_record_back() {
    let mut set = one("cycle-failed", &PLAIN);
    export_song(&mut set);
    edit_hit(&set, 1000, 4);
    edit_hit(&set, 2000, 0);
    let easy = set.targets[0].clone();
    let before = (set.text(0), std::fs::read(record(&set)).unwrap());
    let options = section(&mut set, MIDDLE);
    let id = set.preview_with(ExportOptions { own: OwnChoices { drop_all: BTreeSet::from([easy]), ..OwnChoices::default() }, ..options });
    set.plan();
    write_new(&set.app.shell.data_root.join("fail-manifest-commit"), b"").unwrap();
    set.app.run_export(id).unwrap();
    wait_main(&mut set.app);
    assert!(set.app.export_status().write_error.is_some());
    assert_eq!((set.text(0), std::fs::read(record(&set)).unwrap()), before);
}

/// Volume curves, tick sounds, green lines nobody needs and the clean-up all belong to the whole song.
#[test]
fn nothing_that_works_on_the_whole_map_runs_for_a_section() {
    let timing = "0,500,4,2,0,70,1,0\n500,-100,4,2,0,70,0,0\n3500,-100,4,2,0,70,0,0";
    let slider = "100,100,4000,2,0,L|300:100,1,200";
    let easy = difficulty(0, "Easy", timing, &[PLAIN[0], PLAIN[1], PLAIN[2], slider]);
    let mut source = CLAPS.to_vec();
    source.push("256,192,4500,1,8,0:0:0:0:");
    let mut set = set("cycle-whole-map", &difficulty(0, "HS", SKIN, &source), &[("easy", easy.clone())], &["dawsu-mix-old.wav"]);
    let root = set.targets[0].parent().unwrap().to_path_buf();
    let old = std::fs::read(root.join("dawsu-mix-old.wav")).unwrap();
    let manifest = export_manifest::ExportOwnershipManifest {
        version: export_manifest::MANIFEST_VERSION,
        owned_samples: BTreeMap::from([("dawsu-mix-old.wav".into(), dawsu_foundation::digest::sha256_hex(&old))]),
        ..Default::default()
    };
    export_manifest::save_manifest(&set.app.shell.data_root, &root, &manifest).unwrap();
    let curve = VolumeEnvelope::new(vec![VolumePoint { time_ms: 0, volume: 50, curve: CurveKind::Step }]);
    set.app.shared_base_set_volume_envelope(None, curve).unwrap();
    set.app.shell.preferences.clean_redundant_greenlines = true;
    let options = ExportOptions { tick_policy: TickPolicy::Render, take_over_samples: true, ..section(&mut set, MIDDLE) };
    let id = set.preview_with(options);
    let plan = set.plan();
    assert!(plan.tick_writes.is_empty() && plan.volume_notes.is_empty());
    assert!(!plan.details.iter().any(|line| line.contains("curve") || line.contains("tick") || line.contains("redundant")), "{:?}", plan.details);
    assert!(!plan.details.iter().any(|line| line.contains(volume_curves::SCALE_SKIPPED)));
    let cleanup = &set.app.export_status().preview.unwrap().stale_cleanup;
    assert!(cleanup.stale_mixes.is_empty() && cleanup.mapper_samples.is_empty());
    set.write(id);
    let text = set.text(0);
    assert_eq!(sounds(&set, 0), ["0", "8", "0"]);
    for kept in timing.lines().chain([PLAIN[0], PLAIN[2], slider]) {
        assert!(text.lines().any(|line| line == kept), "{kept} in {text}");
    }
    assert_eq!(set.app.export_status().cleanup.map(|report| report.summary()), None);
}

#[test]
fn a_folder_and_an_osz_get_the_whole_map_and_the_mapset_stays() {
    use dawsu_osu_format::{OszImport, OszLimits, import_osz};
    let elsewhere = Scratch::new("cycle-elsewhere");
    let mut direct = one("cycle-direct", &PLAIN);
    export_section(&mut direct, MIDDLE);
    let mut set = one("cycle-isolated", &PLAIN);
    let before = mapset_files(&set);
    let to_folder = elsewhere.path("only");
    let options = section(&mut set, MIDDLE);
    export(&mut set, ExportOptions { write_mode: ExportWriteMode::HitsoundOnly, hitsound_only_dir: Some(to_folder.clone()), ..options.clone() });
    assert_eq!(String::from_utf8(std::fs::read(to_folder.join("easy.osu")).unwrap()).unwrap(), direct.text(0));

    let id = set.preview_with(ExportOptions { write_mode: ExportWriteMode::Osz, ..options });
    set.plan();
    let archive = elsewhere.path("out.osz");
    set.app.run_export_osz(id, archive.clone()).unwrap();
    wait_main(&mut set.app);
    assert_eq!(set.app.export_status().write_error, None);
    let songs = elsewhere.path("songs");
    std::fs::create_dir_all(&songs).unwrap();
    let OszImport::Imported { folder: packed } = import_osz(&archive, &songs, OszLimits::default(), &|| false, &mut |_, _| {}).unwrap() else { panic!() };
    assert_eq!(String::from_utf8(std::fs::read(packed.join("easy.osu")).unwrap()).unwrap(), direct.text(0));
    assert_eq!(mapset_files(&set), before);
    assert!(!record(&set).exists() && !set.app.backups_folder().exists());
}

/// A sound replaced under its own name would change each hit that plays it, also after the section.
#[test]
fn a_replaced_sound_that_plays_outside_the_section_is_refused_wherever_it_goes() {
    let clap = |x: u32, ms: u32| format!("{x},100,{ms},1,8,2:2:2:0:");
    let numbered = |x: u32| TIMES.map(|ms| clap(x, ms));
    let (hs, easy) = (numbered(256), numbered(100));
    let texts = |hits: &[String; 3]| hits.iter().map(String::as_str).collect::<Vec<_>>().join("\n");
    for mode in MODES {
        for (source_outside, target_outside) in [(false, false), (false, true), (true, false)] {
            let outside = source_outside || target_outside;
            let hs = if source_outside { texts(&hs) } else { hs[1].clone() };
            let easy = if target_outside { texts(&easy) } else { [PLAIN[0], &easy[1], PLAIN[2]].join("\n") };
            let name = format!("cycle-shared-{mode:?}-{source_outside}-{target_outside}");
            let sounds = ["soft-hitclap2.wav", "soft-hitnormal2.wav"];
            let mut set = set(&name, &difficulty(0, "HS", SKIN, &[&hs]), &[("easy", difficulty(0, "Easy", SKIN, &[&easy]))], &sounds);
            let elsewhere = Scratch::new(&format!("{name}-to"));
            let new = dawsu_export::mixdown::encode_wav16(&[0.75; 4096]).unwrap();
            // The ledger gives the replacement its place in the mapset.
            set.app.doc_session.document.as_mut().unwrap().pending.replace_in_place("soft-hitclap2.wav", &new).unwrap();
            let before = mapset_files(&set);
            let options = section(&mut set, MIDDLE);
            let id = set.preview_with(ExportOptions { write_mode: mode, hitsound_only_dir: Some(elsewhere.path("only")), ..options });
            let status = set.app.export_status();
            if outside {
                assert!(status.preview.is_none(), "{mode:?}");
                assert!(status.error.is_some_and(|why| why.contains("soft-hitclap2")), "{mode:?}: {:?}", status.error);
            } else {
                assert_eq!(status.error, None, "{mode:?}");
                match mode {
                    ExportWriteMode::Osz => set.app.run_export_osz(id, elsewhere.path("out.osz")).unwrap(),
                    _ => set.app.run_export(id).unwrap(),
                };
                wait_main(&mut set.app);
                assert_eq!(set.app.export_status().write_error, None, "{mode:?}");
            }
            if outside || mode != ExportWriteMode::Direct {
                assert_eq!(mapset_files(&set), before, "{mode:?}");
            }
        }
    }
}

#[test]
fn a_section_in_a_project_goes_to_its_working_copy() {
    let scratch = Scratch::new("cycle-project");
    let mapset = scratch.path("Songs/1 A - B");
    std::fs::create_dir_all(&mapset).unwrap();
    std::fs::create_dir_all(scratch.path("Projects")).unwrap();
    write_new(&mapset.join("hs.osu"), difficulty(0, "HS", SKIN, &CLAPS).as_bytes()).unwrap();
    write_new(&mapset.join("easy.osu"), difficulty(0, "Easy", SKIN, &PLAIN).as_bytes()).unwrap();
    let before = folder(&mapset);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(mapset.join("hs.osu"));
    wait_main(&mut app);
    app.save_project_as(scratch.path("Projects/Song.dawsuhs"));
    poll_until(&mut app, "the project", |app| !app.is_mapset_busy() && !app.is_song_loading());
    assert!(app.project_file().is_some() && app.error().is_none(), "{:?}", app.error());
    let targets = app.export_targets();
    assert!(targets.len() == 1 && targets[0].parent() != Some(mapset.as_path()));
    app.set_locators(MIDDLE.0, MIDDLE.1, false);
    let mut set = Set { scratch, app, targets };
    let options = ranged(&set.targets, MIDDLE);
    export(&mut set, options);
    assert_eq!(sounds(&set, 0), ["0", "8", "0"]);
    assert!(set.app.project_unsaved());
    assert_eq!(folder(&mapset), before, "the map in osu! stays as it is");
}

/// The Save after an Export of a range writes the whole open difficulty, as Ctrl+S does.
#[test]
fn an_export_of_the_cycle_range_saves_the_open_difficulty_too() {
    let mut set = one("cycle-export-saves", &PLAIN);
    set.app.doc_session.document.as_mut().unwrap().composer.apply("Change volume", |hits| hits.set_volume(dawsu_hitsounding::MomentId(0), 40));
    let options = section(&mut set, MIDDLE);
    let id = set.preview_with(options);
    set.plan();
    set.app.run_export_and_save(id).unwrap();
    until(&mut set.app, "the export and the Save", |app| !app.is_busy() && !app.saves_after_export());
    assert_eq!((set.app.error(), set.app.is_dirty()), (None, false));
    assert!(set.app.status().starts_with("Exported to 1 difficulty.") && set.app.status().contains("Saved [HS]."), "{}", set.app.status());
    assert_eq!(sounds(&set, 0), ["0", "8", "0"], "only the range changed in the other difficulty");
    let source = set.app.document().unwrap().path.clone();
    reopen(&mut set.app, &source);
    assert_eq!(set.app.document().unwrap().composer.hitsounds().moments()[0].volume(), 40);
}
