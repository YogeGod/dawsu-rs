# AGENTS.md — dawsu! (`dawsu-rs`)

Repo rules for coding agents. Cross-platform (Windows, macOS, Linux), LF line endings. If gitignored `AGENTS.local.md` exists at repo root (and is not already loaded), read it for machine-local paths, build caches, and vault links.

## Architecture invariants

- **Pure-Rust desktop app (`dawsu-native`).** Beatmap state, `.osu`/`.osb` I/O, timing, snapping, undo/redo, compile/decompile, audio, and export live in `crates/`. `apps/native/src/` is `eframe`/`egui` rendering, input, and widgets only — keep domain/editing logic in `crates/`.
- **Crate boundaries & extraction.**
  - `dawsu-foundation`: zero third-party deps (stdlib only).
  - `dawsu-application`: **thin orchestrator** (session state, async job wiring, `ViewStateToken` snapshots, command dispatch). Do not add self-contained domain engines, heavy native/ML deps, or format parsers here.
  - `apps/timing` (`dawsu-timing`): the song timing tool, an app of its own. Of our crates it uses only `dawsu-timing-session` (open song, player, undo, work file), which uses `dawsu-timing` (beat finder, pure calculation).
  - **Pre-approved extractions** (extract freely with local `AGENTS.md` + `tests/architecture.rs` update): cohesive `dawsu-application` domains (like the existing `dawsu-sound-sets` and `dawsu-songs`). Other new crates need a brief boundary rationale.
  - `dawsu-media-pool`: audio-file search and a per-folder metadata cache. The Songs index has its own formats and cache lifecycle. Application owns sample analysis and editor actions.
- **File-size & module-split cap.** Target <=600, hard cap **800 non-test LOC** per `.rs` file (`#[cfg(test)]` excluded; standalone test files <=1,200 LOC). Never grow an existing >800-LOC file for new features — extract a focused submodule first (ratcheted in `crates/dawsu-test-support/tests/architecture.rs` with a +25 LOC hotfix margin on legacy files).
- **Encapsulated `Application` view state (`ViewStateToken`).** Keep UI-observed `Application` fields `pub(crate)`; bump `view_revision` on every UI-visible mutation so `apps/native` detects changes in O(1) via `ViewStateToken` and `SceneSnapshot`. Never add raw `pub` view fields or per-frame full-scene scans.
- **Non-blocking 60 Hz `egui` thread.** Never run >16 ms work (image/thumbnail decode, VST3 scan/load/bounce, pipe reads, `thread::sleep`, full-folder scans) inside `eframe::App::update`; use background workers + channel polling and cap GPU texture caches.
- **osu!lazer behavioural oracle.** Verify osu! format, timing, slider, combo, and audio decode against pinned osu!lazer (`tools/lazer-oracle`). When pin moves, re-run oracle and commit updated fixtures together.
- **Safety & audit guardrails:**
  - **Atomic writes & path safety:** Use `dawsu_foundation::safe_write` for persisted JSON/data/exports (never delete-then-rename on Windows or raw `fs::write` over live files). Gate user-supplied paths via `rfd` picker or canonical root containment. Never slice UTF-8 at raw byte indices. Test only on copied maps or `tests/fixtures/`; treat real osu! installs and external corpora as read-only.
  - **Unsafe / Win32 / RT audio:** Never hold `&*ptr` across `&mut *ptr` or form `&mut` over cross-process SHM (use raw field pointers). Declare Win32 event handles *before* COM audio clients that borrow them (`Release()` before `CloseHandle()`). Sanitize `NaN`/`Inf` to `0.0` before and after limiting/DSP. Call `strip_unc_prefix` before `ShellExecuteW`.
  - **Workers, cleanup & NTFS:** Guard in-flight flags (`reading`, `writing`) with drop guards (no panic wedge). Never cache fallible init in `OnceLock<Result<...>>`. Abort stale-sample cleanup whenever sibling-diff `reservations` fail. On NTFS, never trust `DirEntry::metadata()` (`$I30` cache) — filter with `entry.file_type()`, read live mtime via `fs::metadata(&path)`, sleep `>=30 ms` in mtime tests.

## Verification & merge gate

- **One-command gate:** `node tools/verify-handoff.mjs --auto`. It lints the workspace and tests only the crates the change can break. After a green run on a clean commit, the next run on that branch checks only what changed since. GitHub runs every step in full on each PR and on `main`. For a release, leave out `--auto` to check everything. See `.agents/skills/verify-dawsu/SKILL.md` for individual commands and corpus rules.
- **Single gate owner:** Implementer runs targeted tests during TDD + the gate once before handoff; `/ready-review` runs touched tests only unless editing code; orchestrator skips re-running an unchanged green gate.
- **Save waiting time (owner, 2026-12-23).** Commit first, then start the review while the gate runs. Collect all review fixes into one commit before the next gate run. Merge `main` into a branch only for a conflict or a change you need, never just to be up to date.
- **Leave existing tests alone (owner, 2026-12-25).** Do not modify a test unless its own logic is wrong. When a test fails, fix the code. New tests are fine. When the owner asked for different behavior, the old expectation is wrong: change only what that behavior needs.
- **Fewer, bigger test runs.** From 11 to 25 December, test commands took about 55 hours and full gates 21. In the runs that reported it, the tests themselves ran for 4.8 of 49.7 hours; most of the rest was compiling, linking and waiting.
  1. Finish the edits that belong together, then run one command with every changed crate in it (`cargo nextest run -p <a> -p <b>`), not one command per edit or per crate.
  2. Between edits to one crate, add `--lib` (or `--test <name>`), so only that test program is linked. Run the crate's full tests once before the gate.
  3. Start the gate when those tests pass and the format check is clean: 40 of 186 gates failed and cost about 7 hours.
  4. Do not poll a running build with `sleep`. Wait for its notification.
