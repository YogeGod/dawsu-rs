use super::*;

#[test]
fn review406_skipped_newer_project_uses_display_path() {
    let scratch = Scratch::new("search-skipped-newer");
    let file = scratch.path("Future.dawsuhs");
    let manifest = serde_json::to_vec(&json!({"format": FORMAT + 1})).unwrap();
    write_file(&file, &[(MANIFEST.to_owned(), manifest)].into());
    let found = scan(std::slice::from_ref(&file), &Query::Title("Song".into()), RUN).unwrap();
    let [message] = found.skipped.as_slice() else { panic!("{found:?}") };
    assert!(message.contains("newer dawsu!"), "{message}");
    let expected = dawsu_foundation::display_path(file.canonicalize().unwrap());
    assert!(message.starts_with(&format!("{expected} · ")), "{message}");
}
