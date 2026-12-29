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

/// Saves, closes the only session on the mapset and opens the map again.
fn save_and_restart(fx: &mut Fx) {
    save_through_summary(&mut fx.app, fx.scratch.path("backups"));
    let (data, projects) = (fx.app.shell.data_root.clone(), fx.app.doc_session.project_root.clone());
    fx.app = Application::headless();
    fx.app.shell.data_root = data;
    fx.app.doc_session.project_root = projects;
    open(&mut fx.app, fx.map.clone());
}

/// The one row of `slot` can be seen, plays `file` with the sound `value`, and has `hits` hits.
#[track_caller]
fn assert_plays(fx: &Fx, slot: &SampleIdentity, file: &str, value: i16, hits: usize) {
    assert_eq!(row(&fx.app, slot).sample.as_deref(), Some(file));
    let doc = fx.app.document().unwrap();
    let model = doc.composer.hitsounds();
    let lane = playing(&fx.app, slot);
    assert!(!model.is_lane_hidden(&lane), "{lane:?} can be seen");
    assert_eq!(model.moments().iter().filter(|m| m.has_hit(&lane)).count(), hits, "hits on {lane:?}");
    let path = doc.pending.get(file).map_or_else(|| fx.map.with_file_name(file), |kept| kept.path.clone());
    assert_eq!(std::fs::read(path).unwrap(), wave(value), "the sound of {file}");
}

/// The lane whose sound the row of `slot` plays now.
fn playing(app: &Application, slot: &SampleIdentity) -> SampleIdentity {
    let hits = app.document().unwrap().composer.hitsounds();
    hits.lane_slots().find(|(_, to)| *to == slot).map_or_else(|| slot.clone(), |(from, _)| from.clone())
}

/// `snare_a.wav` got another sample before it was ever saved, so after the restart only the row
/// still has its name: there is no file and no claim.
fn fixture_with_a_name_only_the_row_has(name: &str) -> Fx {
    let mut fx = fixture(name);
    let snare = fx.snare.clone();
    assign(&mut fx, &snare, "snare_electronic_b.wav");
    save_and_restart(&mut fx);
    let doc = fx.app.document().unwrap();
    assert!(!fx.map.with_file_name("snare_a.wav").exists() && !doc.pending.taken_names().contains("snare_a.wav"));
    assert_plays(&fx, &snare, "snare_electronic_b.wav", 9000, 2);
    fx
}

#[test]
fn the_first_sample_goes_back_on_its_row_after_a_restart() {
    let mut fx = fixture_with_a_name_only_the_row_has("assigned-back");
    let slot = fx.snare.clone();
    let before = volumes(&fx.app);
    let lane = playing(&fx.app, &slot);
    assign(&mut fx, &lane, "snare_a.wav");
    assert_plays(&fx, &slot, "snare_a-2.wav", 5000, 2);
    fx.app.command("undo");
    assert_plays(&fx, &slot, "snare_electronic_b.wav", 9000, 2);
    fx.app.command("redo");
    assert_plays(&fx, &slot, "snare_a-2.wav", 5000, 2);
    save_and_restart(&mut fx);
    assert_plays(&fx, &slot, "snare_a-2.wav", 5000, 2);
    assert_eq!(volumes(&fx.app), before);
}

#[test]
fn a_sample_named_after_another_row_leaves_that_row_alone() {
    let mut fx = fixture_with_a_name_only_the_row_has("assigned-elsewhere");
    let slot = fx.snare.clone();
    std::fs::write(fx.scratch.path("kick.wav"), wave(3000)).unwrap();
    let kick = fx.app.add_lane_from_file(&fx.map, &fx.scratch.path("kick.wav")).unwrap();
    fx.app.doc_session.document.as_mut().unwrap().composer.apply("Draw", |hits| hits.add_hit_with_volume(MomentId(1), kick.clone(), 80));
    assign(&mut fx, &kick, "snare_a.wav");
    let check = |fx: &Fx, file: &str, value: i16| {
        assert_plays(fx, &kick, file, value, 1);
        assert_plays(fx, &slot, "snare_electronic_b.wav", 9000, 2);
    };
    check(&fx, "snare_a-2.wav", 5000);
    fx.app.command("undo");
    check(&fx, "kick.wav", 3000);
    fx.app.command("redo");
    check(&fx, "snare_a-2.wav", 5000);
    save_and_restart(&mut fx);
    check(&fx, "snare_a-2.wav", 5000);
    // A new row of that name is another row too.
    let third = fx.app.add_lane_from_file(&fx.map, &fx.scratch.path("snare_a.wav")).unwrap();
    assert_eq!(third, SampleIdentity::File("snare_a-3.wav".into()));
    check(&fx, "snare_a-2.wav", 5000);
}

