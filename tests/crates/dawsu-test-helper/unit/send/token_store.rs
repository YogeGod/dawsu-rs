use super::*;

/// On Windows one round trip through the real Credential Manager, under a name only this test uses.
#[test]
fn a_sign_in_is_kept_until_sign_out_and_never_shows_its_token() {
    #[cfg(windows)]
    let store = CredentialStore { target: format!("dawsu-rs-test/{}", std::process::id()) };
    #[cfg(not(windows))]
    let store = CredentialStore::github();
    store.clear();
    let sign_in = SignIn { login: "tester".into(), token: "not-a-real-token".into() };
    store.save(&sign_in).unwrap();
    let back = store.load();
    store.clear();
    assert_eq!(back, Some(sign_in));
    assert_eq!(store.load(), None, "Sign out removes it");

    assert_eq!(from_blob("only-a-name"), None);
    assert_eq!(from_blob("\ntoken"), None);
    assert_eq!(from_blob("name\n"), None);

    let sign_in = SignIn { login: "tester".into(), token: "ghu_secret123".into() };
    let shown = format!("{sign_in:?} {:?}", Some(&sign_in));
    assert!(!shown.contains("ghu_secret123"), "{shown}");
    assert!(shown.contains("tester"), "the name still helps when debugging: {shown}");
}
