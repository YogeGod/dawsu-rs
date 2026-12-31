use super::*;

#[test]
fn is_tosu_binary_accepts_only_real_tosu_files() {
    let scratch = dawsu_test_support::Scratch::new("tosu-launch-bin");
    let valid_name = if cfg!(windows) { "tosu.exe" } else { "tosu" };
    let good = scratch.path(valid_name);
    std::fs::write(&good, b"").unwrap();
    let wrong = scratch.path("other.exe");
    std::fs::write(&wrong, b"").unwrap();
    let dir = scratch.path("tosu_dir");
    std::fs::create_dir_all(&dir).unwrap();

    assert!(is_tosu_binary(&good));
    assert!(!is_tosu_binary(&wrong));
    assert!(!is_tosu_binary(&dir));
    assert!(!is_tosu_binary(&scratch.path("missing.exe")));
}

#[cfg(windows)]
#[test]
fn the_newest_tosu_folder_is_found_first() {
    let scratch = dawsu_test_support::Scratch::new("tosu-launch-newest");
    for folder in ["tosu-windows-v4.9.0", "tosu-windows-v4.26.2"] {
        std::fs::create_dir(scratch.path(folder)).unwrap();
        std::fs::write(scratch.path(folder).join("tosu.exe"), b"").unwrap();
    }
    assert_eq!(find_tosu_in_root(scratch.dir(), "tosu.exe"), Some(scratch.path("tosu-windows-v4.26.2").join("tosu.exe")));
}
