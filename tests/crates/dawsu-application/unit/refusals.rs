use super::*;

/// The variant's name as `{:?}` shows it, without its fields.
fn variant<T: std::fmt::Debug>(value: &T) -> String {
    format!("{value:?}").chars().take_while(char::is_ascii_alphanumeric).collect()
}

fn assert_plain<T: std::fmt::Debug>(values: &[T], message: impl Fn(&T) -> String) {
    for value in values {
        let (name, text) = (variant(value), message(value));
        assert!(!text.contains(&name), "{text:?} shows the variant name {name}");
    }
}

#[test]
fn no_refusal_shows_a_variant_name() {
    assert_plain(&[Decompiled::UnsupportedMode { mode: 3 }, Decompiled::Cancelled], open);
    assert_plain(&[NewDiff::BlankName, NewDiff::VersionTaken, NewDiff::NameTaken], new_difficulty);
    assert_plain(&[GenerateOutcome::NameTaken, GenerateOutcome::VersionTaken, GenerateOutcome::Cancelled], generate);
    assert_plain(&[CopyOutcome::InvalidOptions("the leniency must be 0 or more".into()), CopyOutcome::Cancelled], copy);
    assert_plain(&[TargetOutcome::UnsupportedMode { mode: 1 }, TargetOutcome::Refused("turn on copying".into())], copy_target);
    assert_plain(
        &[
            OszImport::NotAnArchive("invalid Zip archive".into()),
            OszImport::TooLarge,
            OszImport::TooManyEntries,
            OszImport::UnsafeName("../a.osu".into()),
            OszImport::Cancelled,
        ],
        import,
    );
    assert_plain(&[OszExport::TargetInsideFolder, OszExport::Cancelled], export_osz);
    assert_plain(&[SaveOutcome::ChangedOnDisk], write);
    assert_plain(&[Refusal::NotUtf8, Refusal::NotFound, Refusal::RedLine, Refusal::WrongKind, Refusal::CannotFill, Refusal::LineBreak], line);
    let path = PathRefusal { path: "C:/a.wav".into(), reason: "absolute and network paths are not allowed" };
    assert_plain(&[path], file_name);
    assert_plain(&[SnapSpacingError::Zero, SnapSpacingError::LongAndFraction], |error| snap(2, 3, *error));
    assert_eq!(open(&Decompiled::UnsupportedMode { mode: 3 }), "This is an osu!mania difficulty. dawsu! edits osu!standard and osu!catch difficulties only.");
}
