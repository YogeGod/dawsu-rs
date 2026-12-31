use super::*;
use dawsu_test_support::Scratch;

fn rels(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

#[test]
fn favorites_and_tags_round_trip_through_the_file() {
    let scratch = Scratch::new("tags-roundtrip");
    let store = SampleTagStore::new(&scratch.path("data"));
    assert_eq!(store.state(), TagsState::NotLoaded);
    assert!(!store.toggle_favorite("e:/lib", &rels(&["a.wav"])), "no edit before the file is read");
    store.ensure_loaded();
    store.wait_idle();
    assert_eq!(store.state(), TagsState::Ready, "a missing file is an empty store");
    assert!(store.toggle_favorite("e:/lib", &rels(&["a.wav", "Kit/b.wav"])));
    assert!(store.set_tag("e:/lib", &rels(&["a.wav"]), " Punchy ", true));
    assert!(!store.set_tag("e:/lib", &rels(&["a.wav"]), "  ", true), "an empty name is no tag");
    assert!(store.toggle_favorite("e:/other", &rels(&["a.wav"])));
    store.wait_idle();

    let again = SampleTagStore::new(&scratch.path("data"));
    again.ensure_loaded();
    again.wait_idle();
    let lib = again.files_for_root("e:/lib");
    assert_eq!(lib.len(), 2, "only this place's files: {lib:?}");
    assert!(lib["a.wav"].favorite && lib["a.wav"].tags.contains("Punchy"));
    assert!(lib["Kit/b.wav"].favorite);
    assert_eq!(again.tag_names(), BTreeSet::from(["Punchy".to_string()]));

    // Un-favorite both: b has nothing left and is dropped from the file.
    let before = again.revision();
    assert!(again.toggle_favorite("e:/lib", &rels(&["a.wav", "Kit/b.wav"])));
    assert!(again.revision() > before);
    assert!(!again.files_for_root("e:/lib").contains_key("Kit/b.wav"));

    // Removing a tag from a mixed selection removes it; it never adds it to the others.
    assert!(again.set_tag("e:/lib", &rels(&["a.wav", "Kit/c.wav"]), "Punchy", false));
    let lib = again.files_for_root("e:/lib");
    assert!(!lib.contains_key("a.wav"), "a file with no tag and no star leaves the file: {lib:?}");
    assert!(!lib.contains_key("Kit/c.wav"), "{lib:?}");
    assert!(again.tag_names().is_empty());
    again.wait_idle();
}

#[test]
fn a_file_this_build_cannot_read_is_never_overwritten() {
    let scratch = Scratch::new("tags-refused");
    let data = scratch.path("data");
    std::fs::create_dir_all(&data).unwrap();
    for bytes in [br#"{"format": 2, "files": {}, "colors": {}}"#.as_slice(), b"{ not json".as_slice()] {
        std::fs::write(data.join(SAMPLE_TAGS_FILE), bytes).unwrap();
        let store = SampleTagStore::new(&data);
        store.ensure_loaded();
        store.wait_idle();
        assert!(matches!(store.state(), TagsState::Refused(_)), "{:?}", store.state());
        for _ in 0..3 {
            assert!(!store.toggle_favorite("e:/lib", &rels(&["a.wav"])));
        }
        store.wait_idle();
        assert_eq!(std::fs::read(data.join(SAMPLE_TAGS_FILE)).unwrap(), bytes, "the file stays byte for byte");
    }
}

#[test]
fn stars_that_cannot_be_saved_say_so_until_a_save_works() {
    let scratch = Scratch::new("tags-save-fails");
    let data = scratch.path("data");
    let store = SampleTagStore::new(&data);
    store.ensure_loaded();
    store.wait_idle();
    // A file sits where the data folder should be.
    std::fs::write(&data, b"in the way").unwrap();
    assert!(store.toggle_favorite("e:/lib", &rels(&["a.wav"])));
    store.wait_idle();
    assert!(store.save_problem().is_some_and(|problem| !problem.is_empty()), "the mapper is told");

    std::fs::remove_file(&data).unwrap();
    assert!(store.toggle_favorite("e:/lib", &rels(&["b.wav"])));
    store.wait_idle();
    assert_eq!(store.save_problem(), None);
    let again = SampleTagStore::new(&data);
    again.ensure_loaded();
    again.wait_idle();
    let lib = again.files_for_root("e:/lib");
    assert!(lib.len() == 2 && lib["a.wav"].favorite && lib["b.wav"].favorite, "both stars are in the file: {lib:?}");
}

#[test]
fn a_star_set_while_the_writer_ends_is_written_too() {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use std::time::{Duration, Instant};
    let scratch = Scratch::new("tags-writer-ends");
    let store = SampleTagStore::new(&scratch.path("data"));
    store.ensure_loaded();
    store.wait_idle();
    let stop = AtomicBool::new(false);
    let mut forgotten = false;
    std::thread::scope(|scope| {
        // Readers fight for the lock, so the writer takes longer to end.
        for _ in 0..3 {
            scope.spawn(|| {
                while !stop.load(Relaxed) {
                    std::hint::black_box(store.files_for_root("e:/lib"));
                }
            });
        }
        let started = Instant::now();
        for round in 0u64.. {
            if forgotten || started.elapsed() > Duration::from_secs(1) {
                break;
            }
            store.toggle_favorite("e:/lib", &rels(&["a.wav"]));
            // Until the writer has taken the edit. An edit that waits while nobody writes stays forgotten.
            let taken = loop {
                let inner = store.lock();
                forgotten = inner.pending.is_some() && !inner.writing;
                if forgotten || inner.pending.is_none() {
                    break inner;
                }
                drop(inner);
                std::thread::yield_now();
            };
            // The file is written meanwhile, and the writer waits for the lock to look for more edits.
            std::thread::sleep(Duration::from_millis(3));
            drop(taken);
            // The next edit comes 0 to 0.1 ms later, so some meet the writer as it ends.
            let next = Instant::now() + Duration::from_micros(round % 100);
            while Instant::now() < next {
                std::hint::spin_loop();
            }
        }
        stop.store(true, Relaxed);
    });
    assert!(!forgotten, "a star waits to be saved and nobody writes it");
    store.wait_idle();
}
