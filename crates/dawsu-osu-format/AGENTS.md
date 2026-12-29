# dawsu-osu-format

Layer 2 osu! file adapter: byte-preserving `.osu` parser/writer (`OsuFile`), case-insensitive mapset folder index (`FolderIndex`, `check_map_path`), `.osz` archive import/export (`osz`), and the zip container of `.dawsuhs` project files (`project_archive`; what goes in is `dawsu-application`'s `project_file`).

- Depend only on `dawsu-foundation`, `dawsu-pamuso` (workspace boundary enforced by `crates/dawsu-test-support/tests/architecture.rs`) and `zip`. Never depend on domain crates, `dawsu-application`, or UI toolkits.
- Preserve every untouched line, BOM, CRLF/LF line ending, section/key order, number spelling, `[Events]`, `[Colours]`, and unknown key byte-for-byte on write; publish files through `dawsu_foundation::safe_write`.
- Enforce path safety via `check_map_path` and skip symlinks and internal staging entries in `osz` collection; test only on disposable copies or `tests/fixtures/`.
- `OsuFile::read`: a map from the disk, for its notes, timing lines or warnings. pamuso reads the lines it holds (`src/pamuso.rs` has the rule), `records.rs` the rest.
- `OsuFile::from_bytes`: bytes that are in memory already, anything that runs while the mapper edits, or only a setting. Never asks pamuso, gives no warnings.
- `OsuFile::to_bytes`: comparisons, checksums and checks. Never asks pamuso.
- `OsuFile::bytes_to_write`: every map dawsu! made that goes to the disk or into an `.osz`. The same bytes, with pamuso's text for its lines.
- `src/file.rs` is near the size limit: put new features into `src/file/`. Verify format/timing changes against `tools/lazer-oracle` (`.agents/skills/osu-oracle-workflow/SKILL.md`).
- Verify changes with `cargo test -p dawsu-osu-format --locked`.
