use super::vst3_pack_list::GHOST_VELOCITY;
use super::*;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use egui::{Modifiers, accesskit::Role};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

fn sample_row(name: &str, note: u8, set: SampleSet, hit: Hitsound, index: u32) -> PackRow {
    PackRow {
        name: name.into(),
        note: Some(note),
        channel: 9,
        target: Some(SampleIdentity::Standard { set, sound: Sound::Hit(hit), index: CustomIndex::new(index) }),
        velocity: 100,
        gain_db: 0.0,
        extra: false,
        piece: None,
    }
}

/// Kick and Sub Kick share a file; Snare and Hat have their own.
fn kit() -> PackDialog {
    let mut dialog = PackDialog::new(
        "Test Kit",
        vec![
            sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1),
            sample_row("Snare", 38, SampleSet::Drum, Hitsound::Clap, 1),
            sample_row("Sub Kick", 35, SampleSet::Drum, Hitsound::Normal, 1),
            sample_row("Hat", 42, SampleSet::Soft, Hitsound::Whistle, 1),
        ],
    );
    for file in dialog.live_plan() {
        let layers = file.layers.iter().map(|_| vec![0.4; 4410 * 2]).collect();
        dialog.seed_preview_cache(&file.file_name, file.render_signature(), layers);
    }
    dialog
}

type State = (Application, PackDialog);

fn harness(dialog: PackDialog) -> Harness<'static, State> {
    let mut h = Harness::builder().with_size(egui::vec2(1280.0, 720.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui_state(
        |ui, (app, dialog): &mut State| {
            app.poll();
            dialog.keys(ui.ctx(), app);
            body_contents(ui, app, dialog);
        },
        (Application::headless(), dialog),
    );
    h.run_steps(3);
    h
}

fn click(h: &mut Harness<'static, State>, name: &str, modifiers: Modifiers) {
    h.get_by_role_and_label(Role::Button, name).click_modifiers(modifiers);
    h.run_steps(3);
}

fn names(dialog: &PackDialog) -> Vec<&str> {
    dialog.selected.iter().map(|&i| dialog.rows[i].name.as_str()).collect()
}

#[test]
fn a_sound_is_made_again_only_when_its_note_or_velocity_changed() {
    let mut dialog = kit();
    assert!(dialog.preview_cache.fresh(&dialog.live_plan()[1]).is_some());
    dialog.rows[1].gain_db = -3.0;
    assert!(dialog.preview_cache.fresh(&dialog.live_plan()[1]).is_some());
    dialog.rows[1].velocity = 45;
    assert!(dialog.preview_cache.fresh(&dialog.live_plan()[1]).is_none());
    dialog.rows[1].velocity = 100;
    dialog.rows[1].note = Some(40);
    assert!(dialog.preview_cache.fresh(&dialog.live_plan()[1]).is_none());
    // A failed one counts only for the velocity it was made with.
    {
        let mut dialog = kit();
        dialog.preview_cache = PreviewCache::default();
        let file = dialog.current_file().unwrap();
        dialog.failed.push((RenderRequest::new(&file), "Silent".into()));
        let mut h = harness(dialog);
        assert!(h.query_by_label("Silent").is_some());
        h.state_mut().1.rows[0].velocity = 120;
        h.run_steps(2);
        assert!(h.query_by_label("Silent").is_none());
    }
    // A drum with 49 sounds keeps them all.
    {
        let snare = |n: u32| PackRow { piece: Some("Snare".into()), ..sample_row(&format!("Snare {n}"), 38, SampleSet::Drum, Hitsound::Clap, n) };
        let mut rows: Vec<_> = (1..=49).map(snare).collect();
        rows.insert(1, sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1));
        let mut dialog = PackDialog::new("Large Kit", rows);
        for file in dialog.live_plan() {
            dialog.seed_preview_cache(&file.file_name, file.render_signature(), vec![vec![0.4; 200]]);
        }
        let plan = dialog.live_plan();
        let missing: Vec<_> = plan.iter().filter(|f| dialog.preview_cache.fresh(f).is_none()).map(|f| f.names[0].as_str()).collect();
        assert_eq!(missing, ["Kick"], "only the sound of the other drum makes room");
    }
}

