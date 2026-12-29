# dawsu-osu-format

Layer 2 osu! file adapter: byte-preserving `.osu` parser/writer (`OsuFile`), case-insensitive mapset folder index (`FolderIndex`, `check_map_path`), `.osz` archive import/export (`osz`), and the zip container of `.dawsuhs` project files (`project_archive`; what goes in is `dawsu-application`'s `project_file`).

- Depend only on `dawsu-foundation`, `dawsu-pamuso` (workspace boundary enforced by `crates/dawsu-test-support/tests/architecture.rs`) and `zip`. Never depend on domain crates, `dawsu-application`, or UI toolkits.
- Preserve every untouched line, BOM, CRLF/LF line ending, section/key order, number spelling, `[Events]`, `[Colours]`, and unknown key byte-for-byte on write; publish files through `dawsu_foundation::safe_write`.
- Enforce path safety via `check_map_path` and skip symlinks and internal staging entries in `osz` collection; test only on disposable copies or `tests/fixtures/`.
- Split `src/file.rs` (legacy >800 LOC ratchet) before adding new features; verify format/timing changes against `tools/lazer-oracle` (`.agents/skills/osu-oracle-workflow/SKILL.md`).
- Verify changes with `cargo test -p dawsu-osu-format --locked`.
