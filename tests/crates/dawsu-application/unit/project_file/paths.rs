use super::*;

#[test]
fn a_name_is_the_last_part_of_every_kind_of_path() {
    for (path, name) in [
        (r"C:\VST3\Vital.vst3", "Vital.vst3"),
        ("C:/VST3/Synth.VST3/", "Synth.VST3"),
        (r"\\server\share\Kit.sf2", "Kit.sf2"),
        (r"\\?\C:\Kit.sf2", "Kit.sf2"),
        ("/home/me/Kit.sf2", "Kit.sf2"),
        ("C:Kit.sf2", "Kit.sf2"),
        ("Kit.sf2", "Kit.sf2"),
        (r"C:\", ""),
    ] {
        assert_eq!(file_name(path), name, "{path}");
    }
}

#[test]
fn a_token_reads_back_and_never_carries_a_folder() {
    let file = NeededFile { name: "Grand Piano.sf2".into(), size: 1234 };
    assert_eq!(token(&file), "dawsuhs:1234/Grand Piano.sf2");
    assert_eq!(read_token(&token(&file)), Some(file));
    for bad in ["dawsuhs:1/", "dawsuhs:1/../x.sf2", r"dawsuhs:1/\\server\x.sf2", "dawsuhs:1/C:x.sf2", "Kit.sf2", "dawsuhs:Kit.sf2"] {
        assert_eq!(read_token(bad), None, "{bad}");
    }
    assert!(!Path::new("dawsuhs:1234/Grand Piano.sf2").is_absolute() && !Path::new("Vital.vst3").is_absolute());
}
