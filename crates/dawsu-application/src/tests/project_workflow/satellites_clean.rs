//! Change-aware regression using the clean Start Playtest seed. No installed bank or VST needed.
use super::*;
use crate::bounce_plan::vst3_pack::{PackRequest, PackRow, plan_pack, run_pack};
use crate::drum_view::{DrumMapAction, DrumView};
use dawsu_editor::tools::ToolTarget;
use dawsu_foundation::digest::sha256_hex;
use std::fs;

const KIT: [(&str, u8, &str); 3] = [("Kick R", 36, "Skin|drum-hitnormal"), ("Snare", 38, "Skin|soft-hitclap"), ("Ride Bow", 51, "Skin|normal-hitfinish")];

fn voices(app: &Application) -> Vec<(i64, String, i32)> {
    let mut list = Vec::new();
    for moment in app.document().unwrap().composer.hitsounds().moments() {
        for lane in moment.hits() {
            list.push((moment.time().ms() as i64, project::lane_key(lane), moment.hit_volume(lane)));
        }
    }
    list.sort();
    list
}

fn audio(app: &Application) -> Vec<(u64, u32, String)> {
    let mut cues = Vec::new();
    for cue in app.playback_cues(app.document().unwrap()).0 {
        assert!(cue.clip.samples.iter().any(|sample| sample.abs() > 0.001));
        let pcm: Vec<_> = cue.clip.samples.iter().flat_map(|x| x.to_le_bytes()).collect();
        cues.push((cue.at_ms.to_bits(), cue.gain.to_bits(), sha256_hex(&pcm)));
    }
    cues.sort();
    cues
}

