use super::*;

fn search_renamed(scratch: &Scratch) -> Harness<'static, Native> {
    let (_, insane) = renamed(scratch);
    let sample = insane.with_file_name("cue.wav");
    fs::write(&sample, dawsu_test_support::wav16(44100, 1, &[2000; 1024])).unwrap();
    // A distinct time from any circle or the initial playhead. Keep the renamed map untouched.
    fs::write(insane.with_file_name("song.osb"), "[Events]\nSample,1750,0,\"cue.wav\",80\n").unwrap();
    let mut h = build_harness(scratch);
    h.state_mut().app.update_preferences(|p| {
        p.songs_folder.clear();
        p.recent = vec![insane];
    });
    h.state_mut().browser.find_uses = Some(Ok(sample));
    step_until(&mut h, WAIT, |n| n.start.copies.ready());
    h.run_steps(3);
    click(&mut h, "Jump to 00:01.750");
    step_until(&mut h, WAIT, |n| n.app.moved_question().is_some() && !n.app.is_busy());
    h.run_steps(3);
    assert!(says(&h, TITLE));
    assert!(!h.state().start.copies.open, "search reported an open failure before the rename decision");
    h
}

#[test]
fn review406_search_jump_resumes_after_rename_answer() {
    let scratch = Scratch::new("search-rename-yes");
    let mut h = search_renamed(&scratch);
    answer(&mut h, YES);
    step_until(&mut h, WAIT, |n| (n.app.position_ms() - 1750.).abs() < 1.);
    assert!(h.state().app.document().unwrap().path.ends_with("dawsu! - Journey (Tests) [Insane].osu"));
    assert_eq!(h.state().app.song_offset(), -77.);
    assert!(!h.state().start.copies.open);
}

#[test]
fn review406_search_cancel_rename_returns_to_results_without_jumping() {
    let scratch = Scratch::new("search-rename-cancel");
    let mut h = search_renamed(&scratch);
    let before = h.state().app.position_ms();
    answer(&mut h, "Cancel");
    h.run_steps(3);
    assert!(h.state().start.copies.open && says(&h, "The selected copy did not open. Search again."));
    assert!(h.state().app.document().is_none());
    assert_eq!(h.state().app.position_ms(), before);
}

#[test]
fn review406_search_rechecks_sample_after_rename_answer() {
    let scratch = Scratch::new("search-rename-changed");
    let mut h = search_renamed(&scratch);
    fs::write(scratch.path("mapset/cue.wav"), dawsu_test_support::wav16(44100, 1, &[4000; 1024])).unwrap();
    answer(&mut h, YES);
    step_until(&mut h, WAIT, |n| n.start.copies.open);
    h.run_steps(3);
    assert!(says(&h, "This copy or sample changed. Search again."));
    assert!((h.state().app.position_ms() - 1750.).abs() >= 1.);
}
