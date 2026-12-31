use super::*;
use crate::tests::{open, sample_osu, wave};
use dawsu_test_support::Scratch;

struct Fx {
    scratch: Scratch,
    app: Application,
    map: PathBuf,
    normal: SampleIdentity,
    kick: SampleIdentity,
}

fn fixture(name: &str) -> Fx {
    let scratch = Scratch::new(name);
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("map.osu"), sample_osu("Aleph-1", &["256,192,1000,1,0,0:0:0:70:"])).unwrap();
    std::fs::write(scratch.path("Kick.wav"), wave(5000)).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, folder.join("map.osu"));
    let document = app.document().unwrap();
    let (map, normal) = (document.path.clone(), document.composer.hitsounds().moments()[0].hits().next().unwrap().clone());
    let kick = app.add_lane_from_file(&map, &scratch.path("Kick.wav")).unwrap();
    Fx { scratch, app, map, normal, kick }
}

fn activate(app: &mut Application, lane: &SampleIdentity) {
    let row = app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap();
    app.set_active_lane(row);
}

fn active_file(app: &Application) -> PendingFile {
    let document = app.document().unwrap();
    let lane = &document.composer.lanes[app.active_lane()];
    let LaneSource::File(name) = &document.composer.hitsounds().lane(lane).unwrap().source else { panic!("a file") };
    document.pending.get(name).unwrap().clone()
}

#[test]
fn assign_puts_the_bytes_and_the_clip_that_were_heard_on_the_lane() {
    let mut fx = fixture("unsaved-assign");
    let source = fx.app.unsaved_sample("Kick.wav").unwrap();
    let heard = fx.app.lane_clip(&fx.kick).unwrap();
    activate(&mut fx.app, &fx.normal);
    fx.app.replace_lane_sample(&fx.map, &fx.normal, &source).unwrap();
    assert_eq!(std::fs::read(active_file(&fx.app).path).unwrap(), wave(5000));
    let lane = fx.app.document().unwrap().composer.lanes[fx.app.active_lane()].clone();
    assert!(Arc::ptr_eq(&fx.app.lane_clip(&lane).unwrap(), &heard), "the same clip, not decoded again");
    assert_eq!(fx.app.status(), "Assigned Kick.wav");
}

#[test]
fn showing_the_old_sample_after_replacement_never_selects_the_new_sound() {
    let mut fx = fixture("superseded-show-lane");
    let original = fx.app.unsaved_sample("Kick.wav").unwrap();
    let next = fx.scratch.path("New.wav");
    std::fs::write(&next, wave(9000)).unwrap();
    activate(&mut fx.app, &fx.kick);
    fx.app.replace_lane_sample(&fx.map, &fx.kick, &next).unwrap();
    let replacement = fx.app.unsaved_sample("New.wav").unwrap();
    activate(&mut fx.app, &fx.normal);
    let before = fx.app.active_lane();
    let version = fx.app.document().unwrap().composer.history.version();
    // A stale Show request can arrive from the pending copy or the equivalent file on disk.
    let disk = fx.map.with_file_name("Kick.wav");
    std::fs::write(&disk, wave(5000)).unwrap();
    for path in [&original, &disk] {
        let error = fx.app.add_lane_from_file(&fx.map, path).expect_err("the original no longer has a row");
        assert!(error.contains("Kick.wav") && error.contains("Assign"), "{error}");
        assert_eq!(fx.app.active_lane(), before);
        assert_eq!(fx.app.document().unwrap().composer.history.version(), version);
    }
    fx.app.add_lane_from_file(&fx.map, &replacement).unwrap();
    assert_eq!(active_file(&fx.app).name, "New.wav");
    fx.app.command("undo");
    fx.app.add_lane_from_file(&fx.map, &original).unwrap();
    assert_eq!(active_file(&fx.app).name, "Kick.wav");
}

#[test]
fn its_own_lane_keeps_it_as_it_is() {
    let mut fx = fixture("unsaved-own-lane");
    let source = fx.app.unsaved_sample("Kick.wav").unwrap();
    activate(&mut fx.app, &fx.kick);
    let before = fx.app.document().unwrap().pending.revision();
    fx.app.replace_lane_sample(&fx.map, &fx.kick, &source).unwrap();
    assert_eq!(fx.app.document().unwrap().pending.revision(), before, "no second copy");
}

#[test]
fn a_name_that_stands_for_another_sound_by_now_is_refused() {
    let mut fx = fixture("unsaved-stale");
    let old = fx.app.unsaved_sample("Kick.wav").unwrap();
    fx.app.doc_session.document.as_mut().unwrap().pending.replace_in_place("Kick.wav", &wave(9000)).unwrap();
    activate(&mut fx.app, &fx.normal);
    let hits = fx.app.document().unwrap().composer.hitsounds().clone();
    assert!(fx.app.replace_lane_sample(&fx.map, &fx.normal, &old).unwrap_err().contains("Kick.wav changed"));
    assert!(fx.app.add_lane_from_file(&fx.map, &old).unwrap_err().contains("Kick.wav changed"));
    assert_eq!(*fx.app.document().unwrap().composer.hitsounds(), hits, "nothing changed");
    assert_ne!(fx.app.unsaved_sample("Kick.wav").unwrap(), old);
    // After the Save the folder's own file counts.
    fx.app.doc_session.document.as_mut().unwrap().pending.release("Kick.wav");
    assert_eq!(fx.app.unsaved_sample("Kick.wav"), None);
}

#[test]
fn a_damaged_kept_copy_is_not_assigned_but_its_lane_still_shows() {
    let mut fx = fixture("unsaved-damaged");
    let source = fx.app.unsaved_sample("Kick.wav").unwrap();
    std::fs::write(source.parent().unwrap(), wave(1)).unwrap();
    activate(&mut fx.app, &fx.normal);
    let hits = fx.app.document().unwrap().composer.hitsounds().clone();
    assert!(fx.app.replace_lane_sample(&fx.map, &fx.normal, &source).unwrap_err().contains("kept copy of Kick.wav"));
    assert_eq!(*fx.app.document().unwrap().composer.hitsounds(), hits);
    assert_eq!(fx.app.add_lane_from_file(&fx.map, &source).unwrap(), fx.kick);
    assert_eq!(fx.app.document().unwrap().composer.lanes[fx.app.active_lane()], fx.kick);
}

#[test]
fn a_new_version_counts_before_the_file_that_is_still_in_the_folder() {
    let mut fx = fixture("unsaved-over-saved");
    std::fs::write(fx.map.with_file_name("Kick.wav"), wave(20)).unwrap();
    let source = fx.app.unsaved_sample("Kick.wav").unwrap();
    activate(&mut fx.app, &fx.normal);
    fx.app.replace_lane_sample(&fx.map, &fx.normal, &source).unwrap();
    assert_eq!(std::fs::read(active_file(&fx.app).path).unwrap(), wave(5000), "the version the lane plays");
    assert!(fx.scratch.path("Kick.wav").is_file());
}
