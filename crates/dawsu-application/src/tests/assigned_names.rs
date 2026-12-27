//! A row shows the sample it plays now, and the selection's summary is about the selected hits only.

use super::*;
use crate::SelectionVolumeScope;
use crate::view::SceneLane;
use dawsu_hitsounding::MomentId;

struct Fx {
    scratch: Scratch,
    app: Application,
    map: PathBuf,
    snare: SampleIdentity,
}

/// Two circles with osu!'s normal sound at 70%, and `snare_a.wav` on both at 40% and 60%.
fn fixture(name: &str) -> Fx {
    let scratch = Scratch::new(name);
    let folder = scratch.path("mapset");
    std::fs::create_dir(&folder).unwrap();
    let map = folder.join("map.osu");
    std::fs::write(&map, sample_osu("Aleph-1", &["256,192,1000,1,0,0:0:0:70:", "256,192,1500,1,0,0:0:0:70:"])).unwrap();
    for (name, value) in [("snare_a.wav", 5000), ("snare_electronic_b.wav", 9000)] {
        std::fs::write(scratch.path(name), wave(value)).unwrap();
    }
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, map);
    let map = app.document().unwrap().path.clone();
    let snare = app.add_lane_from_file(&map, &scratch.path("snare_a.wav")).unwrap();
    app.doc_session.document.as_mut().unwrap().composer.apply("Draw", |hits| {
        for (n, volume) in [(0, 40), (1, 60)] {
            hits.add_hit_with_volume(MomentId(n), snare.clone(), volume);
        }
    });
    Fx { scratch, app, map, snare }
}

/// The row that stands for `slot`, whatever it plays.
fn row(app: &Application, slot: &SampleIdentity) -> SceneLane {
    let mut scene = crate::view::snapshot_native_scene(app).unwrap();
    let key = lane_layout_key(slot);
    let rows: Vec<_> = scene.lane_order.iter().copied().filter(|&row| scene.lanes[row].colour_key == key).collect();
    assert_eq!(rows.len(), 1, "one row stands for {slot:?}");
    scene.lanes.swap_remove(rows[0])
}

fn names(app: &Application, slot: &SampleIdentity) -> (String, Option<String>) {
    let row = row(app, slot);
    (row.name, row.sample)
}

fn both(file: &str) -> (String, Option<String>) {
    (file.into(), Some(file.into()))
}

fn volumes(app: &Application) -> Vec<Vec<i32>> {
    app.document().unwrap().composer.hitsounds().moments().iter().map(|m| m.hits().map(|lane| m.hit_volume(lane)).collect()).collect()
}

fn select(app: &mut Application, hits: &[(usize, &SampleIdentity)]) {
    for (n, (moment, lane)) in hits.iter().enumerate() {
        app.select_hit(HitKey { moment: *moment, lane: (*lane).clone() }, n > 0);
    }
}

fn summary(app: &Application) -> crate::selection::SelectionSummary {
    crate::view::snapshot_native_scene(app).unwrap().selection.expect("a selection")
}

fn assign(fx: &mut Fx, lane: &SampleIdentity, file: &str) {
    let row = fx.app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap();
    fx.app.set_active_lane(row);
    let source = fx.scratch.path(file);
    fx.app.replace_lane_sample(&fx.map, lane, &source).unwrap();
}

#[test]
fn a_reassigned_row_shows_its_new_sample_through_undo_save_and_restart() {
    let mut fx = fixture("assigned-names");
    let snare = fx.snare.clone();
    let key = row(&fx.app, &snare).key;
    assert_eq!(names(&fx.app, &snare), both("snare_a.wav"));
    assign(&mut fx, &snare, "snare_electronic_b.wav");
    assert_eq!(names(&fx.app, &snare), both("snare_electronic_b.wav"));
    assert_eq!(row(&fx.app, &snare).key, key, "the row still stands for the same place");
    assert!(fx.app.document().unwrap().lane_layout().is_none_or(|l| l.lane_names.is_empty()), "no name was given for the mapper");
    fx.app.command("undo");
    assert_eq!(names(&fx.app, &snare), both("snare_a.wav"));
    fx.app.command("redo");
    assert_eq!(names(&fx.app, &snare), both("snare_electronic_b.wav"));

    save_through_summary(&mut fx.app, fx.scratch.path("backups"));
    assert_eq!(names(&fx.app, &snare), both("snare_electronic_b.wav"));
    // osu! plays the layers of two volumes from a mix, so the sample itself waits in the data folder.
    let kept = fx.app.document().unwrap().pending.get("snare_electronic_b.wav").expect("the sample is kept");
    assert_eq!(std::fs::read(&kept.path).unwrap(), wave(9000));
    let again = reopen(&fx.app, &fx.map);
    assert_eq!(names(&again, &snare), both("snare_electronic_b.wav"));
    assert_eq!(volumes(&again), volumes(&fx.app));
}

