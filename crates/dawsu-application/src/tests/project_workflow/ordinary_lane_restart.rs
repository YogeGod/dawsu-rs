use super::*;
use crate::drum_view::{DrumMapAction, DrumView};

type MappedRow = (Option<String>, Option<String>, Option<u8>, Vec<String>);
fn mapped_rows(app: &Application, drums: &DrumView) -> Vec<MappedRow> {
    let doc = app.document().unwrap();
    let rows = drums.build_view(app, true).and_then(|v| v.drum_rows).unwrap_or_default();
    rows.into_iter()
        .map(|r| {
            let lanes = r.row.into_iter().chain(r.rows).map(|i| project::lane_key(&doc.composer.lanes[i])).collect();
            (r.name, r.color, r.midi_note, lanes)
        })
        .collect()
}

fn visible(app: &Application) -> Vec<String> {
    let scene = crate::view::snapshot_scene(app, true).unwrap();
    scene.lane_order.iter().map(|&i| scene.lanes[i].colour_key.clone()).collect()
}

fn voices(app: &Application) -> Vec<(i64, String, i32)> {
    let mut out = Vec::new();
    for m in app.document().unwrap().composer.hitsounds().moments() {
        for lane in m.hits() {
            out.push((m.time().ms() as i64, project::lane_key(lane), m.hit_volume(lane)));
        }
    }
    out.sort();
    out
}

#[test]
fn ordinary_lane_restart_hs() {
    round_trip(true, false, false, false)
}
#[test]
fn ordinary_lane_restart_gameplay() {
    round_trip(false, false, false, false)
}

#[test]
fn same_gain_gameplay() {
    round_trip(false, true, false, false)
}
#[test]
fn same_gain_hs() {
    round_trip(true, true, false, false)
}
#[test]
fn changed_source_then_restore() {
    round_trip(false, false, true, false)
}

#[test]
fn mapped_gameplay_and_hs() {
    for hs in [false, true] {
        round_trip(hs, true, false, true);
    }
}