#[test]
fn replacement_review_keeps_the_selected_layers_and_preset() {
    let mut dialog = PackDialog::new("Reviewed", vec![sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1)]);
    let request = dialog.request(PathBuf::from("pack"));
    dialog.rows[0].velocity = 42;
    dialog.name = "Edited".into();
    assert_eq!(request.preset_name, "Reviewed");
    assert_eq!(request.files[0].layers[0].velocity, 100);
    assert_ne!(request.files, dialog.live_plan());
    assert!(!request.replace);
}

#[test]
fn the_list_selects_sounds_and_changes_their_file() {
    let mut h = harness(kit());
    click(&mut h, "Snare", Modifiers::NONE);
    assert_eq!(names(&h.state().1), ["Snare"]);
    click(&mut h, "Hat", Modifiers::SHIFT);
    assert_eq!(names(&h.state().1), ["Snare", "Sub Kick", "Hat"]);
    assert_eq!(h.state().1.selected_row, Some(1), "the first sound stays in the editor");
    click(&mut h, "Sub Kick", Modifiers::COMMAND);
    assert_eq!(names(&h.state().1), ["Snare", "Hat"]);
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    assert_eq!(h.state().1.selected.len(), 4);
    click(&mut h, "Kick", Modifiers::NONE);
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(names(&h.state().1), ["Snare"]);
    // The sound picked at the start shows in the list.
    {
        let drum = PackRow { note: None, ..sample_row("Snare", 38, SampleSet::Drum, Hitsound::Clap, 1) };
        let ghost = PackRow { extra: true, ..sample_row("Snare ghost", 38, SampleSet::Drum, Hitsound::Clap, 2) };
        let h = harness(PackDialog::new("Test Kit", vec![drum, ghost]));
        assert_eq!(names(&h.state().1), ["Snare ghost"]);
        assert!(h.query_by_role_and_label(Role::Button, "Snare ghost").is_some(), "the list shows the selected sound");
    }
    // Each sound shows its pre-filled file, and the file can be changed.
    {
        let mut h = harness(PackDialog::new("Kit", vec![sample_row("Kick", 36, SampleSet::Drum, Hitsound::Normal, 1)]));
        let file = |n: &egui_kittest::Node<'_>| n.accesskit_node().role() == Role::ComboBox && n.accesskit_node().value().as_deref() == Some("drum-hitnormal");
        h.query_all_by_role(Role::ComboBox).find(file).expect("its pre-filled file").click();
        h.run_steps(2);
        h.get_by_label("soft-hitclap").click();
        h.run_steps(2);
        assert_eq!(h.state().1.live_plan()[0].file_name, "soft-hitclap.wav");
        assert!(h.query_by_label_contains("Load a Drum VST3 instrument").is_some(), "nothing rendered yet");
    }
}

#[test]
fn a_sample_editor_change_reaches_every_selected_file_and_undoes_in_one_step() {
    let mut dialog = kit();
    dialog.edits.insert("soft-hitwhistle.wav".into(), SampleEditRecipe { fade_in_ms: 7.0, ..Default::default() });
    dialog.last.edits = dialog.edits.clone();
    let mut h = harness(dialog);
    click(&mut h, "Snare", Modifiers::NONE);
    click(&mut h, "Hat", Modifiers::COMMAND);
    click(&mut h, "Snare", Modifiers::COMMAND);
    click(&mut h, "Snare", Modifiers::COMMAND);
    assert!(h.query_by_label("Editing 2 files").is_some());
    h.get_by_role_and_label(Role::Tab, "Fades & Trim").click();
    h.run_steps(3);
    h.get_by_label("Reverse").click();
    h.run_steps(3);
    let dialog = &h.state().1;
    assert!(dialog.edits["drum-hitclap.wav"].reverse);
    let hat = &dialog.edits["soft-hitwhistle.wav"];
    assert!(hat.reverse && hat.fade_in_ms == 7.0, "its own edit is kept");
    assert!(!dialog.edits.contains_key("drum-hitnormal.wav"), "an unselected file is left alone");
    assert!(dialog.live_plan().iter().any(|f| f.file_name == "drum-hitclap.wav" && f.recipe.reverse), "the export gets it");

    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(3);
    let (app, dialog) = h.state();
    assert!(!dialog.edits.contains_key("drum-hitclap.wav") && !dialog.edits["soft-hitwhistle.wav"].reverse);
    assert_eq!(app.kit_sound_recipe(), Some(&SampleEditRecipe::default()), "the open editor follows Undo");
    h.get_by_label("Redo").click();
    h.run_steps(3);
    assert!(h.state().1.edits["drum-hitclap.wav"].reverse);

    h.get_by_label("Reset").click();
    h.run_steps(3);
    assert!(h.state().1.edits.is_empty(), "Reset clears the selected files: {:?}", h.state().1.edits);
}