#[test]
fn lane_actions_and_the_mixer_name_the_assigned_sample_or_the_mappers_label() {
    let mut fx = fixture("assigned-action-names");
    let slot = fx.snare.clone();
    assign(&mut fx, &slot, "snare_electronic_b.wav");
    let doc = fx.app.doc_session.document.as_mut().unwrap();
    let source = doc.composer.hitsounds().lane_slots().find(|(_, key)| **key == slot).unwrap().0.clone();
    assert_eq!(crate::lane_edit::lane_label(doc, &source), "snare_electronic_b.wav");
    let mut layout = LaneLayout::default();
    layout.lane_names.insert(crate::project::lane_key(&slot), "My backbeat".into());
    doc.lane_layout = Some(layout);
    assert_eq!(crate::lane_edit::lane_label(doc, &source), "My backbeat");
}

#[test]
fn a_name_of_the_mappers_own_stays_on_the_row() {
    let mut fx = fixture("assigned-own-name");
    let snare = fx.snare.clone();
    let mut layout = LaneLayout::default();
    layout.lane_names.insert(lane_layout_key(&snare), "My snare".into());
    fx.app.set_lane_layout(layout).unwrap();
    assign(&mut fx, &snare, "snare_electronic_b.wav");
    let named = |app: &Application| app.document().unwrap().lane_layout().unwrap().lane_names.get(&lane_layout_key(&snare)).cloned();
    assert_eq!(named(&fx.app).as_deref(), Some("My snare"));
    assert_eq!(row(&fx.app, &snare).sample.as_deref(), Some("snare_electronic_b.wav"));
    save_through_summary(&mut fx.app, fx.scratch.path("backups"));
    assert_eq!(named(&reopen(&fx.app, &fx.map)).as_deref(), Some("My snare"));
}

#[test]
fn a_taken_name_gets_a_number_and_the_other_file_stays() {
    let mut fx = fixture("assigned-taken-name");
    let snare = fx.snare.clone();
    let other = fx.map.with_file_name("Snare_Electronic_B.wav");
    std::fs::write(&other, wave(77)).unwrap();
    assign(&mut fx, &snare, "snare_electronic_b.wav");
    assert_eq!(names(&fx.app, &snare), both("snare_electronic_b-2.wav"));
    assert_eq!(std::fs::read(&other).unwrap(), wave(77));
}

#[test]
fn a_sound_without_a_known_name_is_said_to_have_none() {
    let mut fx = fixture("assigned-unknown-name");
    let snare = fx.snare.clone();
    let sound = |value| crate::lane_edit::stage_sample_bytes("wav", wave(value)).unwrap();
    let place = |app: &Application| {
        let hits = app.document().unwrap().composer.hitsounds();
        app.document()
            .unwrap()
            .composer
            .lanes
            .iter()
            .position(|lane| hits.lane_slot(lane).unwrap_or(lane) == &snare && hits.moments()[0].has_hit(lane))
            .unwrap()
    };
    // An edited version keeps the name of its sound and counts on.
    for (value, expected) in [(101, "snare_a-2.wav"), (102, "snare_a-3.wav")] {
        let at = place(&fx.app);
        fx.app.replace_lane_with_edited(at, sound(value), None).unwrap();
        assert_eq!(names(&fx.app, &snare), both(expected));
    }
    let at = place(&fx.app);
    fx.app.replace_lane_with_staged(at, sound(1234), None).unwrap();
    let (name, sample) = names(&fx.app, &snare);
    assert_eq!(Some(&name), sample.as_ref(), "the file it plays, not the old name");
    assert!(crate::presentation::original_name_unknown(&name), "{name}");
    for known in ["snare_a.wav", "dawsu-sample-kick.wav", "dawsu-sample-04250ab86c1a.wav", "dawsu-mix-04250ab86c1a-1.wav"] {
        assert!(!crate::presentation::original_name_unknown(known), "{known}");
    }
}

