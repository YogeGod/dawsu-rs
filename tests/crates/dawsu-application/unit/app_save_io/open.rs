use super::*;
use dawsu_test_support::Scratch;

#[test]
fn request_open_many_opens_first_and_records_rest_in_recent() {
    let scratch = Scratch::new("open-many-batch");
    let make_map = |name: &str| {
        let path = scratch.path(name);
        std::fs::write(
            &path,
            "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n\
                 [TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
        )
        .unwrap();
        path
    };
    let first = make_map("Artist - First (Me) [Hard].osu");
    let second = make_map("Artist - Second (Me) [Hard].osu");
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open_many(vec![first.clone(), second.clone()]);
    while app.is_busy() {
        app.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let first_canon = std::fs::canonicalize(&first).unwrap();
    let second_canon = std::fs::canonicalize(&second).unwrap();
    assert_eq!(app.document().map(|d| d.path.as_path()), Some(first_canon.as_path()));
    assert!(app.has_original_snapshot(), "the initial capture must finish before the editor accepts changes");
    let recent = &app.preferences().recent;
    assert!(recent.iter().any(|p| p == &first_canon || p == &first), "opened map must be in Recent");
    assert!(recent.iter().any(|p| p == &second_canon || p == &second), "extra imported map must be in Recent");
    assert!(app.status().contains("Imported 2 maps"), "status should mention batch import, got: {}", app.status());
}