#[test]
fn sounds_picked_together_keep_their_balance() {
    let mut dialog = kit();
    dialog.rows[3].velocity = 60;
    dialog.rows[3].gain_db = -4.0;
    dialog.commit();
    dialog.selected = [1, 3].into();
    dialog.selected_row = Some(1);
    let before = dialog.rows[1].clone();
    dialog.rows[1].velocity = 90;
    dialog.rows[1].gain_db = 2.0;
    dialog.finish_row_edit(1, &before, before.target.clone());
    assert_eq!((dialog.rows[3].velocity, dialog.rows[3].gain_db), (50, -2.0));
    assert_eq!((dialog.rows[0].velocity, dialog.rows[0].gain_db), (100, 0.0), "not selected");
    // A drag past a limit and back changes nothing.
    {
        let mut dialog = kit();
        dialog.rows[3].velocity = 125;
        dialog.edits.insert("soft-hitwhistle.wav".into(), SampleEditRecipe { gain_db: 20.0, ..Default::default() });
        dialog.commit();
        dialog.selected = [1, 3].into();
        dialog.selected_row = Some(1);
        let recipe = |gain_db: f32| SampleEditRecipe { gain_db, ..Default::default() };
        for (velocity, gain) in [(100, 0.0), (115, 10.0), (100, 0.0)].windows(2).map(|w| (w[1].0, (w[0].1, w[1].1))) {
            let before = dialog.rows[1].clone();
            dialog.rows[1].velocity = velocity;
            dialog.finish_row_edit(1, &before, before.target.clone());
            dialog.apply_edit(&recipe(gain.0), &recipe(gain.1));
        }
        assert_eq!(dialog.rows[3].velocity, 125);
        assert_eq!(dialog.edits["soft-hitwhistle.wav"].gain_db, 20.0);
    }
    // Undo while a value is typed takes back only that value.
    {
        let mut dialog = kit();
        dialog.rows[0].velocity = 90;
        dialog.commit();
        dialog.rows[0].velocity = 80;
        dialog.step_history(true);
        assert_eq!(dialog.rows[0].velocity, 90);
        dialog.step_history(false);
        assert_eq!(dialog.rows[0].velocity, 80);
    }
}

#[test]
fn the_picked_sound_comes_first_and_a_waiting_play_ends_with_it() {
    let mut dialog = kit();
    dialog.preview_cache = PreviewCache::default();
    let files: Vec<_> = dialog.live_plan().into_iter().map(|f| f.file_name).collect();
    let last = dialog.rows.len() - 1;
    dialog.click(last, Modifiers::NONE);
    let mut order = Vec::new();
    while let Some(file) = vst3_pack_editor::next_render(&dialog) {
        assert!(order.len() < files.len(), "{order:?}");
        // The second sound fails: it is not tried again and the others still come.
        if order.len() == 1 {
            dialog.failed.push((RenderRequest::new(&file), "Silent".into()));
        } else {
            dialog.preview_cache.insert(file.file_name.clone(), file.render_signature(), vec![vec![0.5; 200]; file.layers.len()]);
        }
        order.push(file.file_name);
    }
    assert_eq!(order[0], dialog.file_of(last).unwrap());
    assert_eq!(order.iter().collect::<BTreeSet<_>>(), files.iter().collect());
    // A copy does not start to play by itself.
    {
        let mut dialog = kit();
        dialog.click(1, Modifiers::NONE);
        dialog.edits.insert("drum-hitclap.wav".into(), SampleEditRecipe { reverse: true, ..Default::default() });
        vst3_pack_editor::audition(&mut Application::headless(), &mut dialog);
        assert!(dialog.play_when_ready, "Play waits for the edited snare");
        dialog.add_take();
        assert_eq!(dialog.selected_row, Some(2), "the copy is in the editor");
        assert!(!dialog.play_when_ready, "nobody pressed Play for the copy");
    }
}

