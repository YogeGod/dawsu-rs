use super::*;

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