#[test]
fn the_selection_summary_is_about_the_selected_hits_only() {
    let mut fx = fixture("selection-volumes");
    let snare = fx.snare.clone();
    let normal = fx.app.document().unwrap().composer.hitsounds().moments()[0].hits().find(|lane| **lane != snare).unwrap().clone();
    let at = |app: &Application, lane: &SampleIdentity| app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap();

    select(&mut fx.app, &[(0, &normal)]);
    let first = summary(&fx.app);
    assert_eq!((first.volumes, &first.rows[..]), ((70, 70), &[at(&fx.app, &normal)][..]));
    select(&mut fx.app, &[(0, &snare)]);
    let second = summary(&fx.app);
    assert_eq!((second.volumes, &second.rows[..]), ((40, 40), &[at(&fx.app, &snare)][..]));
    assert_eq!((first.count, first.start), (second.count, second.start));
    assert_ne!(first.id, second.id, "another hit at the same time is another selection");
    let playing = second.playback_summary.unwrap();
    assert!(playing.sounds.iter().any(|s| s.volume == 70) && playing.sounds.iter().any(|s| s.volume == 40), "what plays lists both");

    select(&mut fx.app, &[(0, &snare), (1, &snare)]);
    let mixed = summary(&fx.app);
    assert_eq!((mixed.volumes, mixed.first_volume), ((40, 60), 40));
    select(&mut fx.app, &[(1, &snare), (0, &normal)]);
    let mixed = summary(&fx.app);
    assert_eq!((mixed.volumes, mixed.first_volume), ((60, 70), 70), "the earliest hit, not the lowest volume");
    select(&mut fx.app, &[(0, &snare), (1, &snare)]);
    fx.app.set_selection_volume_scope(SelectionVolumeScope::AllLanes).unwrap();
    let before = volumes(&fx.app);
    fx.app.set_selected_hits_volume(55);
    let hits = fx.app.document().unwrap().composer.hitsounds();
    assert!(hits.moments().iter().all(|m| m.hit_volume(&snare) == 55 && m.hit_volume(&normal) == 70), "only the selected hits change");
    assert_eq!(fx.app.selection_volume_scope_str(), "all", "and the Inspector keeps its lanes");
    fx.app.command("undo");
    assert_eq!(volumes(&fx.app), before, "one step");
}

#[test]
fn skin_sounds_that_share_a_volume_are_named() {
    let mut fx = fixture("selection-shared-volume");
    let snare = fx.snare.clone();
    let clap = skin(SampleSet::Normal, Hitsound::Clap);
    let composer = &mut fx.app.doc_session.document.as_mut().unwrap().composer;
    composer.apply("Clap", |hits| hits.add_hit_with_volume(MomentId(0), clap.clone(), 70));
    select(&mut fx.app, &[(0, &clap)]);
    assert!(!summary(&fx.app).shares_volume);
    fx.app.doc_session.document.as_mut().unwrap().composer.default_hitsound_mode = true;
    fx.app.bump_view_revision();
    assert!(summary(&fx.app).shares_volume);
    select(&mut fx.app, &[(0, &snare)]);
    assert!(!summary(&fx.app).shares_volume, "a file keeps a volume of its own");
}

#[test]
fn a_file_dawsu_made_is_marked_until_another_sample_takes_its_place() {
    let mut fx = fixture("selection-rendered");
    let file = fx.map.with_file_name("made.wav");
    std::fs::write(&file, wave(2)).unwrap();
    let made = fx.app.add_lane_from_file(&fx.map, &file).unwrap();
    fx.app.doc_session.document.as_mut().unwrap().composer.apply("Draw", |hits| hits.add_hit_with_volume(MomentId(0), made.clone(), 100));
    select(&mut fx.app, &[(0, &made)]);
    assert!(!row(&fx.app, &made).rendered && !summary(&fx.app).rendered);
    fx.app.doc_session.document.as_mut().unwrap().export_outputs.insert(made.clone());
    assert!(row(&fx.app, &made).rendered && summary(&fx.app).rendered);
    fx.app.doc_session.document.as_mut().unwrap().pending.replace_in_place("made.wav", &wave(3)).unwrap();
    assert!(!row(&fx.app, &made).rendered && !summary(&fx.app).rendered);
}
