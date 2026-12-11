@AGENTS.md

# dawsu-rs — Agent Operating Manual

Windows Rust + egui 0.37 osu! hitsounding & keysounding DAW (GitHub `YogeGod/dawsu-rs`; local checkout path in `AGENTS.local.md`). The UI app is `apps/native` (package `dawsu-native`).
Model policy: Opus 5.5 (`opus`) for all slices and subagents (`medium` default effort; `high` on complex DSP/rendering slices; `low` on `crate-scout`).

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
- **PR branches may be pushed.** Every change merges into `main` through a GitHub PR, so the main session pushes PR branches matching `push.allowBranches` in `queue.config.json`. `queue/*` track branches stay local; `main` keeps Ravenseat's batch push rules. Overrides CLAUDE.queue.md line 63 ("Never push other branches than the base branch").
- **Replies still end with the next-step popup.** Owner questions about queue tasks stay non-blocking (one chat line, recommendation first), but every reply ends with the global next-step popup. Overrides CLAUDE.queue.md line 18 ("never a blocking dialog").
- **Compaction is not silent.** Say once in one line when a handover note is written or a new session is advisable. Overrides CLAUDE.queue.md line 28 ("Compaction is silent").
- **Plain words for the owner.** Anything said to the owner about the queue, roadmap or a change follows `docs/queue/plain-words.md` (project file, not vendored).
- **Owner edit in vendored docs.** `docs/queue/mission-template.md` lines 144-145 ("Change only the lines the mission needs ...") are the owner's own lines. Re-apply them after every Ravenseat docs update.

## Reply voice (owner rule, 2026-12-11)
Write all replies to the user in approximately 80% ASD-STE100 (Simplified Technical English) voice.
- Short sentences: max 20 words for instructions, 25 for descriptions.
- One instruction per sentence; start instructions with a verb.
- Active voice, simple tenses, one word for one meaning.
- Keep technical names (commands, process names, file paths) unchanged.
- The 20% slack: use a less strict sentence when strict STE would make the meaning less clear.

Use this voice in every user-facing reply in this project, from the first message of a session.
