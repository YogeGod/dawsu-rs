use super::*;
use dawsu_test_support::Scratch;

#[test]
fn budget_status_transitions_safe_near_and_over() {
    let limit = 20 * 1024 * 1024;
    assert_eq!(budget_status(10 * 1024 * 1024, limit).0, "Bancho safe");
    assert_eq!(budget_status(16 * 1024 * 1024, limit).0, "Bancho safe"); // 80% < 85%
    assert_eq!(budget_status(17 * 1024 * 1024, limit).0, "Near Bancho limit"); // 85%
    assert_eq!(budget_status(21 * 1024 * 1024, limit).0, "Over Bancho limit");
}

#[test]
fn probe_scans_folder_off_ui_thread_and_excludes_staging() {
    let scratch = Scratch::new("budget-probe-test");
    let root = scratch.path("map");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("song.mp3"), vec![0u8; 4096]).unwrap();
    std::fs::write(root.join(".dawsu-temp"), vec![0u8; 9999]).unwrap();

    let ctx = egui::Context::default();
    let mut probe = MapsetBytesProbe::default();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let mut seen = None;
    while std::time::Instant::now() < deadline {
        if let Some(bytes) = probe.poll(&ctx, Some(&root), 1) {
            seen = Some(bytes);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(seen, Some(4096));
}
