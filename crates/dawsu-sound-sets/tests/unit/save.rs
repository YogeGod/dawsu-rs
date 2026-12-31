use super::*;

#[test]
fn only_a_hard_link_the_drive_cant_make_asks_for_another_drive() {
    let io = |step: &'static str, source: std::io::Error| dawsu_foundation::Error::Io { step, path: PathBuf::from("Kick.dawsuset"), source };
    let drive = "This drive can't hold the library. Choose a library on an NTFS drive.";
    let plain = "Could not save Kick to the library. Check that another program is not using it.";
    assert_eq!(save_failure("Kick", &io("creating the file", std::io::Error::from(std::io::ErrorKind::Unsupported))), drive);
    let invalid_function = save_failure("Kick", &io("creating the file", std::io::Error::from_raw_os_error(1)));
    assert_eq!(invalid_function, if cfg!(windows) { drive } else { plain }, "ERROR_INVALID_FUNCTION is Windows' code");
    for source in [
        std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        std::io::Error::from_raw_os_error(5),
        std::io::Error::from_raw_os_error(112),
        std::io::Error::from(std::io::ErrorKind::AlreadyExists),
    ] {
        assert_eq!(save_failure("Kick", &io("creating the file", source)), plain);
    }
    assert_eq!(save_failure("Kick", &io("writing the temporary file", std::io::Error::from(std::io::ErrorKind::Unsupported))), plain, "only the link step");
}

#[test]
fn validate_save_selection_checks_bounds_order_silence_and_conflicts() {
    let osu = dawsu_osu_format::OsuFile::read(
        b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,8,0:0:0:60:\n256,192,1000,1,0,0:0:0:80:\n256,192,2000,1,0,0:0:0:100:\n".to_vec(),
    )
    .file;
    let dawsu_hitsounding::Decompiled::Done(hits) = dawsu_hitsounding::decompile(&osu, &[], &|| false, &mut |_, _| {}) else {
        panic!("decompile");
    };
    let normal = SampleIdentity::Standard {
        set: dawsu_foundation::SampleSet::Normal,
        sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Normal),
        index: dawsu_foundation::CustomIndex::new(0),
    };
    let clap = SampleIdentity::Standard {
        set: dawsu_foundation::SampleSet::Normal,
        sound: dawsu_foundation::Sound::Hit(dawsu_foundation::Hitsound::Clap),
        index: dawsu_foundation::CustomIndex::new(0),
    };
    // Out-of-bounds MomentId returns Refused without panicking.
    assert!(matches!(validate_save_selection(&hits, &[(MomentId(99), normal.clone())], "Kick"), Err(SaveSetError::Refused(_))));
    // Multi-time selection is refused.
    assert!(matches!(
        validate_save_selection(&hits, &[(MomentId(0), normal.clone()), (MomentId(2), normal.clone())], "Kick"),
        Err(SaveSetError::Refused(msg)) if msg.contains("one time")
    ));
    // Conflicting duplicate lane volumes at same timestamp are refused.
    assert!(matches!(
        validate_save_selection(&hits, &[(MomentId(0), normal.clone()), (MomentId(1), normal.clone())], "Kick"),
        Err(SaveSetError::Refused(msg)) if msg.contains("selected twice")
    ));
    // Deterministic ordering regardless of input slice order.
    let a = validate_save_selection(&hits, &[(MomentId(0), clap.clone()), (MomentId(0), normal.clone())], "  My Set ").unwrap();
    let b = validate_save_selection(&hits, &[(MomentId(0), normal.clone()), (MomentId(0), clap.clone())], "My Set").unwrap();
    assert_eq!(a, b);
    assert_eq!(a.name, "My Set");
    assert_eq!(a.lanes.len(), 2);
}
