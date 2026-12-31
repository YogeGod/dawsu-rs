use super::*;
#[test]
fn disconnected_check_does_not_restart_on_idle_frames() {
    let scratch = dawsu_test_support::Scratch::new("rc-worker-stop");
    let path = scratch.path("map.osu");
    std::fs::write(&path, "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:1:0:\n").unwrap();
    let mut app = Application::headless();
    app.doc_session.document = Some(crate::Document::read(&path).unwrap());
    let (tx, rx) = mpsc::channel();
    drop(tx);
    let mut checks =
        Checks { generation: Some(app.document_generation()), token: Some(app.view_state_token().without_transport()), live: Some(rx), ..Default::default() };
    for _ in 0..3 {
        checks.poll(&app);
        assert!(!checks.checking());
    }
    assert!(checks.stopped());
    checks.retry();
    assert!(!checks.stopped());
    let (tx, rx) = mpsc::channel();
    checks.live = Some(rx);
    checks.token = Some(app.view_state_token().without_transport());
    let superseded = Arc::downgrade(&checks.owner);
    app.bump_view_revision();
    checks.poll(&app);
    assert!(superseded.upgrade().is_none());
    assert!(checks.checking());
    drop(tx);
    let previous = Arc::downgrade(&checks.owner);
    app.doc_session.document_generation += 1;
    app.doc_session.document = None;
    checks.poll(&app);
    assert!(previous.upgrade().is_none());
}

#[test]
fn report_reads_only_clone_the_cached_arc() {
    let report = Arc::new(Report::default());
    let state = Checks { report: Some(report.clone()), ..Checks::default() };
    assert!(Arc::ptr_eq(&report, &state.live_rc_report().unwrap()));
}
