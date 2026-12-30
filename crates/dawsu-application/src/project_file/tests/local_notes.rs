use super::*;
use crate::{
    Application,
    local_notes::Book,
    tests::{open, wait},
};

#[test]
fn archive_identity_survives_reopen_but_save_as_is_independent() {
    let scratch = Scratch::new("local-notes-archive");
    let map = mapset(&scratch);
    let data = scratch.path("local");
    let mut app = Application::headless_with_projects(data.clone());
    open(&mut app, map.clone());
    let a = scratch.path("A.dawsuhs");
    let b = scratch.path("B.dawsuhs");
    app.save_project_as(a.clone());
    wait(&mut app);
    let key = app.notes_copy().unwrap();
    assert!(key.project.is_some());
    let mut book = Book::default();
    const PRIVATE: &str = "private review sentence";
    book.notes(key.clone()).add(PRIVATE).unwrap();
    book.save(&app.local_notes_path()).unwrap();
    app.save_project_as(b.clone());
    wait(&mut app);
    let second = app.notes_copy().unwrap();
    assert!(second != key);
    assert!(book.notes(second).comments.is_empty());
    drop(app);
    let mut app = Application::headless_with_projects(data.clone());
    open(&mut app, a.clone());
    assert!(app.notes_copy().unwrap() == key);
    let mut book = Book::load(&app.local_notes_path()).unwrap();
    assert_eq!(book.notes(key).comments[0].text, PRIVATE);
    // Close the live project's file locks before inspecting the complete data tree.
    drop(app);
    let private = |bytes: &[u8]| bytes.windows(PRIVATE.len()).any(|w| w == PRIVATE.as_bytes());
    for path in [a, b] {
        assert!(!entries(&path).values().any(|b| private(b)));
    }
    assert!(!private(&std::fs::read(map).unwrap()));
    for (name, bytes) in tree(&data) {
        if !name.starts_with("local-notes/") {
            assert!(!private(&bytes), "unexpected private text in {name}");
        }
    }
}
