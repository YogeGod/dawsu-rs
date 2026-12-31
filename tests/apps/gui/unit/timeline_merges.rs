use super::*;
use crate::lanes::LaneIcon;
use dawsu_foundation::CustomIndex;
use dawsu_hitsounding::MomentId;

fn sample_row(colour_key: &str, members: &[&str]) -> Row {
    Row {
        key: colour_key.into(),
        keys: vec![colour_key.into()],
        colour_key: colour_key.into(),
        member_colour_keys: members.iter().map(|s| (*s).to_owned()).collect(),
        icon: LaneIcon::Whistle,
        group: Some("soft"),
        can_replace: true,
        default_name: "Lane".into(),
        source_key: colour_key.into(),
        ..crate::inspector::tests::row("Lane", "Soft", &[], &[])
    }
}

#[test]
fn overlay_aggregates_drum_and_folded_family_rows_by_member_colour_keys() {
    let soft_whistle = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(0) };
    let drum_clap = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
    let soft_whistle_2 = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(2) };
    let drum_finish = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Finish), index: CustomIndex::new(0) };

    let merges = vec![
        SetMergeInfo {
            moment: MomentId(0),
            time_ms: 1000.0,
            group: SetMergeGroup::Additions,
            winning_set: SampleSet::Soft,
            lanes: vec![soft_whistle.clone(), drum_clap.clone()],
        },
        SetMergeInfo {
            moment: MomentId(1),
            time_ms: 2000.0,
            group: SetMergeGroup::Additions,
            winning_set: SampleSet::Soft,
            lanes: vec![soft_whistle_2.clone(), drum_finish.clone()],
        },
    ];
    let overlay = SetMergeOverlay::from_merges(&merges);

    // Single lane sees only its own merge.
    let single = sample_row(&dawsu_application::lane_layout_key(&soft_whistle), &[&dawsu_application::lane_layout_key(&soft_whistle)]);
    assert_eq!(overlay.count_for_row(&single), 1);
    assert_eq!(overlay.note_for_row(&single, 1000.0).as_deref(), Some("Merged into Soft additions (Soft Whistle + Drum Clap)"));

    // Folded family or Drum View row aggregates across all member_colour_keys.
    let folded = sample_row(
        &dawsu_application::lane_layout_key(&soft_whistle),
        &[&dawsu_application::lane_layout_key(&soft_whistle), &dawsu_application::lane_layout_key(&soft_whistle_2)],
    );
    let row_merges = overlay.row_merges(&folded).unwrap();
    assert_eq!(row_merges.times, vec![1000.0, 2000.0]);
    assert_eq!(SetMergeOverlay::next_merge_time(&row_merges.times, 0.0), Some(1000.0));
    assert_eq!(SetMergeOverlay::next_merge_time(&row_merges.times, 1000.0), Some(2000.0));
    assert_eq!(SetMergeOverlay::next_merge_time(&row_merges.times, 2000.0), Some(1000.0));
}

