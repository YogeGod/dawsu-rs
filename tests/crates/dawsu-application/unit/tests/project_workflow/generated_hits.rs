//! A hit deleted in a difficulty that Generate made goes with its circle, and with the next Export
//! from the other difficulties.

use super::*;
use dawsu_hitsounding::MomentId;
use dawsu_test_support::{RANKED_SOURCE, ranked_copy};
use std::fs;

const HITSOUNDS: &str = "Artist - Song (Mapper) [Hitsounds].osu";

/// Map > Generate hitsound difficulty, or the New hitsound difficulty of the Export window.
#[derive(Clone, Copy, Debug)]
enum From {
    Map,
    Export,
}

fn export(app: &mut Application, options: crate::ExportOptions) {
    app.request_export_preview(options).unwrap();
    until(app, "the check", |app| !app.export_status().running && !app.export_status().waiting);
    let id = app.export_status().preview.expect("a finished check").id;
    app.run_export(id).unwrap();
    wait(app);
    assert_eq!((app.export_status().write_error, app.error()), (None, None));
}

/// A new [Hitsounds] of a ranked [Hard] that has a finish at 1500, and both their paths.
fn generated(scratch: &Scratch, from: From) -> (PathBuf, PathBuf) {
    let folder = ranked_copy(scratch);
    let (hard, hitsounds) = (folder.join(RANKED_SOURCE), folder.join(HITSOUNDS));
    let mut app = cold(scratch, &hard);
    match from {
        From::Map => {
            app.generate_hitsound_diff();
            wait(&mut app);
        }
        From::Export => export(&mut app, crate::ExportOptions { base: true, ..Default::default() }),
    }
    assert!(hitsounds.is_file(), "{from:?}: {:?}", app.error());
    (hard, hitsounds)
}

fn delete_hits_at(app: &mut Application, times: &[f64]) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Delete", |hits| {
        for id in (0..hits.moments().len()).map(MomentId) {
            if times.contains(&hits.moment(id).time().ms()) {
                for lane in hits.moment(id).hits().cloned().collect::<Vec<_>>() {
                    hits.remove_hit(id, &lane);
                }
            }
        }
    });
}

/// The object at `time` as the file has it.
fn object(path: &Path, time: i64) -> Option<String> {
    let text = fs::read_to_string(path).unwrap();
    let (_, objects) = text.split_once("[HitObjects]").unwrap();
    objects.split_inclusive('\n').find(|line| line.split(',').nth(2) == Some(&time.to_string())).map(str::to_owned)
}

#[test]
fn a_hit_deleted_in_a_generated_difficulty_goes_there_and_with_the_next_export_everywhere() {
    for from in [From::Map, From::Export] {
        let scratch = Scratch::new("generated-deleted");
        let (hard, hitsounds) = generated(&scratch, from);
        let before = fs::read_to_string(&hitsounds).unwrap();
        let circle = object(&hitsounds, 1500).unwrap();

        let mut app = cold(&scratch, &hitsounds);
        delete_hits_at(&mut app, &[1500.]);
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(fs::read_to_string(&hitsounds).unwrap(), before.replace(&circle, ""), "{from:?}: only the circle goes");
        assert!(app.output_problems().is_empty(), "{from:?}");

        let mut app = cold(&scratch, &hitsounds);
        assert!(app.document().unwrap().composer.hitsounds().moments().iter().all(|moment| moment.time().ms() != 1500.), "{from:?}");
        assert!(object(&hard, 1500).unwrap().starts_with("256,192,1500,1,4,"), "{from:?}: a finish until the Export");
        let hard_as_listed = app.document().unwrap().path.with_file_name(RANKED_SOURCE);
        export(&mut app, crate::ExportOptions { targets: vec![hard_as_listed], ..Default::default() });
        let object = object(&hard, 1500).unwrap();
        assert!(object.starts_with("256,192,1500,1,0,"), "{from:?}: {object}");
    }
}

/// Takes over what osu! saved while the map is open.
fn sync(app: &mut Application) {
    app.spawn_live_sync_disk_parse();
    until(app, "what osu! saved", |app| {
        app.poll_live_sync_disk_merge();
        app.document().unwrap().file.hit_objects().iter().any(|object| object.time() == 5000.)
    });
}

#[test]
fn circles_of_the_mapper_keep_their_sound_when_their_hit_is_deleted() {
    for (from, is_open) in [(From::Map, false), (From::Map, true), (From::Export, false), (From::Export, true)] {
        let scratch = Scratch::new("generated-mapper");
        let (hard, hitsounds) = generated(&scratch, from);
        let mut app = cold(&scratch, &hitsounds);
        // Placed in osu!, which also writes the file again.
        let placed = "300,50,5000,1,4,1:2:0:0:\r\n";
        fs::write(&hitsounds, format!("{}{placed}", fs::read_to_string(&hitsounds).unwrap())).unwrap();
        if is_open {
            sync(&mut app);
        } else {
            app = cold(&scratch, &hitsounds);
        }
        delete_hits_at(&mut app, &[1500., 5000.]);
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!((object(&hitsounds, 1500), object(&hitsounds, 5000).as_deref()), (None, Some(placed)), "{from:?}, open: {is_open}");

        // The [Hard] it was made from has a circle in the middle of the screen, too.
        let before = fs::read(&hard).unwrap();
        let mut app = cold(&scratch, &hard);
        app.set_hs_mode(true);
        delete_hits_at(&mut app, &[1500.]);
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(fs::read(&hard).unwrap(), before, "{from:?}");
    }
}

