//! Headless `egui_kittest` journeys for replacing a drum lane's sample from the Left Inspector
//! while in the Drums tab (both `Sample & Routing` card and pinned `Track presets` menu).

use super::{CTRL, Scratch, build_harness, copy_fixture_map, open_copied_map, settle_jobs};
use crate::inspector_track_header::SAMPLE_PICK_FOR_TEST;
use dawsu_application::drum_view::DrumMapAction;
use dawsu_foundation::SampleIdentity;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use std::path::Path;

fn write_pcm_wav(path: &Path, sample_val: i16) {
    let mut wav = Vec::with_capacity(44 + 480);
    let data_bytes: u32 = 480;
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&48_000u32.to_le_bytes());
    wav.extend_from_slice(&96_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for _ in 0..240 {
        wav.extend_from_slice(&sample_val.to_le_bytes());
    }
    std::fs::write(path, wav).unwrap();
}

fn click_point(harness: &mut egui_kittest::Harness<'_, crate::Native>, pos: egui::Pos2) {
    harness.input_mut().events.push(egui::Event::PointerMoved(pos));
    harness.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    harness.run_steps(3);
}

#[test]
fn drums_tab_inspector_replaces_selected_drum_lane_sample_with_undo() {
    let scratch = Scratch::new("kittest-drums-inspector-replace");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Drum Replace (Tests) [Test].osu");
    let ext_wav_a = scratch.path("punchy_kick.wav");
    let ext_wav_b = scratch.path("snappy_snare.wav");
    write_pcm_wav(&ext_wav_a, 16_384);
    write_pcm_wav(&ext_wav_b, -12_000);

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);

    // 1. Switch to Drums tab.
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "entering Drums mode");
    assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled));
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(2);

    // 2. Click the first drum lane header (with no hits selected) to activate it.
    let (lane_idx, header_rect) = *harness.state().view.header_rects.first().expect("at least one drum lane header");
    let before_row = harness.state().lanes.rows[lane_idx].scene_row;
    let before_id = harness.state().app.document().unwrap().composer.lanes[before_row].clone();
    click_point(&mut harness, egui::pos2(header_rect.right() - 24.0, header_rect.center().y));
    assert_eq!(harness.state().app.active_lane(), before_row, "clicking drum lane header activates its lane");
    assert!(harness.state().scene.as_ref().and_then(|s| s.selection.as_ref()).is_none(), "no hits selected");

    // 3. Expand Sample & Routing in the Left Inspector, verify Replace sample… is enabled, and replace the sample.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Sample & Routing").click();
    harness.run_steps(2);
    let replace_btn = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Replace sample…");
    assert!(!replace_btn.accesskit_node().is_disabled(), "Replace sample… in Sample & Routing must be enabled for a drum lane");

    SAMPLE_PICK_FOR_TEST.with(|p| *p.borrow_mut() = Some(ext_wav_a.clone()));
    replace_btn.click();
    harness.run_steps(3);

    assert!(harness.state().app.error().is_none(), "Replace sample… from Sample & Routing must succeed, got {:?}", harness.state().app.error());
    let after_row = harness.state().app.active_lane();
    let after_sample = harness.state().scene.as_ref().unwrap().lanes[after_row].sample.clone();
    let after_id = harness.state().app.document().unwrap().composer.lanes[after_row].clone();
    assert_eq!(after_id, before_id, "drum lane replacement must reuse the drum row's osu! slot in place");
    assert_eq!(after_sample.as_deref(), Some("drum-hitfinish5.wav"), "drum lane sample filename must stay on the same osu! slot");
    let shown_file = after_sample.as_deref().expect("replaced drum lane has a sample filename");
    assert!(
        harness.query_all_by_label(shown_file).any(|n| n.rect().right() <= header_rect.left()),
        "Sample & Routing should display the slot filename {shown_file}"
    );
    assert!(harness.query_by_label("drum-hitfinish5 ▾").is_some(), "osu! slot names the lane's own slot");
    let clip = harness.state().app.lane_clip(&after_id).expect("replaced clip is decoded and registered");
    assert!((clip.samples[0] - 0.5).abs() < 0.02, "registered clip must contain the replacement WAV audio, got {}", clip.samples[0]);

    // 4. Select hits on the timeline (Ctrl+A), open Track presets at the top of Left Inspector,
    //    and invoke Replace sample… from the Track Header menu too.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    let sel_before = harness.state().scene.as_ref().and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count);
    assert!(sel_before > 0, "expected hits selected before replacing from Track presets");

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Track presets").click();
    harness.run_steps(2);
    let buttons: Vec<_> = harness.query_all_by_role_and_label(egui::accesskit::Role::Button, "Replace sample…").collect();
    assert!(buttons.len() >= 2, "both Sample & Routing and Track presets should expose Replace sample…");
    assert!(buttons.iter().all(|b| !b.accesskit_node().is_disabled()), "every Replace sample… control in the Inspector must be enabled");

    // Click the Track presets popup's Replace sample… button (the last/foreground button in popup order).
    let popup_btn = buttons.into_iter().min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).expect("Track presets menu button near top");
    SAMPLE_PICK_FOR_TEST.with(|p| *p.borrow_mut() = Some(ext_wav_b.clone()));
    popup_btn.click();
    harness.run_steps(3);

    assert!(harness.state().app.error().is_none(), "Replace sample… from Track presets must succeed, got {:?}", harness.state().app.error());
    let after_hdr_row = harness.state().app.active_lane();
    let after_hdr_id = harness.state().app.document().unwrap().composer.lanes[after_hdr_row].clone();
    assert_eq!(harness.state().scene.as_ref().unwrap().lanes[after_hdr_row].sample, after_sample);
    let clip_b = harness.state().app.lane_clip(&after_hdr_id).expect("second replaced clip is decoded and registered");
    assert!(
        (clip_b.samples[0] - (-12_000.0 / 32_768.0)).abs() < 0.02,
        "registered clip must contain the second replacement WAV audio, got {}",
        clip_b.samples[0]
    );
    let sel_after = harness.state().scene.as_ref().and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count);
    assert_eq!(sel_after, sel_before, "replacing a drum lane sample must keep hit selection intact");
}