fn round_trip(hs: bool, equal: bool, conflict: bool, mapped: bool) {
    let scratch = Scratch::new("ordinary-lane-restart");
    let folder = scratch.path("map");
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("a.osu");
    std::fs::write(&path,"osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:0:80:Tap.wav\n256,192,1500,1,0,1:0:0:40:Tap.wav\n256,192,2000,1,0,1:0:0:60:Clack.wav\n256,192,2500,1,0,1:0:0:80:Tap.wav\n").unwrap();
    wav(&folder.join("Tap.wav"), 8192);
    wav(&folder.join("Clack.wav"), 4096);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    app.set_hs_mode(hs);
    let tap = SampleIdentity::File("Tap.wav".into());
    let clack = SampleIdentity::File("Clack.wav".into());
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    if mapped {
        let canonical = app.document().unwrap().path.clone();
        drums.open_or_toggle_and_sync(&mut app, &canonical, None, true).unwrap();
        drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::NewMap).unwrap();
        for (i, key) in ["BeatmapFile|Tap.wav", "BeatmapFile|Clack.wav"].into_iter().enumerate() {
            drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::AssignRow { row_index: i, lane_key: Some(key.into()) }).unwrap();
            drums.apply_action_and_sync(&mut app, &canonical, DrumMapAction::SetMidiNote { row_index: i, midi_note: Some([36, 38][i]) }).unwrap();
        }
    }
    app.set_lane_gain(tap.clone(), 0.67);
    let fx:crate::mixer_fx::MixerFxSession=serde_json::from_value(serde_json::json!({"strips":{"master":[{"slot_id":"offline","plugin_path":"missing-test-effect.vst3","name":"Offline","bypassed":true,"wet_dry":0.35}]}})).unwrap();
    app.restore_mixer_fx_from_session(Some(fx.clone()));
    for pass in 0..2 {
        let mut layout = project::LaneLayout { plain_list: true, ..Default::default() };
        layout.lane_names.insert(project::lane_key(&tap), format!("Tap {pass}"));
        layout.lane_names.insert(project::lane_key(&clack), "Accent".into());
        layout.lane_order = vec![project::lane_key(&tap), project::lane_key(&clack)];
        if pass == 1 {
            layout.lane_order.reverse();
        }
        layout.lane_colours.insert(project::lane_key(&clack), "#e04545".into());
        layout.normalise();
        app.set_lane_layout(layout.clone()).unwrap();
        app.doc_session.document.as_mut().unwrap().composer.apply("Layer accent", |hits| {
            if pass == 0 {
                hits.add_hit_with_volume(dawsu_hitsounding::MomentId(3), clack.clone(), 31);
                hits.set_hit_color(dawsu_hitsounding::MomentId(3), &clack, Some("#10b981"));
            }
            // The sibling project can reserve the old output in its hidden
            // lanes. Replacing the mix must not expose it on the next open.
            if pass == 1 {
                hits.set_hit_volume(dawsu_hitsounding::MomentId(0), &clack, 17);
            }
            hits.add_hit_with_volume(dawsu_hitsounding::MomentId(pass), clack.clone(), if equal { [80, 40][pass] } else { 31 + pass as i32 });
        });
        if !hs && pass == 0 {
            app.doc_session.document.as_mut().unwrap().composer.apply("Loose hits", |hits| {
                let id = hits.add_moment(SongTime::from_ms(1875.), 55);
                hits.add_hit_with_volume(id, tap.clone(), 45);
                hits.add_hit_with_volume(id, clack.clone(), 55);
            });
        }
        let expected = voices(&app);
        let rows = visible(&app);
        assert_eq!(rows.len(), 2);
        let before_audio = super::drum_round_trip::full_audio(&app);
        assert_eq!(before_audio.len(), expected.len());
        let before_map = app.document().unwrap().drum_map_json.clone();
        let before_rows = mapped_rows(&app, &drums);
        if mapped {
            assert!(before_rows.iter().any(|r| r.3.contains(&project::lane_key(&tap))));
        }
        let verify = |app: &Application, drums: &DrumView| {
            assert_eq!(app.document().unwrap().drum_view_enabled.unwrap_or(false), mapped);
            assert_eq!(app.document().unwrap().drum_map_json, before_map);
            assert_eq!(mapped_rows(app, drums), before_rows);
            assert_eq!(app.plugins.mixer_fx.session(), &fx);
            assert!((app.lane_gain(&tap) - 0.67).abs() < 0.0001);
            assert_eq!(super::drum_round_trip::full_audio(app), before_audio);
            assert_eq!(visible(app), rows);
            assert_eq!(voices(app), expected);
            let accent = app.document().unwrap().composer.hitsounds().moments().iter().find(|m| m.time().ms() == 2500.).unwrap();
            assert_eq!(accent.hit_color(&clack), Some("#10b981"));
            assert_eq!(app.document().unwrap().lane_layout(), Some(&layout));
        };
        save_through_summary(&mut app, scratch.path("backups"));
        app.save_session().unwrap();
        let files = || {
            std::fs::read_dir(&folder)
                .unwrap()
                .map(|entry| {
                    let file = entry.unwrap();
                    (file.file_name(), std::fs::read(file.path()).unwrap())
                })
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        let before_files = files();
        let saved = std::fs::read(&path).unwrap();
        drop(app);
        if conflict {
            let sample = folder.join("Clack.wav");
            let original = std::fs::read(&sample).unwrap();
            wav(&sample, 6000);
            let mut failed = Application::headless_with_projects(scratch.path("data"));
            open(&mut failed, path.clone());
            assert!(failed.warnings().iter().any(|w| w.contains("could not be restored")));
            failed.save_with_backups(scratch.path("backups"));
            wait(&mut failed);
            assert!(failed.shell.error.as_deref().is_some_and(|e| e.contains("protect editable hits")));
            assert_eq!(saved, std::fs::read(&path).unwrap());
            let project = failed.doc_session.project.as_ref().unwrap().path().to_owned();
            let original_project = std::fs::read(&project).unwrap();
            failed.shell.error = None;
            let other = scratch.path("elsewhere.osu");
            std::fs::write(&other, include_bytes!("../../../tests/project-fixture.osu")).unwrap();
            open(&mut failed, other);
            assert!(failed.document().unwrap().path.ends_with("elsewhere.osu"));
            assert!(std::fs::read(&project).unwrap() == original_project, "switch rewrote blocked project");
            drop(failed);
            std::fs::write(&sample, original).unwrap();
        }
        drums = DrumView::for_editor();
        app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, path.clone());
        drums.sync_on_document_open(&mut app);
        verify(&app, &drums);

        let scene = crate::view::snapshot_scene(&app, true).unwrap();
        let painted: usize = scene.moments.hits_by_time().map(|(_, _, hits)| hits.filter(|h| scene.lane_order.contains(&h.row)).count()).sum();
        assert_eq!(painted, expected.len());
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(before_files, files());
        drop(app);
        drums = DrumView::for_editor();
        app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, path.clone());
        drums.sync_on_document_open(&mut app);
        verify(&app, &drums);
        let sibling = folder.join("sibling.osu");
        std::fs::write(&sibling, include_bytes!("../../../tests/project-fixture.osu")).unwrap();
        open(&mut app, sibling);
        drums.sync_on_document_open(&mut app);
        open(&mut app, path.clone());
        drums.sync_on_document_open(&mut app);
        verify(&app, &drums);
        let other = scratch.path("other");
        std::fs::create_dir_all(&other).unwrap();
        let next = other.join("other.osu");
        std::fs::write(&next, include_bytes!("../../../tests/project-fixture.osu")).unwrap();
        open(&mut app, next);
        drums.sync_on_document_open(&mut app);
        open(&mut app, path.clone());
        drums.sync_on_document_open(&mut app);
        verify(&app, &drums);
    }
}

#[test]
fn unreadable_project_cannot_flatten_a_new_layer() {
    let scratch = Scratch::new("ordinary-lane-unreadable");
    let path = scratch.path("a.osu");
    let original = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:0:80:Tap.wav\n";
    std::fs::write(&path, original).unwrap();
    wav(&scratch.path("Tap.wav"), 8192);
    wav(&scratch.path("Clack.wav"), 4096);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    app.save_session().unwrap();
    let project = app.doc_session.project.as_ref().unwrap().path().to_owned();
    drop(app);
    std::fs::write(&project, b"{").unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    assert!(app.warnings().iter().any(|w| w.contains("Session settings unavailable")));
    app.doc_session.document.as_mut().unwrap().composer.apply("Layer accent", |hits| {
        hits.add_hit_with_volume(dawsu_hitsounding::MomentId(0), SampleIdentity::File("Clack.wav".into()), 80);
    });
    app.save_with_backups(scratch.path("backups"));
    wait(&mut app);
    assert_eq!(std::fs::read(path).unwrap(), original);
    assert_eq!(std::fs::read(project).unwrap(), b"{");
    assert!(app.is_dirty());
    assert!(app.shell.error.as_deref().is_some_and(|e| e.contains("project")));
}
