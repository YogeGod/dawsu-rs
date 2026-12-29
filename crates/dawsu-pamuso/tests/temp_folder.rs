//! Which folder the temp files go to. The only test in this file: it changes the variables of the whole process.

use dawsu_pamuso::read;
use dawsu_test_support::{Scratch, file_names};
use std::path::Path;

fn use_temp_folder(path: &Path) {
    for name in ["TMP", "TEMP", "TMPDIR"] {
        // SAFETY: this process runs only this one test.
        unsafe { std::env::set_var(name, path) };
    }
}

#[test]
fn the_temp_folder_may_have_any_name_and_stays_clean() {
    let scratch = Scratch::new("pamuso-temp-folder");
    let folder = scratch.path("太鼓 🥁");
    std::fs::create_dir(&folder).unwrap();
    // A name that is taken: the file stays as it is. That read gives nothing, the next one takes the next numbers.
    let taken = format!("dawsu-{}-1.osu", std::process::id());
    std::fs::write(folder.join(&taken), "not ours").unwrap();

    use_temp_folder(&folder);
    assert_eq!(read(&["0,500,4,1,0,60,1,0"], &[]).is_none(), cfg!(windows));
    assert!(read(&["0,500,4,1,0,60,1,0"], &[]).unwrap().timing_point(0).is_some());
    assert_eq!(file_names(&folder), [taken.as_str()]);
    assert_eq!(std::fs::read(folder.join(&taken)).unwrap(), b"not ours");

    // C's `tmpfile` on Linux does not look at TMPDIR.
    if cfg!(windows) {
        use_temp_folder(&scratch.path("no such folder"));
        assert!(read(&["0,500,4,1,0,60,1,0"], &[]).is_none());
    }
}