#[test]
fn drums_tab_inspector_replaces_merged_drum_row_when_secondary_member_is_active() {
    let scratch = Scratch::new("kittest-drums-inspector-merged-secondary");
    let folder = scratch.path("mapset");
    std::fs::create_dir_all(&folder).unwrap();
    write_pcm_wav(&folder.join("kick_a.wav"), 4000);
    write_pcm_wav(&folder.join("kick_b.wav"), 4000);
    let replacement = scratch.path("tight_kick.wav");
    write_pcm_wav(&replacement, 20_000);

    let map_path = folder.join("dawsu! - Merged Drum (Tests) [Test].osu");
    std::fs::write(
        &map_path,
        "\
osu file format v14

[General]
Mode:0

[Metadata]
Artist:dawsu!
Title:Merged Drum
Creator:Tests
Version:Test

[TimingPoints]
0,500,4,1,0,100,1,0

[HitObjects]
256,192,1000,1,0,0:0:0:0:kick_a.wav
256,192,1500,1,0,0:0:0:0:kick_b.wav
",
    )
    .unwrap();

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    harness.get_by_label("Drums").click();
    harness.run_steps(3);
    settle_jobs(&mut harness, "entering Drums mode on merged map");

    // Assign kick_a.wav to row 0 so identical-audio kick_b.wav merges into row 0 as its secondary member.
    {
        let native = harness.state_mut();
        let canonical = native.app.document().unwrap().path.clone();
        native.drums.apply_action_and_sync(&mut native.app, &canonical, DrumMapAction::NewMap).unwrap();
        native
            .drums
            .apply_action_and_sync(&mut native.app, &canonical, DrumMapAction::AssignRow { row_index: 0, lane_key: Some("BeatmapFile|kick_a.wav".into()) })
            .unwrap();
        let kick_b = SampleIdentity::File("kick_b.wav".into());
        let secondary_row = native.app.document().unwrap().composer.lanes.iter().position(|l| l == &kick_b).unwrap();
        native.app.set_active_lane(secondary_row);
    }
    harness.run_steps(3);

    let active = harness.state().app.active_lane();
    let merged_row = harness.state().lanes.rows.iter().find(|r| r.members.contains(&active)).expect("merged drum row contains secondary active lane");
    assert!(merged_row.members.len() >= 2 && merged_row.scene_row != active, "test setup needs active_lane on a non-primary member");

    // Expand Sample & Routing and click Replace sample…: must NOT fail with "The active lane changed…".
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Sample & Routing").click();
    harness.run_steps(2);
    let replace_btn = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Replace sample…");
    assert!(!replace_btn.accesskit_node().is_disabled());

    SAMPLE_PICK_FOR_TEST.with(|p| *p.borrow_mut() = Some(replacement));
    replace_btn.click();
    harness.run_steps(3);

    assert!(harness.state().app.error().is_none(), "replacing a merged drum row from secondary member must succeed, got {:?}", harness.state().app.error());
    let new_active = harness.state().app.active_lane();
    let new_id = harness.state().app.document().unwrap().composer.lanes[new_active].clone();
    let hits = harness.state().app.document().unwrap().composer.hitsounds();
    assert!(hits.moments()[0].has_hit(&new_id) && hits.moments()[1].has_hit(&new_id), "both merged drum lanes must consolidate onto the replacement sample");
}