#[test]
fn a_hit_deleted_in_a_generated_difficulty_goes_also_when_its_source_has_another_name_now() {
    let scratch = Scratch::new("generated-renamed-source");
    let (hard, hitsounds) = generated(&scratch, From::Export);
    fs::rename(&hard, hard.with_file_name("Artist - Song (Mapper) [Insane].osu")).unwrap();
    let mut app = cold(&scratch, &hitsounds);
    delete_hits_at(&mut app, &[1500.]);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(object(&hitsounds, 1500), None);
}

#[test]
fn hitsounds_open_in_another_window_can_still_be_saved_after_they_were_generated_again() {
    let scratch = Scratch::new("generated-again");
    let (hard, hitsounds) = generated(&scratch, From::Export);
    let mut other = cold(&scratch, &hitsounds);
    other.doc_session.document.as_mut().unwrap().composer.apply("Quieter", |hits| hits.set_volume(MomentId(0), 33));

    let mut app = cold(&scratch, &hard);
    let clap = skin(SampleSet::Soft, Hitsound::Clap);
    app.doc_session.document.as_mut().unwrap().composer.apply("Clap", |hits| hits.add_hit(MomentId(0), clap));
    let before = fs::read(&hitsounds).unwrap();
    export(&mut app, crate::ExportOptions { base: true, ..Default::default() });
    assert_ne!(fs::read(&hitsounds).unwrap(), before);

    other.doc_session.osu_watch.set_timings(Duration::ZERO, Duration::ZERO);
    until(&mut other, "the notice", |app| app.external_osu_changed());
    let generation = other.document_generation();
    other.keep_my_edits();
    until(&mut other, "the merge", |app| app.document_generation() != generation);
    save_through_summary(&mut other, scratch.path("backups"));
    assert!(!other.is_dirty());
}

/// Puts what dawsu! noted about Generate aside, or back. Without it a difficulty opens and saves as
/// before dawsu! knew the generated circles as its own.
fn note_of_generate(scratch: &Scratch, hitsounds: &Path, there: bool) {
    let (note, aside) = (scratch.path("data/projects/generated"), scratch.path("data/projects/aside"));
    let (from, to) = if there { (aside, note) } else { (note, aside) };
    fs::rename(from, to).unwrap();
    if !there {
        let mut session = project::Project::load(&scratch.path("data/projects"), None, &hitsounds.canonicalize().unwrap()).unwrap();
        assert!(session.settings.hs_circle_ownership.is_some(), "from now on the session has them, too");
        session.save(project::SessionSettings { hs_circle_ownership: None, ..session.settings.clone() }).unwrap();
    }
}

#[test]
fn a_hit_deleted_before_the_update_goes_with_the_next_save() {
    for drawn in [false, true] {
        let scratch = Scratch::new("generated-before-update");
        let (_, hitsounds) = generated(&scratch, From::Export);
        note_of_generate(&scratch, &hitsounds, false);
        let mut app = cold(&scratch, &hitsounds);
        if drawn {
            app.doc_session.document.as_mut().unwrap().composer.add(5000., skin(SampleSet::Soft, Hitsound::Clap), 80, 0.);
        }
        delete_hits_at(&mut app, &[1500.]);
        save_through_summary(&mut app, scratch.path("backups"));
        assert!(object(&hitsounds, 1500).is_some(), "the circle stayed with its sound");
        assert_eq!(stored(&app).hs_circle_ownership.is_some(), drawn);
        note_of_generate(&scratch, &hitsounds, true);

        let mut app = cold(&scratch, &hitsounds);
        delete_hits_at(&mut app, &[2500.]);
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!([1500, 2500].map(|time| object(&hitsounds, time)), [None, None], "drawn: {drawn}");
        assert_eq!(object(&hitsounds, 5000).is_some(), drawn);
    }
}

#[test]
fn unsaved_work_from_before_the_update_still_opens_after_a_crash() {
    let scratch = Scratch::new("generated-recovery");
    let (_, hitsounds) = generated(&scratch, From::Export);
    note_of_generate(&scratch, &hitsounds, false);
    let mut app = cold(&scratch, &hitsounds);
    delete_hits_at(&mut app, &[1500.]);
    // The file changes too, so the copy brings this Save along and makes it again.
    app.doc_session.document.as_mut().unwrap().composer.apply("Quieter", |hits| hits.set_volume(MomentId(0), 33));
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(object(&hitsounds, 1500).is_some(), "the circle stayed with its sound");
    delete_hits_at(&mut app, &[2500.]);
    note_of_generate(&scratch, &hitsounds, true);

    let mut restored = restored_copy(&mut app);
    drop(app);
    assert!(restored.is_dirty());
    save_through_summary(&mut restored, scratch.path("backups"));
    // The first normal opening knows the circles, and the next Save takes both out.
    let mut app = cold(&scratch, &hitsounds);
    delete_hits_at(&mut app, &[4000.]);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!([1500, 2500, 4000].map(|time| object(&hitsounds, time)), [None, None, None]);
}
