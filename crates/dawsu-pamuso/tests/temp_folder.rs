//! The names of the temp files, and folders that are hard on a C library.

use dawsu_test_support::{Scratch, file_names};
use std::path::Path;

/// Whether pamuso could read a timing line with this temp file.
fn reads_with(file: &Path) -> bool {
    dawsu_pamuso::read(&["0,500,4,1,0,60,1,0"], &[], || file.to_path_buf()).is_some_and(|reading| reading.timing_point(0).is_some())
}

#[test]
fn the_folder_may_have_any_name_but_has_to_be_there() {
    let scratch = Scratch::new("pamuso-temp-folder");
    let folder = scratch.path("太鼓 🥁 Барабан");
    std::fs::create_dir(&folder).unwrap();
    assert!(reads_with(&folder.join("_map.temp")));
    assert!(file_names(&folder).is_empty());
    assert!(!reads_with(&scratch.path("no such folder").join("_map.temp")));
}

#[test]
fn a_name_that_is_taken_stays_untouched_and_the_next_one_is_used() {
    let scratch = Scratch::new("pamuso-taken-names");
    let mut taken = Vec::new();
    // The answer of the third name is taken, the file itself for all others.
    for name in ["_map", "_map_2", "_map_3_answer", "_map_4", "_map_5", "_map_6", "_map_7", "_map_8", "_map_9"] {
        assert!(reads_with(&scratch.path("_map.temp")), "before {name} is taken");
        assert_eq!(file_names(scratch.dir()), taken, "before {name} is taken");
        taken.push(format!("{name}.temp"));
        std::fs::write(scratch.path(&format!("{name}.temp")), name).unwrap();
    }
    assert!(!reads_with(&scratch.path("_map.temp")), "all nine names are taken");
    assert_eq!(file_names(scratch.dir()), taken);
    for file in &taken {
        assert_eq!(std::fs::read_to_string(scratch.path(file)).unwrap(), file.strip_suffix(".temp").unwrap());
    }
}

/// Another window closed its file a moment ago, and something still has it open: the name is taken a little longer.
#[cfg(windows)]
#[test]
fn a_name_that_is_just_being_deleted_counts_as_taken() {
    use std::ffi::c_void;
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    unsafe extern "system" {
        fn SetFileInformationByHandle(file: *mut c_void, class: i32, information: *const c_void, size: u32) -> i32;
    }
    let scratch = Scratch::new("pamuso-deleted-name");
    let path = scratch.path("_map.temp");
    // 0x10000 is the right to delete.
    let file = std::fs::OpenOptions::new().write(true).create_new(true).access_mode(0x4001_0000).open(&path).unwrap();
    let delete = 1u8;
    // SAFETY: an open file and one byte, the size of FILE_DISPOSITION_INFO (class 4).
    assert_ne!(unsafe { SetFileInformationByHandle(file.as_raw_handle(), 4, (&raw const delete).cast(), 1) }, 0);
    let refused = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied, "Windows does not say that the file exists");
    assert!(reads_with(&path));
    drop(file);
    assert!(file_names(scratch.dir()).is_empty());
}

/// Windows of dawsu! that read the same map at the same moment use the same name. Each read gets its values:
/// a name that is taken or just being deleted only means the next number. Depends on the moment, so a mistake
/// shows in some runs only; the test above shows it in every run.
#[test]
fn many_reads_with_the_same_name_at_once_all_give_values() {
    const THREADS: usize = 4;
    const ROUNDS: usize = 200;
    let scratch = Scratch::new("pamuso-same-name");
    let path = scratch.path("_map.temp");
    let failed: usize = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..THREADS).map(|_| scope.spawn(|| (0..ROUNDS).filter(|_| !reads_with(&path)).count())).collect();
        threads.into_iter().map(|thread| thread.join().unwrap()).sum()
    });
    assert_eq!(failed, 0, "of {} reads", THREADS * ROUNDS);
    assert!(file_names(scratch.dir()).is_empty());
}
