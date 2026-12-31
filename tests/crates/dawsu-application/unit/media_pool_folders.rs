use super::*;
use std::time::{Duration, Instant};

fn wait<T>(mut ready: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_new_folder_goes_only_into_a_place_that_is_still_set_up() {
    let scratch = dawsu_test_support::Scratch::new("new-folder-places");
    let (lib, own, stranger) = (scratch.path("lib"), scratch.path("own"), scratch.path("stranger"));
    for dir in [&lib, &own, &stranger] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.update_preferences(|p| {
        p.hitsound_library = Some(lib.clone());
        p.custom_media_folders = vec![own.clone()];
    });
    let pool = MediaPoolCache::new(scratch.path("cache"));
    assert!(FolderPlace::now(&app, &MediaLocation::Mapset).is_err(), "no map is open");
    assert!(FolderPlace::now(&app, &MediaLocation::Custom { path: stranger.clone() }).is_err(), "never added by the user");

    for (location, root) in [(MediaLocation::HitsoundLibrary, &lib), (MediaLocation::Custom { path: own.clone() }, &own)] {
        let place = FolderPlace::now(&app, &location).unwrap();
        let job = NewFolderJob::start(&mut app, &place, String::new(), "New".into(), pool.clone()).unwrap();
        assert_eq!(wait(|| job.try_take()), Ok("New".into()));
        assert!(root.join("New").is_dir());
        // The list has it with no further call.
        wait(|| pool.snapshot(root).index.filter(|index| index.folders() == ["New"]));
    }

    let place = FolderPlace::now(&app, &MediaLocation::HitsoundLibrary).unwrap();
    app.update_preferences(|p| p.hitsound_library = Some(stranger.clone()));
    assert!(!place.is_current(&app, &MediaLocation::HitsoundLibrary));
    assert!(NewFolderJob::start(&mut app, &place, String::new(), "Late".into(), pool).is_err());
    assert_eq!(std::fs::read_dir(&stranger).unwrap().count(), 0);
    assert!(!lib.join("Late").exists());
}
