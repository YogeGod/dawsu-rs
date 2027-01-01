# dawsu! project rules

These rules apply across the repository. Keep Windows, Linux working, macOS not supported right now. Use LF line endings.

## Before editing

- Read the local `AGENTS.md` files along the path to each file you plan to change. Check both locations when moving code.
- If the root contains `AGENTS.local.md`, read it for machine-specific settings. Keep those settings out of Git.
- Check `git status` and preserve unrelated work. Find the existing implementation and the tests that cover it.
- For UI text or user documentation, read the relevant [research](docs/research/) first.

## Where code belongs

Keep shared rules here. Put details that apply to one app, crate or native component in its own `AGENTS.md`.

### Applications (`apps/`)
- [Desktop app](apps/gui/AGENTS.md) - window management, rendering and user input.
- [CLI](apps/cli/AGENTS.md) - command-line arguments and terminal interaction (planned).

### Libraries (`crates/`)
- [User interface](crates/dawsu-ui/AGENTS.md) - reusable widgets, layouts and visual styles.
- [Application](crates/dawsu-application/AGENTS.md) - application state, commands and background tasks.
- [Audio](crates/dawsu-audio/AGENTS.md) - audio processing and playback.
- [Other crates](crates/) - each crate describes its responsibilities and allowed dependencies in its local rules.

### Native components (`native/`)
- [VST3 host](native/vst3-host/AGENTS.md) - native plug-in host.

### Testing (`tests/`)
- [UI workbench](tests/ui-workbench/AGENTS.md) - manual UI testing and visual inspection.
- [Architecture checks](tests/architecture/architecture.rs) - workspace boundaries and file limits.
- [Fixtures](tests/fixtures/) - shared test files.

## Refactoring and moving files

- Keep `apps/` for user-facing applications, `crates/` for reusable libraries and `native/` for native components.
- Keep all tests in the single repository-root `tests/`. Mirror each source package under `tests/apps/gui/` or `tests/crates/<package>/`, including its integration tests, helpers and package-specific fixtures.
- Put Rust unit tests under the corresponding `unit/` directory, mirroring `src/`. Use `tests/ui-workbench/unit/` for the workbench. Keep `#[test]` out of `src/`.
- In `crates/dawsu-application/src/live_sync_merge.rs`, load the test file as a child module to preserve test names and access to private items. Adjust the relative path for nested files.

  ```rust
  #[cfg(test)]
  #[path = "../../../tests/crates/dawsu-application/unit/live_sync_merge.rs"]
  mod tests;
  ```

- Register each integration test target with an explicit `[[test]]` entry in the owning `Cargo.toml`, using a manifest-relative `path`. Cargo does not discover these targets outside the package.
- Keep shared architecture checks in `tests/architecture/` and shared fixtures in `tests/fixtures/`. Mirror tools under `tests/tools/` and native components under [tests/native/](tests/native/README.md).
- Preserve existing behaviour when refactoring.
- When moving or renaming files, update imports, Cargo manifests, build scripts, CI workflows, documentation and architecture checks.
- Move the corresponding `AGENTS.md` with its module and update its references.
- Remove obsolete files and empty directories after moving their contents.
- Run the affected tests and verify that the workspace still builds.

### When renaming or moving a directory

- Move the entire directory, including its `AGENTS.md` and configuration files.
- Preserve the internal directory structure unless the refactor requires changes.
- Update all references to the old path, including:
  - Cargo workspace members and dependency paths.
  - Imports and module declarations.
  - Build scripts and CI workflows.
  - Tests, fixtures and architecture checks.
  - Documentation and relative links.
- Update local rules to reflect the new location and responsibilities.
- Search the repository for remaining references to the old path.
- Remove obsolete directories after verifying their contents were moved.
- Verify that the workspace builds and all affected tests pass.

## Architecture and safety

### Architecture

- Keep `apps/` focused on user interaction and application startup.
- Keep reusable logic and shared functionality in `crates/`.
- Keep platform-specific native components in `native/`.
- Keep all tests and shared testing tools in the repository-root `tests/`.
- Keep each crate focused on a single responsibility.
- Respect crate boundaries and avoid circular dependencies.
- Reuse existing functionality before adding new dependencies.
- Keep files below 600 lines where possible, with a hard limit of 800 non-test lines.

### Safety

- Never block the UI thread with expensive operations.
- Keep file handling, audio processing and background tasks separate from UI rendering.
- Use atomic writes when saving or exporting user data.
- Validate file paths and external input before use.
- Preserve existing user data when an operation fails.
- Avoid unsafe Rust unless necessary and document its safety requirements.
- Handle errors explicitly and release resources correctly.
- Never run destructive tests on real user files or installations.
- Use copied beatmaps or files from `tests/fixtures/` for testing.

## Verification & merge gate

### Verification

- Run `node tools/verify-handoff.mjs --auto` before handing off changes.
- Run `node tools/verify-handoff.mjs` for a full verification before releases.
- Run the affected tests during development.
- Ensure formatting, Clippy and architecture checks pass.
- Verify osu! format, timing and hitsound changes against the osu!lazer oracle.
- Verify UI changes with automated smoke tests and the UI workbench when needed.
- Manually test saving and exporting changes using copied beatmaps.
- Never claim a check passed without running it.

### New tests

- A new test checks something that a mapper would see, hear or find in the files. Work that gets lost, a wrong sound, a crash, a file that is not read, an edit that touches too much, and safety always need one.
- Look for a test of the same thing first, and add your check there. Write a new test only for a new story. One test is one story of at most about 60 lines.
- Write no tests for the wording of a label, a color, a size in pixels, a default number, or a helper that a bigger test already runs.
- The name says what the mapper notices.

### Merge gate

- Require successful verification on the exact commit being merged.
- Require an independent code review for code and configuration changes.
- Record the review verdict, commit SHA, verification results and remaining risks on the pull request.
- Resolve blocking issues before merging.
- Recheck changes made after review.
- Never merge a pull request in the same step that opens it.
- Use fast-forward-only merges when merging locally.
- Markdown-only changes may go directly to `main`.
- Check the CI results after merging and address any failures.

## Handoff

- Summarize what changed and why.
- Explain any remaining issues, limitations or risks.
- Provide clear steps for manual verification when needed.
- Clearly distinguish completed work from pending work.
- Never claim unfinished or unverified work is complete.

## References

- [README](README.md) - project overview and getting started.
- [Development](docs/DEVELOPMENT.md) - development environment and build instructions.
- [Product](docs/PRODUCT.md) - product goals and scope.
- [Design](docs/DESIGN.md) - interface design and visual guidelines.
- [Feature coverage](docs/FEATURE-COVERAGE.md) - supported and missing features.
- [Code tour](docs/code-tour.md) - codebase structure and responsibilities.
- [Research](docs/research/) - osu! terminology and user research.
- [Testing guidelines](docs/good-tests.md) - writing effective tests.
- [Test fixtures](tests/fixtures/) - shared test resources.
- [osu!lazer oracle](tools/lazer-oracle/README.md) - behaviour verification against osu!lazer.
- [Verification guide](docs/testing/verification.md) - verification commands and procedures.
