use super::is_local_file;
use dawsu_test_support::Scratch;
use std::path::Path;

#[test]
fn only_a_file_on_a_drive_of_this_computer_counts_and_nobody_asks_the_network() {
    let scratch = Scratch::new("local-file");
    let file = scratch.path("Piano.sf2");
    std::fs::write(&file, b"sound").unwrap();
    assert!(is_local_file(&file) && is_local_file(&file.canonicalize().unwrap()));
    assert!(!is_local_file(&scratch.path("Gone.sf2")));
    assert!(!is_local_file(Path::new("Cargo.toml")), "a name alone says no place");

    #[cfg(windows)]
    {
        let started = std::time::Instant::now();
        for path in [
            r"\\dawsu-no-such-server\share\Evil.sf2",
            r"//dawsu-no-such-server/share/Evil.sf2",
            r"\\?\UNC\dawsu-no-such-server\share\Evil.sf2",
            r"\\.\C:\Windows\win.ini",
            r"\\?\GLOBALROOT\Device\Mup\dawsu-no-such-server\share\Evil.sf2",
            r"C:Windows\win.ini",
            r"\Windows\win.ini",
        ] {
            assert!(!super::is_on_local_drive(Path::new(path)), "{path}");
            assert!(!is_local_file(Path::new(path)), "{path}");
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "nobody asked the network");
    }
}