#[test]
#[ignore = "Run Regression Suite provides a clean source map and its song"]
fn satellites_from_empty_pack_to_65_hits_without_the_export_folder() {
    let input = PathBuf::from(std::env::var_os("DAWSU_CLEAN_SATELLITES").unwrap());
    assert_eq!(fs::read_dir(&input).unwrap().count(), 2);
    let original = fs::read(input.join("source.osu")).unwrap();
    let text = std::str::from_utf8(&original).unwrap();
    assert!(text.lines().any(|s| s.trim() == "Version:Far From All"));
    assert!(text.lines().any(|s| s.trim() == "BeatmapID:5930306"));
    let scratch = Scratch::new("clean-satellites");
    let mapset = scratch.path("map");
    let pack = scratch.path("pack");
    fs::create_dir(&mapset).unwrap();
    fs::create_dir(&pack).unwrap();
    let source = mapset.join("Periphery - Satellites (Stravez0r) [Far From All].osu");
    fs::copy(input.join("source.osu"), &source).unwrap();
    fs::copy(input.join("audio.ogg"), mapset.join("audio.ogg")).unwrap();
    let data = scratch.path("data");
    let mut app = Application::headless_with_projects(data.clone());
    let hs = app.create_hitsound_diff(&source, false, Some(crate::HsStarterMode::Vst3Kit)).unwrap();
    open(&mut app, hs.clone());
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.apply_action_and_sync(&mut app, &hs, DrumMapAction::NewMap).unwrap();
    let mut rows = Vec::new();
    for (row_index, (name, note, key)) in KIT.into_iter().enumerate() {
        for action in [
            DrumMapAction::RenameRow { row_index, name: name.into() },
            DrumMapAction::AssignRow { row_index, lane_key: Some(key.into()) },
            DrumMapAction::SetMidiNote { row_index, midi_note: Some(note) },
        ] {
            drums.apply_action_and_sync(&mut app, &hs, action).unwrap();
        }
        rows.push(PackRow {
            name: name.into(),
            note: Some(note),
            channel: 9,
            target: project::lane_identity(key),
            velocity: 100,
            gain_db: 0.,
            extra: false,
            piece: None,
        });
    }
    assert!(voices(&app).is_empty());
    assert_eq!(fs::read_dir(&mapset).unwrap().count(), 3, "new difficulty must start without hit samples");
    assert_eq!(fs::read_dir(&pack).unwrap().count(), 0);
    let request =
        PackRequest { preset_name: "Clean trial".into(), folder: pack.clone(), files: plan_pack(&rows), replace: false, export_settings: Default::default() };
    assert_eq!(request.files.len(), KIT.len());
    // Drive the real pack planner, DSP, writer and preset creation. Only the instrument is synthetic.
    run_pack(&data, &request, |batches, _| {
        assert_eq!(batches.len(), KIT.len());
        Ok(batches.iter().enumerate().map(|(i, _)| (0..4096).map(|s| if s / (8 + 4 * i) % 2 == 0 { 0.25 } else { -0.25 }).collect()).collect())
    })
    .unwrap();
    assert!(voices(&app).is_empty(), "export must not author hits");
    assert_eq!(fs::read_dir(&mapset).unwrap().count(), 3);
    let mut targets = Vec::new();
    for (row_index, (_, _, key)) in KIT.into_iter().enumerate() {
        let path = pack.join(&request.files[row_index].file_name);
        assert!(fs::read(&path).unwrap().starts_with(b"RIFF"));
        let lane = project::lane_identity(key).unwrap();
        app.show_lane(&hs, &lane).unwrap();
        let row = app.document().unwrap().composer.lanes.iter().position(|l| *l == lane).unwrap();
        app.set_active_lane(row);
        app.replace_lane_sample(&hs, &lane, &path).unwrap();
        drums.sync_on_document_open(&mut app);
        let view = drums.build_view(&app, true).unwrap();
        let idx = view.drum_rows.as_ref().unwrap().iter().find(|r| r.drum_row_index == Some(row_index)).unwrap().row.unwrap();
        targets.push(app.document().unwrap().composer.lanes[idx].clone());
    }
    let mut expected = Vec::new();
    for line in include_str!("drum_clicks.csv").lines().skip(1) {
        let mut cols = line.split(',');
        let time: i64 = cols.next().unwrap().parse().unwrap();
        let row = cols.next().unwrap();
        let vol = cols.next().unwrap().parse().unwrap();
        let lane = &targets[KIT.iter().position(|r| r.0 == row).unwrap()];
        expected.push((time, project::lane_key(lane), vol));
        // Use the draw tool with independent hit volumes. Composer::add inherits
        // the first hit's volume when two lanes share the same moment.
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        composer.inherit_moment_volume = false;
        composer.insert_volume = vol;
        let idx = composer.lanes.iter().position(|l| l == lane).unwrap();
        composer.begin("Draw hit");
        let placed = composer.insert(SongTime::from_ms(time as f64), idx as i32).unwrap();
        composer.commit();
        assert_eq!(&placed.lane, lane);
    }
    expected.sort();
    assert_eq!(expected.len(), 65);
    assert_eq!(expected.iter().map(|r| r.0).collect::<std::collections::BTreeSet<_>>().len(), 55);
    assert_eq!(voices(&app), expected);
    let sound = audio(&app);
    assert_eq!(sound.len(), 65);
    assert_eq!(sound.iter().map(|c| &c.2).collect::<std::collections::BTreeSet<_>>().len(), 3);
    let kit = app.document().unwrap().drum_map_json.clone().unwrap();
    save_through_summary(&mut app, scratch.path("backups"));
    save_through_summary(&mut app, scratch.path("backups"));
    fs::rename(&pack, scratch.path("export-offline")).unwrap();
    open(&mut app, source.clone());
    open(&mut app, hs.clone());
    assert_eq!(voices(&app), expected);
    assert_eq!(audio(&app), sound);
    drop(app);
    let mut reopened = Application::headless_with_projects(data);
    open(&mut reopened, hs);
    let mut view = DrumView::for_editor();
    view.sync_on_document_open(&mut reopened);
    assert_eq!(reopened.document().unwrap().drum_map_json.as_ref(), Some(&kit));
    assert_eq!(voices(&reopened), expected);
    assert_eq!(audio(&reopened), sound);
    assert_eq!(fs::read(source).unwrap(), original);
}