#[test]
fn kittest_set_merges_toggle_badge_seek_and_coverage_filter() {
    use egui_kittest::kittest::Queryable;

    let scratch = dawsu_test_support::Scratch::new("kittest-set-merges");
    let mapset = scratch.path("mapset");
    std::fs::create_dir_all(&mapset).expect("create temp mapset dir");
    let source = mapset.join("dawsu! - Journey (Tests) [Hitsounds].osu");
    std::fs::write(
        &source,
        "\
osu file format v14

[General]
AudioFilename: audio.mp3
AudioLeadIn: 0
PreviewTime: -1
SampleSet: Soft
Mode: 0

[Metadata]
Title:Journey
Artist:dawsu!
Creator:Tests
Version:Hitsounds
BeatmapID:0
BeatmapSetID:-1

[Difficulty]
HPDrainRate:5
CircleSize:4
OverallDifficulty:5
ApproachRate:9
SliderMultiplier:1.4
SliderTickRate:1

[TimingPoints]
0,500,4,2,0,70,1,0

[HitObjects]
256,192,1000,1,8,2:2:0:70:
256,192,2000,1,4,2:3:0:80:
",
    )
    .expect("write .osu fixture");

    let mut harness = crate::smoke_tests::build_harness(&scratch);
    crate::smoke_tests::open_copied_map(&mut harness, source);
    harness.state_mut().app.reset_fresh_open_for_tests();
    harness.run_steps(3);

    // Toggle hits across different addition sample sets at 1000 ms and 2000 ms:
    // [Hitsounds].osu has Soft Clap at 1000 ms and Drum Finish at 2000 ms (single timing point, custom index 0).
    let row_of = |colour_key: &str| {
        let rows = &harness.state().lanes.rows;
        let found = rows.iter().find(|r| r.colour_key == colour_key);
        let all = || rows.iter().map(|r| (&r.name, &r.set, &r.colour_key, &r.members)).collect::<Vec<_>>();
        found.unwrap_or_else(|| panic!("{colour_key} row missing; rows = {:?}", all())).members[0]
    };
    let (soft_clap_row, drum_finish_row) = (row_of("Skin|soft-hitclap"), row_of("Skin|drum-hitfinish"));
    assert!(harness.state_mut().app.toggle_step_hit(drum_finish_row, 1000.0));
    assert!(harness.state_mut().app.toggle_step_hit(soft_clap_row, 2000.0));
    harness.run_steps(2);
    assert_eq!(harness.state().app.set_merges().len(), 2);

    // Default off: merge badge must NOT render while show_set_merges is false.
    assert!(!harness.state().app.preferences().show_set_merges);
    assert!(harness.query_by_label("2 sample-set merges on Clap").is_none());

    // Toggle ON via View > Show sample set merges.
    crate::smoke_tests::click_menu_item(&mut harness, "View", "Show sample set merges");
    harness.run_steps(3);
    assert!(harness.state().app.preferences().show_set_merges);

    // Amber merge pill renders on Clap and Finish; clicking jumps playhead across 1000 -> 2000 -> 1000.
    harness.state_mut().app.seek(0.0);
    harness.run_steps(2);
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "2 sample-set merges on Clap").click();
    harness.run_steps(2);
    assert!((harness.state().app.position_ms() - 1000.0).abs() < 1.0);

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "2 sample-set merges on Clap").click();
    harness.run_steps(2);
    assert!((harness.state().app.position_ms() - 2000.0).abs() < 1.0);

    harness.get_by_role_and_label(egui::accesskit::Role::Button, "2 sample-set merges on Clap").click();
    harness.run_steps(2);
    assert!((harness.state().app.position_ms() - 1000.0).abs() < 1.0);

    // Open Side Panel -> Difficulty -> Coverage -> "Sets merged (2)" and click Next to step to 2000 ms.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Side Panel").click();
    harness.run_steps(3);
    harness.get_by_role_and_label(egui::accesskit::Role::Tab, "Difficulty").click();
    harness.run_steps(2);
    // The ranking checks run in the background. Their list pushes Coverage down when it arrives.
    let start = std::time::Instant::now();
    while harness.query_by_label("Checking Ranking Criteria…").is_some() {
        assert!(start.elapsed().as_secs() < 10, "the ranking checks never finished");
        std::thread::sleep(std::time::Duration::from_millis(5));
        harness.step();
    }
    let cov_rect = harness.get_by_label("Coverage").rect();
    let cov_toggle = Pos2::new(cov_rect.left() - 10.0, cov_rect.center().y);
    harness.input_mut().events.push(egui::Event::PointerMoved(cov_toggle));
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: cov_toggle,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: cov_toggle,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    // Let the Coverage disclosure finish opening before clicking its
    // second row. AccessKit exposes the label while it is still clipped.
    harness.run_steps(15);
    harness.get_by_label("Sets merged (2)").click();
    harness.run_steps(2);
    assert_eq!(harness.state().inspector.coverage_filter, crate::coverage::Filter::SetsMerged);
    // Press N (Coverage step_playhead) to step from 1000 ms -> 2000 ms, and click the 1000 ms merge row to seek back.
    harness.key_press(egui::Key::N);
    harness.run_steps(2);
    assert!((harness.state().app.position_ms() - 2000.0).abs() < 1.0);

    harness.get_by_label("Soft additions (Soft Clap + Drum Finish)    00:01.000").click();
    harness.run_steps(2);
    assert!((harness.state().app.position_ms() - 1000.0).abs() < 1.0);

    // Toggle OFF via View > Show sample set merges -> pill hides and Coverage filter resets to All.
    crate::smoke_tests::click_menu_item(&mut harness, "View", "Show sample set merges");
    harness.run_steps(3);
    assert!(!harness.state().app.preferences().show_set_merges);
    assert!(harness.query_by_label("2 sample-set merges on Clap").is_none());
    assert_eq!(harness.state().inspector.coverage_filter, crate::coverage::Filter::All);
}
