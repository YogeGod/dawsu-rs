use super::*;
#[test]
fn the_verifier_skips_the_practice_map_and_never_answers_for_another_map() {
    let scratch = dawsu_test_support::Scratch::new("rc-practice");
    let path = scratch.path("practice.osu");
    std::fs::write(&path, "osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n256,192,1000,1,0,1:0:1:0:\n").unwrap();
    let mut app = Application::headless();
    app.doc_session.document = Some(crate::Document::read(&path).unwrap());
    let mut checks = Checks {
        generation: Some(app.document_generation()),
        report: Some(Arc::new(crate::rc_audit::Report { practice: true, ..Default::default() })),
        ..Default::default()
    };
    checks.verify(&app);
    assert!(!checks.running());
    assert!(checks.started.is_none());

    // Another map was opened while it ran.
    let mut app = Application::headless();
    let (tx, rx) = mpsc::channel();
    let mut checks = Checks { generation: Some(app.document_generation()), mv: Some(rx), started: Some(revision(&app)), ..Default::default() };
    assert!(checks.running());
    assert!(!app.is_busy());
    app.doc_session.document_generation += 1;
    assert!(checks.stale(&app));
    assert!(checks.poll(&app).is_none());
    assert!(tx.send(Outcome::Offline).is_err());
    assert!(checks.result().is_none());
}