#[test]
fn a_sound_waits_for_the_others_of_its_drum_and_is_as_loud_as_in_the_pack() {
    let mut dialog = kit();
    // The snare and the hat become two sounds of one drum; the hat is four times softer.
    dialog.rows[1].piece = Some("Snare".into());
    dialog.rows[3].piece = Some("Snare".into());
    dialog.preview_cache = PreviewCache::default();
    dialog.click(3, Modifiers::NONE);
    let mut h = harness(dialog);
    let amp = |file: &PackFile| if file.names[0] == "Hat" { 0.1 } else { 0.4 };
    for expected in ["Hat", "Snare"] {
        let dialog = &mut h.state_mut().1;
        assert!(dialog.editor_key.is_none(), "it waits for the {expected}");
        let file = vst3_pack_editor::next_render(dialog).unwrap();
        assert_eq!(file.names, [expected]);
        dialog.preview_cache.insert(file.file_name.clone(), file.render_signature(), vec![vec![amp(&file); 4410 * 2]]);
        h.run_steps(3);
    }
    let (app, dialog) = h.state();
    assert!(dialog.editor_key.is_some());
    let plan = dialog.live_plan();
    let raw: Vec<_> = plan.iter().map(|f| vec![vec![amp(f); 4410 * 2]; f.layers.len()]).collect();
    let pack = vst3_pack::shape_pack_clips(&plan, &raw, vst3_pack::PACK_SAMPLE_RATE, dialog.export_settings).unwrap();
    let hat = plan.iter().position(|f| f.names == ["Hat"]).unwrap();
    let waveform = app.sample_editor_snapshot().unwrap().source_waveform;
    let heard = waveform.columns.iter().fold(0.0f32, |peak, (low, high)| peak.max(high.abs()).max(low.abs()));
    let exported = vst3_pack::clip_peak(&pack.clips[hat]);
    assert!((heard - exported).abs() < 2e-3 && exported < 0.3, "{heard} {exported}");
}

#[test]
fn a_drum_opens_to_add_a_ghost_note_and_its_other_articulations() {
    use dawsu_application::drum_view::RebuildKitItem;
    let mut dialog = kit();
    let item = |name: &str, note, is_choke| RebuildKitItem { is_choke, ..RebuildKitItem::new(name, note) };
    dialog.kit = vec![
        RebuildKitGroup::new("Kicks", vec![item("Kick", 36, false)]),
        RebuildKitGroup::new("Snare", vec![item("Snare", 38, false), item("Rimshot", 40, false), item("Snare Choke", 41, true)]),
    ];
    let mut h = harness(dialog);
    click(&mut h, "Show extra lanes of Snare", Modifiers::NONE);
    click(&mut h, "Ghost note", Modifiers::NONE);
    let dialog = &h.state().1;
    let ghost = &dialog.rows[2];
    assert_eq!((ghost.name.as_str(), ghost.note, ghost.velocity, ghost.extra), ("Snare ghost", Some(38), GHOST_VELOCITY, true));
    assert_eq!(dialog.file_of(2).as_deref(), Some("drum-hitclap2.wav"), "a file of its own");
    assert_eq!((names(dialog), dialog.rows[1].velocity), (vec!["Snare ghost"], 100));

    click(&mut h, "Articulation…", Modifiers::NONE);
    assert!(h.query_by_label("Snare Choke").is_none());
    click(&mut h, "Rimshot", Modifiers::NONE);
    let dialog = &h.state().1;
    assert_eq!((dialog.rows[3].name.as_str(), dialog.rows[3].note, dialog.live_plan().len()), ("Rimshot", Some(40), 5));

    // Closed, the lanes stay in the pack and the arrow keys pass over them.
    click(&mut h, "Hide extra lanes of Snare", Modifiers::NONE);
    assert!(h.query_by_role_and_label(Role::Button, "Rimshot").is_none());
    let dialog = &mut h.state_mut().1;
    assert_eq!(names(dialog), ["Snare"]);
    dialog.step_row(true);
    assert_eq!((names(dialog), dialog.live_plan().len()), (vec!["Sub Kick"], 5));

    // A range over the closed drum leaves its hidden lanes alone, and closing one drops them.
    dialog.click(0, Modifiers::NONE);
    dialog.click(4, Modifiers::SHIFT);
    assert_eq!(names(dialog), ["Kick", "Snare", "Sub Kick"]);
    dialog.select_all(true);
    assert_eq!(names(dialog).len(), 6);
    h.run_steps(2);
    click(&mut h, "Hide extra lanes of Snare", Modifiers::NONE);
    assert_eq!(names(&h.state().1), ["Kick", "Snare", "Sub Kick", "Hat"]);

    click(&mut h, "Show extra lanes of Snare", Modifiers::NONE);
    click(&mut h, "Remove Snare ghost", Modifiers::NONE);
    let dialog = &mut h.state_mut().1;
    assert_eq!((dialog.rows.len(), names(dialog)), (5, vec!["Snare"]));
    assert_eq!(dialog.last.rows, dialog.rows, "a step of its own");
    dialog.step_history(true);
    assert_eq!(dialog.rows[2].name, "Snare ghost");
}

