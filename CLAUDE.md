@AGENTS.md

# dawsu-rs — Agent Operating Manual

Windows Rust + egui 0.37 osu! hitsounding & keysounding DAW (GitHub `YogeGod/dawsu-rs`; local checkout path in `AGENTS.local.md`). The UI app is `apps/native` (package `dawsu-native`).
Model policy: Opus 5.6 (`opus`) for all slices and subagents (`medium` default effort; `high` on complex DSP/rendering slices; `low` on `crate-scout`). Plan and PR reviews: Opus 5.6 at `xhigh` in a fresh session (owner, 2026-12-22).

## Build & Verify Commands (Prefer Targeted Crate Scope)
- Fast check: `cargo check -p <crate> --message-format=short`
- Workspace check: `cargo check --workspace --tests --message-format=short`
- Crate tests: `cargo nextest run -p <crate>` (or `cargo test -p <crate> --quiet`)
- Headless UI gate: `cargo nextest run -p dawsu-native` (GPU group serialized in `.config/nextest.toml`)
- Lint: `cargo clippy --workspace --all-targets -- -D warnings`
- Feature-gate check: `cargo check --workspace --no-default-features`

## Non-Negotiable Guardrails
1. **ADR 0024 Crate Boundaries**: `dawsu-audio` and `dawsu-osu-format` must NEVER depend on the UI app `dawsu-native`. Keep presentation in `apps/native`, orchestration/snapshots/undo in `dawsu-application`, rules/matching/diagnostics in `dawsu-hitsounding`, keysound domain in `dawsu-keysounding`, DSP/clock in `dawsu-audio`, VST3/SF2/SFZ in `dawsu-audio-instruments`, `.osu` AST/round-trip in `dawsu-osu-format`.
2. **Scope & osu! RC Compliance**: Drum Detection and Node Graph are permanently REMOVED (osu! RC forbids generative/automated hitsound placement). Retain `+ Stem` (local CPU stem separation + `T` toggle) strictly as a read-only listening/waveform aid—it must NEVER generate or place hits.
3. **File Safety & Licensing**: Opening a mapset never edits its files. Store backups, Shared Base, stems, and logs in `%LOCALAPPDATA%\dawsu-rs`. Keep untouched `.osu` lines byte-identical on Save. Keep CC BY-NC default osu! samples isolated under `assets/osu-defaults-cc-by-nc/` behind `bundle-osu-defaults`.
4. **Windows Path Hygiene**: Strip `\\?\` prefixes from `fs::canonicalize` before rendering paths in UI.
5. **No Weakened Tests / No `cargo clean`**: Never delete or weaken tests to pass gates. Never run `cargo clean`.

## Compact Instructions
When compacting, preserve: active slice ID from `roadmap-tasks.json`, modified file list, exact test/clippy failures, and any open ADR/RC constraints.

@CLAUDE.queue.md

## Ravenseat overrides (these win over CLAUDE.queue.md)
- **PR branches may be pushed.** Every change merges into `main` through a GitHub PR, so the main session pushes PR branches matching `push.allowBranches` in `queue.config.json`. `queue/*` track branches stay local; `main` keeps Ravenseat's batch push rules. Overrides "the orchestrator pushes only the base branch" and "No GitHub posts" in CLAUDE.queue.md for these PRs and their review comments. Use the T3 Code pull request tools for them: the push guard refuses `gh` writes.
- **Decision popups.** Keep routine queue updates non-blocking. Ask Ravenseat approvals (held steps, overrides) in chat (owner, 2026-12-23). The guard no longer stops all of these, so get the owner's yes in chat BEFORE you accept a surface or owner-log change, approve a helper agent, weaken a guard with `settings set`, edit a control file, call the board's API, or run any other command with `--by owner` or `--i-understand`. Use a popup only for other required approvals, decisions the owner must make, or requested interviews. Finish verified work without a follow-up popup.
- **Compaction is not silent.** Say once in one line when a handover note is written or a new session is advisable. Overrides "Compaction is silent" in CLAUDE.queue.md.
- **Plain words for the owner.** Anything said to the owner about the queue, roadmap or a change follows `docs/queue/plain-words.md` (project file, not vendored).
- **Owner edits in vendored docs.** `docs/queue/mission-template.md` has three owner blocks: "When your build differs from what a mission point ...", "Change only the lines the mission needs ..." and "Before writing a helper, rule or draw routine ... toggle and indicator". Re-apply them after every Ravenseat docs update.
- **Which Ravenseat docs to read.** Only `mission-template.md` and `plain-words.md` in `docs/queue/` are current. The other files there are old 0.22.1 copies; read those docs in the plugin: `~/.claude/plugins/cache/ravenseat/ravenseat/<version>/docs/` (`ravenseat --version` prints the version).
- **One Ravenseat install.** Install it once, at user scope. Do not enable it in `.claude/settings.json`: that gives every worktree its own copy, which then falls behind.