#[test]
fn a_made_up_name_a_row_still_has_is_not_given_away() {
    let mut fx = fixture("assigned-made-up-name");
    let slot = fx.snare.clone();
    let sound = |value| crate::lane_edit::stage_sample_bytes("wav", wave(value)).unwrap();
    let index = |app: &Application, lane: &SampleIdentity| app.document().unwrap().composer.lanes.iter().position(|l| l == lane).unwrap();
    let at = index(&fx.app, &slot);
    let made_up = fx.app.replace_lane_with_staged(at, sound(1234), None).unwrap();
    let SampleIdentity::File(first) = &made_up else { panic!("{made_up:?}") };
    // As a map from an earlier version has it: the row itself stands for the made-up name.
    let mut hits = fx.app.document().unwrap().composer.hitsounds().clone();
    hits.restore_lane_slots([(SampleIdentity::File("snare_electronic_b.wav".into()), made_up.clone())]);
    hits.bind_lane_slot(slot.clone(), made_up.clone());
    let document = fx.app.doc_session.document.as_mut().unwrap();
    document.composer.history.update_external(|h| *h = hits.clone());
    document.pending.release(first);
    let next = crate::layers::create_backing(document, &made_up, "wav", &wave(1234), false, false).unwrap();
    assert_ne!(&next, first);
    assert!(next.ends_with("-2.wav"), "{next}");
}

/// The difficulty of another mapper: a soft clap with index 2, whose file nobody made.
fn sibling_with_index_2(fx: &Fx) -> PathBuf {
    let sibling = fx.map.with_file_name("sibling.osu");
    std::fs::write(&sibling, sample_osu("Sibling", &["256,192,1000,1,8,2:2:2:70:"])).unwrap();
    sibling
}

fn plays(map: &Path) -> String {
    let file = dawsu_osu_format::OsuFile::read(std::fs::read(map).unwrap()).file;
    let files = crate::pending::listing(map.parent().unwrap(), &Default::default()).unwrap();
    format!("{:?}", dawsu_hitsounding::rules::answer(&file, &files))
}

#[test]
fn a_missing_sample_in_a_sibling_keeps_its_fallback_across_extensions() {
    let fx = fixture("assigned-missing-extension");
    let sibling = fx.map.with_file_name("sibling.osu");
    std::fs::write(&sibling, sample_osu("Sibling", &["256,192,1000,1,0,0:0:0:70:Ghost.ogg"])).unwrap();
    let before = plays(&sibling);
    for stem in ["ghost", "ghost.ogg"] {
        let (name, _) = crate::layers::create_custom_file_name(fx.app.document().unwrap(), stem, "wav", &wave(1234)).unwrap();
        std::fs::write(fx.map.with_file_name(&name), wave(1234)).unwrap();
        assert_eq!(plays(&sibling), before, "the other difficulty must not start playing {name}");
    }
}

#[test]
fn a_standard_row_keeps_its_number_when_it_is_only_a_logical_slot() {
    let mut fx = fixture("assigned-standard-slot");
    let clap = |index| standard(SampleSet::Soft, Hitsound::Clap, index);
    let doc = fx.app.doc_session.document.as_mut().unwrap();
    let allocate = |doc: &Document| crate::layers::create_backing(doc, &clap(0), "wav", &wave(42), true, false).unwrap();
    assert_eq!(allocate(doc), "soft-hitclap.wav");
    doc.composer.history.update_external(|hits| hits.bind_lane_slot(fx.snare.clone(), clap(1)));
    assert_ne!(allocate(doc), "soft-hitclap.wav");
}

#[test]
fn an_assigned_hitclap_file_does_not_play_in_other_difficulties() {
    let mut fx = fixture("assigned-bare-name");
    let slot = fx.snare.clone();
    // The file is written as it is only where it is the one sound of a hit.
    fx.app.doc_session.document.as_mut().unwrap().composer.apply("Only the snare", |hits| {
        for n in [0, 1] {
            let others: Vec<_> = hits.moments()[n].hits().filter(|lane| **lane != slot).cloned().collect();
            others.iter().for_each(|lane| hits.remove_hit(MomentId(n), lane));
        }
    });
    let sibling = sibling_with_index_2(&fx);
    let (bytes, before) = (std::fs::read(&sibling).unwrap(), plays(&sibling));
    std::fs::write(fx.scratch.path("HitClap.wav"), wave(9000)).unwrap();
    assign(&mut fx, &slot, "HitClap.wav");
    save_and_restart(&mut fx);
    assert_eq!(std::fs::read(&sibling).unwrap(), bytes);
    assert_eq!(plays(&sibling), before, "the other difficulty sounds as it did");
    assert_eq!(std::fs::read(fx.map.with_file_name("HitClap-2.wav")).unwrap(), wave(9000), "written into the mapset");
    assert_plays(&fx, &slot, "HitClap-2.wav", 9000, 2);
}

#[test]
fn no_new_file_gets_a_name_osu_falls_back_to() {
    let fx = fixture("assigned-bare-names");
    let doc = fx.app.document().unwrap();
    for stem in ["hitnormal", "HitWhistle", "hitfinish", "HITCLAP", "sliderslide", "SliderWhistle", "slidertick"] {
        for ext in ["wav", "ogg", "mp3"] {
            let (name, hashed) = crate::layers::create_custom_file_name(doc, stem, ext, b"sound").unwrap();
            assert_eq!((name, hashed), (format!("{stem}-2.{ext}"), false));
        }
    }
    // osu! never looks for these.
    for free in ["hitclap2", "my hitclap", "clap"] {
        assert_eq!(crate::layers::create_custom_file_name(doc, free, "wav", b"sound").unwrap().0, format!("{free}.wav"));
    }
}