#[test]
fn an_edit_stays_with_its_sound_when_the_files_change() {
    let mut dialog = kit();
    let edit = SampleEditRecipe { reverse: true, ..Default::default() };
    dialog.edits.insert("drum-hitnormal.wav".into(), edit.clone());
    let files = |d: &PackDialog| (0..d.rows.len()).map(|i| d.file_of(i).unwrap_or_default()).collect::<Vec<_>>();

    dialog.select_all(true);
    dialog.separate_files();
    assert_eq!(files(&dialog), ["drum-hitnormal.wav", "drum-hitclap.wav", "drum-hitnormal2.wav", "soft-hitwhistle.wav"]);
    assert_eq!(dialog.edits["drum-hitnormal2.wav"], edit);

    dialog.click(0, Modifiers::NONE);
    dialog.set_sample_set(SampleSet::Soft);
    assert_eq!(files(&dialog)[0], "soft-hitnormal.wav");
    assert!(dialog.edits.contains_key("soft-hitnormal.wav") && !dialog.edits.contains_key("drum-hitnormal.wav"));

    dialog.add_take();
    // The copy sits under its own sound.
    assert_eq!((dialog.rows.len(), dialog.selected_row, dialog.rows[1].extra), (5, Some(1), true));
    assert_eq!(files(&dialog)[1], "soft-hitnormal2.wav");
    dialog.skip_selected();
    assert_eq!(dialog.live_plan().len(), 4);
    // One file each moves the upper sound away from one that is not selected.
    {
        let files = |d: &PackDialog| (d.file_of(0).unwrap(), d.file_of(2).unwrap());
        let mut dialog = kit();
        dialog.click(0, Modifiers::NONE);
        dialog.separate_files();
        assert_eq!(files(&dialog), ("drum-hitnormal2.wav".into(), "drum-hitnormal.wav".into()));

        let mut dialog = kit();
        dialog.selected = [0, 2].into();
        dialog.separate_files();
        assert_eq!(files(&dialog), ("drum-hitnormal.wav".into(), "drum-hitnormal2.wav".into()), "the first selected sound keeps the file");
    }
    // A skipped sound's edits never reach another sound.
    {
        let edit = SampleEditRecipe { reverse: true, ..Default::default() };
        let clap = kit().rows[1].target.clone();
        for skip in
            [|d: &mut PackDialog| d.skip_selected(), |d: &mut PackDialog| d.set_target(1, None), |d: &mut PackDialog| d.set_target(1, d.rows[0].target.clone())]
        {
            let mut dialog = kit();
            dialog.edits.insert("drum-hitclap.wav".into(), edit.clone());
            dialog.click(1, Modifiers::NONE);
            skip(&mut dialog);
            dialog.set_target(3, clap.clone());
            assert_eq!(dialog.file_of(3).as_deref(), Some("drum-hitclap.wav"));
            assert!(dialog.edits.is_empty(), "{:?}", dialog.edits);
        }
    }
}
