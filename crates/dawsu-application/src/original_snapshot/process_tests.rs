use super::*;
use dawsu_test_support::Scratch;
use std::process::Command;

#[test]
fn competing_process_and_interrupted_writer() {
    const CHILD: &str = "DAWSU_LOCK_TEST_ROOT";
    if let Some(root) = std::env::var_os(CHILD) {
        let data = PathBuf::from(root);
        let folder = data.join("map");
        let path = data.join("mapset-locks").join(canonical_mapset_key(&folder));
        let file = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
        match file.try_lock() {
            Err(std::fs::TryLockError::WouldBlock) => std::process::exit(41),
            Err(e) => panic!("Could not test lock: {e:?}"),
            Ok(()) => file.unlock().unwrap(),
        }
        let _guard = writer(&data, &folder).unwrap();
        std::fs::write(path.with_extension("journal"), b"unfinished").unwrap();
        // Exit without running destructors, leaving an unfinished change behind.
        std::process::exit(42);
    }
    let scratch = Scratch::new("competing-writers");
    let data = scratch.path("data");
    let folder = data.join("map");
    std::fs::create_dir_all(&folder).unwrap();
    let map = folder.join("source.osu");
    std::fs::write(&map, b"original").unwrap();
    let attempt = || {
        Command::new(std::env::current_exe().unwrap())
            .env(CHILD, &data)
            .args(["--exact", "original_snapshot::process_tests::competing_process_and_interrupted_writer"])
            .status()
            .unwrap()
            .code()
    };
    let guard = writer(&data, &folder).unwrap();
    assert_eq!(attempt(), Some(41));
    drop(guard);
    assert_eq!(attempt(), Some(42));
    assert!(writer(&data, &folder).unwrap_err().contains("Interrupted mapset change"));
    assert_eq!(std::fs::read(map).unwrap(), b"original");
}