- **At most two reviews per merge (owner, 2026-12-23).** This replaces the re-review rules of the global `AGENTS.md` and of `/ready-review` in this repo.
  1. **One full review**, when the code compiles and the tests of the changed parts pass, not earlier.
  2. **One short second review** that reads only the fixes. Skip it when the fixes change only tests, comments or wording.
  3. **A third only when the second finds something serious:** a crash, lost work, a wrongly saved or exported map, or a security or audio-thread problem. Otherwise the implementer fixes what is left with a test, or puts it in `backlog.md`, and the green gate decides.
  - A merge from `main` needs no review of its own. A plan review does not count here.
- **osu!lazer oracle** (format/timing/hitsound/fixture changes): `dotnet run -c Release --project tools/lazer-oracle -- tests/fixtures/lazer-oracle tests/fixtures/save-pack tests/fixtures/oracle-cases`
- **Native GUI check (UI/workflow changes):** Automated headless smoke runs in `cargo test` via `egui_kittest` (`apps/native/src/smoke_tests/`). Changes to saving or exporting maps also need the manual checklist on a copied map in built `dawsu-native` before the merge, with results + commit SHA in the PR. For other window or picker flows, and for sound that only the running app shows, name in the PR what to try; the owner tries it in the installed app after the merge (owner, 2026-12-23).
- **Listening test (owner, 2026-12-25).** Needed when every test can be green and the change can still *sound* wrong: playback (start, stop, loop, seek, slower speed), Mixer and effects, instruments, sounds dawsu! writes or exports, and separated drums. Time, level, length, silence, format and which file plays are numbers: give those a normal test.
  1. **GPT-6.3 Astra writes and judges it**, because Claude cannot hear: a fresh session (`codex` / `gpt-6.3-astra`, medium effort, `serviceTier: "default"`) that did not build the change. Every other model hands over to it and calls its own results "measured", not "heard".
  2. **Before the merge:** the clips are made with the other tests of the change, the listening happens while the gate runs. No Astra usage left: write "not heard" in the PR with one thing for the owner to listen for, and merge.
  3. **How:** [listening-test.md](.agents/skills/verify-dawsu/listening-test.md).
  4. **Code that decides what a sound is** (Drum Map auto-detect, sample tags): Astra writes the code itself, by the answer key in [dawsu-sample-analysis](crates/dawsu-sample-analysis/AGENTS.md).
- **Merge gate:** Markdown-only changes go straight to `main` (see `CLAUDE.md`, Owner rules). Nothing else merges into `main` without (1) green local gate (+ the manual check for saving and exporting changes) on that exact commit, (2) independent pre-merge review (`/ready-review`) with a structured `READY` comment on the GitHub PR and (3) for a change to sound, its listening test. The comment names the head SHA, the reviewed commits, and each later commit that no reviewer read, with the reason. Never merge in the same step that opens a PR.
- **Short check after a test-only change (owner, 2026-12-23).** When the local gate (`--auto` counts, but not a run that stopped early) ran to the end on an earlier commit of the branch and every commit since changes only test code (`tests/` folders, `*_tests.rs`, `smoke_tests/`, `#[cfg(test)]` blocks), do not rerun the gate. On the new commit run `cargo fmt --all -- --check`, plus Clippy (`--all-targets --locked -- -D warnings`) and all tests of each crate with a changed test and of `dawsu-test-support`, and every gate step or test that failed. All green counts as the green gate for that commit. Any other change since that run, a merge from `main`, or a change to fixtures, `dawsu-test-support` or `tools/` needs the gate again. The PR comment names both commits.
- **Do not wait for GitHub's tests (owner, 2026-12-23).** When the local gate passed on that commit, merge without waiting for them. Steps `--auto` skips because nothing they test changed count as passed. Wait only when the change touches `.github/workflows/`, or when the local gate did not run or failed. A GitHub check that has already failed still blocks the merge until it is explained. After the merge, look at the result on `main` once and fix a failure first.
- **Git hygiene:** `git fetch origin` before committing/pushing `main`; merge `--ff-only`; never modify sibling worktrees or delete branches checked out elsewhere.
- **Pre-commit hook (opt-in):** `pwsh tools/install-git-hooks.ps1` copies `tools/git-hooks/pre-commit` into `.git/hooks` (`-Force` replaces other hook). Blocks `git diff --cached --check` errors (whitespace, conflict markers), staged files >5 MB and unformatted Rust code (`cargo fmt --all -- --check`).
- Never set `core.hooksPath`: it switches off the hooks in `.git/hooks`.
- Hook edited? Rerun installer with `-Force`.

## Context pointers

Read only what matches the task:
- **Crate-local rules:** `crates/*/AGENTS.md`, `apps/native/AGENTS.md`
- **Research (osu! vocabulary, hitsounder voice, roadmap source):** [docs/research/](docs/research/) — read before writing UI labels or user docs
- **Docs:** [docs/FEATURE-COVERAGE.md](docs/FEATURE-COVERAGE.md), [docs/PRODUCT.md](docs/PRODUCT.md), [docs/DESIGN.md](docs/DESIGN.md), [README.md](README.md)
- **Skills & reviewers:** [.agents/](.agents/) (`skills/`, `agents/`, `skills.json`)
- **Oracle tool:** [tools/lazer-oracle/README.md](tools/lazer-oracle/README.md)
- **Machine-local paths & vault (optional, gitignored):** `AGENTS.local.md`
