use super::*;

#[test]
fn mapper_42_overview_can_change_speed_but_not_the_difficulty() {
    let scratch = Scratch::new("overview-match-playback-rate");
    let (_, hard) = overview_screen::four_diff_mapset(&scratch);
    let mut h = build_harness(&scratch);
    open_copied_map_to_overview(&mut h, hard);
    overview_screen::settle_overview(&mut h);
    let version = overview_screen::history_version(&h);
    open_submenu(&mut h, "Playback", "Speed");
    let setting = h.get_by_label("Samples match playback rate");
    assert!(setting.accesskit_node().is_disabled());
    assert!(!h.get_by_label("Keep song pitch").accesskit_node().is_disabled());
    h.get_by_label("150%").click();
    h.run_steps(3);
    assert_eq!(h.state().app.playback_speed(), 1.5);
    assert_eq!(overview_screen::history_version(&h), version);
}

#[test]
fn mapper_42_compact_speed_picker_keeps_song_pitch_separate() {
    let scratch = Scratch::new("compact-match-playback-rate");
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Tempo (Tests) [Hard].osu");
    let mut h = build_harness_with_size(&scratch, egui::vec2(740., 800.));
    open_copied_map(&mut h, map);
    h.state_mut().app.set_speed(0.75);
    h.run_steps(3);
    h.get_by_label("75%").click();
    h.run_steps(3);
    h.get_by_label("Samples match playback rate").click();
    h.run_steps(3);
    assert!(h.state().app.samples_match_playback_rate());
    assert!(h.state().app.preferences().keep_pitch);
    assert_eq!(h.state().app.playback_speed(), 0.75);
}

#[test]
fn mapper_42_samples_match_playback_rate() {
    let scratch = Scratch::new("match-playback-rate");
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Tempo (Tests) [Hard].osu");
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, map);
    h.state_mut().app.set_speed(1.5);
    h.run_steps(3);
    assert!(!h.state().app.samples_match_playback_rate());
    h.get_by_label("Match samples").click();
    h.run_steps(3);
    assert!(h.state().app.samples_match_playback_rate());
    assert!(h.state().app.has_dirty_beatmap());
    assert_eq!(h.state().app.playback_speed(), 1.5);
    assert!(h.state().app.preferences().keep_pitch);
    open_submenu(&mut h, "Playback", "Speed");
    h.run_steps(2);
    project_file::shoot(&mut h, "mapper-42");
    h.get_by_label("Samples match playback rate").click();
    h.run_steps(3);
    assert!(!h.state().app.samples_match_playback_rate());
    assert!(h.state().app.preferences().keep_pitch);
}
