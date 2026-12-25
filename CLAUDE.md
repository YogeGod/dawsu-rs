@AGENTS.md

# dawsu-rs — Agent Operating Manual

Windows Rust + egui 0.37 osu! hitsounding & keysounding DAW (GitHub `YogeGod/dawsu-rs`; local checkout path in `AGENTS.local.md`). The UI app is `apps/native` (package `dawsu-native`).
Model policy (owner, 2026-12-25):
- **Orchestrator** (the thread the owner talks to, at max effort): plans, evaluates and analyses. It hands over the code and the reviews.
- **Code:** Opus 5.6 (`opus`) agents at `medium`, never higher (`low` on `crate-scout`). Code that decides what a sound is, and listening tests: GPT-6.3 Astra (see `AGENTS.md`, Listening test).
- **Plan and PR reviews:** one fresh Gemini 4 Neon agent at `xhigh`. GPT-6.3 Astra at `xhigh` reviews next to it only when the change is complex and has a wide reach, and takes over when Neon has no usage left. Two reviewers at once count as one review.

## Build & Verify Commands (Prefer Targeted Crate Scope)
On the owner's PC, run these through the build line (see Owner rules). Leave out the two check commands when the tests compile the same crates.
- Fast check: `cargo check -p <crate> --message-format=short`
- Workspace check: `cargo check --workspace --tests --message-format=short`
- Crate tests: `cargo nextest run -p <crate>` (or `cargo test -p <crate> --quiet`)
- Headless UI gate: `cargo nextest run -p dawsu-native` (GPU group serialized in `.config/nextest.toml`)
- Lint: `cargo clippy --workspace --all-targets -- -D warnings`
- Feature-gate check: `cargo check -p dawsu-native --no-default-features` (a `--workspace` check still builds the editor with osu!'s default sounds)

## Non-Negotiable Guardrails
1. **ADR 0024 Crate Boundaries**: `dawsu-audio` and `dawsu-osu-format` must NEVER depend on the UI app `dawsu-native`. Keep presentation in `apps/native`, orchestration/snapshots/undo in `dawsu-application`, rules/matching/diagnostics in `dawsu-hitsounding`, keysound domain in `dawsu-keysounding`, DSP/clock in `dawsu-audio`, VST3/SF2/SFZ in `dawsu-audio-instruments`, `.osu` AST/round-trip in `dawsu-osu-format`.
2. **Scope & osu! RC Compliance**: Drum Detection and Node Graph are permanently REMOVED (osu! RC forbids generative/automated hitsound placement). Retain `+ Stem` (local CPU stem separation + `T` toggle) strictly as a read-only listening/waveform aid—it must NEVER generate or place hits.
3. **File Safety & Licensing**: Opening a mapset never edits its files. Store backups, Shared Base, stems, and logs in `%LOCALAPPDATA%\dawsu-rs`. Keep untouched `.osu` lines byte-identical on Save. Keep CC BY-NC default osu! samples isolated under `assets/osu-defaults-cc-by-nc/` behind `bundle-osu-defaults`.
4. **Windows Path Hygiene**: Strip `\\?\` prefixes from `fs::canonicalize` before rendering paths in UI.
5. **No Weakened Tests / No `cargo clean`**: Never delete or weaken tests to pass gates. Never run `cargo clean`.

## Compact Instructions
When compacting, preserve: the current task and its plan file, the branch, the modified file list, exact test/clippy failures, and any open ADR/RC constraints.

## Owner rules
- **PR branches may be pushed.** Every change merges into `main` through a GitHub PR, except rule and docs changes (next line). Use the T3 Code pull request tools. Never force push.
- **Rule and docs changes skip the PR (owner, 2026-12-23).** When a change touches only Markdown files, commit it on current `origin/main` and push it straight to `main`, with no PR, full gate or review. Run `git diff --check` first. Anything else in the same change, such as code, scripts, settings or CI, needs the PR.
- **PR text in plain English (owner, 2026-12-23).** Gemini Helium at medium effort (`antigravity` / `gemini-helium`, `thought_level: "medium"`) rewrites the title and description of every pull request in plain English. Give it the facts, with every limit and everything that was not tried, and compare its text with them before posting. The review comment of the merge gate keeps its form.
- **One thread builds at a time (owner, 2026-12-23).** When several threads work on this repo, one builds and tests. Another may write code meanwhile, without cargo builds or tests. The owner, or the thread they put in charge, sets the order. A paused thread commits its work, stops its own background tasks and waits for GO.
- **Builds on the owner's PC** go through the build line of the `dawsu-parallel-builds` skill: one queued command per work folder, and no separate compile check when the tests compile the same crates. Never download, unpack or run internet files in `E:\dev-caches`: the antivirus skips that folder.
- **One full check per merge, not per step (owner, 2026-12-23).** Small steps that build on each other share a PR when they are finished close together. Until the step below is settled, run only the tests of what you changed.
- **No other GitHub posts** (issue, gist, release, comment) unless the owner asked for it this session. Pull requests and their review comments are fine.
- **Commit only your own files**, named in the commit (`git commit -m "..." -- <files>`): others may have staged files.
- **Popups** only for required approvals, decisions the owner must make, or requested interviews. Finish verified work without a follow-up popup.
- **Plain words for the owner.** Anything said to the owner about the roadmap or a change follows `docs/queue/plain-words.md`.
- **Deviations.** When your build differs from the plan or an acceptance criterion, list it with the reason, and ask the owner if users see the difference.
- **UI-visible state** (status text, a pref, a mode flag): when you set or reuse it, search its other writers and screens. No later write may hide your value, and each screen that uses it shows its toggle and indicator.
- Never kill processes by pattern; stop only the pid you started.
- **New work and ideas** go in `backlog.md` in the design vault (`DAWSU_VAULT` or `AGENTS.local.md`).
- **Ravenseat was uninstalled (owner, 2026-12-23).** Do not run `ravenseat`. `CLAUDE.queue.md`, `queue.config.json` and the other files in `docs/queue/` are leftovers.
