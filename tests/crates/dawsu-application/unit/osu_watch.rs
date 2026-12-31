use super::*;
use dawsu_test_support::Scratch;

#[test]
fn osu_watch_flags_first_sibling_added_to_single_diff_set() {
    let scratch = Scratch::new("osu-watch-first-sibling");
    let open = scratch.path("Open.osu");
    std::fs::write(&open, b"osu file format v14\n").unwrap();
    let mut watch = OsuWatch::default();
    watch.reset_for(&open);
    watch.set_timings(Duration::ZERO, Duration::ZERO);
    assert!(!watch.poll(&open, b"osu file format v14\n"));
    assert!(!watch.take_siblings_changed());

    std::fs::write(scratch.path("Hitsounds.osu"), b"osu file format v14\n").unwrap();
    watch.set_timings(Duration::ZERO, Duration::ZERO);
    let rev_before = watch.siblings_revision();
    assert!(!watch.poll(&open, b"osu file format v14\n"));
    assert!(watch.siblings_revision() > rev_before, "siblings_revision must advance monotonically");
    assert!(watch.take_siblings_changed(), "the first sibling of a one-difficulty set is a change");
    assert!(!watch.take_siblings_changed(), "app cursor consumes once without resetting siblings_revision");
    assert!(watch.siblings_revision() > rev_before);
}

#[test]
fn a_file_that_is_gone_for_two_seconds_is_told_once() {
    let scratch = Scratch::new("osu-watch-gone");
    let path = scratch.path("Open.osu");
    std::fs::write(&path, b"old").unwrap();
    let mut watch = OsuWatch::default();
    watch.reset_for(&path);
    let gone_for = |watch: &mut OsuWatch, ms: u64| {
        watch.set_timings(Duration::ZERO, Duration::ZERO);
        assert!(!watch.poll(&path, b"old"));
        watch.missing_since = watch.missing_since.map(|_| Instant::now().checked_sub(Duration::from_millis(ms)).unwrap());
        watch.take_missing()
    };
    assert!(!gone_for(&mut watch, 5000), "it is there");
    std::fs::remove_file(&path).unwrap();
    assert!(!gone_for(&mut watch, 200), "osu! can still be writing it");
    assert!(gone_for(&mut watch, 2000));
    assert!(!gone_for(&mut watch, 5000), "said once");
    std::fs::write(&path, b"old").unwrap();
    assert!(!gone_for(&mut watch, 5000));
    std::fs::remove_file(&path).unwrap();
    assert!(gone_for(&mut watch, 2000), "gone again");
}

#[test]
fn repeated_parse_errors_back_off_but_new_writes_are_seen_immediately() {
    let scratch = Scratch::new("osu-watch-malformed");
    let path = scratch.path("Pending.osu");
    std::fs::write(&path, b"old").unwrap();
    let mut watch = OsuWatch::default();
    watch.reset_for(&path);
    watch.set_timings(Duration::ZERO, Duration::ZERO);
    std::fs::write(&path, b"partial file").unwrap();
    assert!(watch.poll(&path, b"old"));
    watch.invalidate_stamp();
    assert!(watch.poll(&path, b"old"), "allow one fast retry");
    watch.invalidate_stamp();
    assert!(!watch.poll(&path, b"old"), "do not reparse identical broken bytes every tick");
    watch.retry_at = Some(Instant::now());
    assert!(watch.poll(&path, b"old"), "a transient failure must be retried after backoff");
    watch.invalidate_stamp();
    std::fs::write(&path, b"finished writing the file").unwrap();
    assert!(watch.poll(&path, b"old"), "a changed stamp bypasses retry backoff");
    watch.invalidate_stamp();
    assert!(watch.poll(&path, b"old"), "new writes get a fresh fast retry");
}
