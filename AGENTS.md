# AGENTS.md — dawsu! (`dawsu-rs`)

Rules for coding agents in this repo. Keep edits cross-platform (Windows, macOS, Linux), use LF line endings.

## Architecture invariants

- **Pure-Rust desktop app (`dawsu-native`).** All beatmap state, `.osu`/`.osb` parsing and byte-preserving writes, timing, snapping, undo/redo, compile/decompile, audio playback, export live in `crates/`; the desktop UI is pure-Rust `eframe`/`egui` under `apps/native/src/` (Tauri/Svelte deleted in W5-3 cutover). Keep domain and editing logic in `crates/`, not `apps/native/`.
- **osu!lazer is the behavioural oracle.** Verify osu! format, timing, slider, combo, audio decode behaviour against `E:/dawsu-source-cache/ppy-osu-131fe72` and `tools/lazer-oracle`. When lazer pin moves, re-run oracle and commit updated fixtures together.
- **Encapsulated Application view state (`ViewStateToken`).** Keep UI-observed `Application` fields `pub(crate)` in `crates/dawsu-application`; bump `view_revision` on every UI-visible mutation so `apps/native` detects changes in O(1) via `ViewStateToken` and `dawsu_application::view::SceneSnapshot`. Do not re-expose raw `pub` view fields or re-introduce per-frame full-scene scanning.
- **Keep the 60 Hz `egui` UI thread non-blocking.** Never run slow work (>16 ms: image/thumbnail decoding, VST3 scans/loads/bounces, pipe reads, `thread::sleep`, full-folder scans) synchronously inside `eframe::App::update` — spawn background workers with channel polling and cap GPU texture caches.
- **Crate boundary.** Keep workspace crate layout stable; add new crate only when heavy native dependency (ONNX, VST3) forces isolation. Keep `dawsu-foundation` zero third-party dependencies.
- **Layout menu freeze.** Leave `View > Layout...` untouched; only keep it from breaking.
- **Map & worktree safety.** Test against copied maps or `tests/fixtures/` only. Treat real osu! installs and `E:/GitHub/dawsu-drum-corpus` as read-only. Never modify sibling worktrees (`E:/GitHub/dawsu-rs-*`) or delete branches checked out in another worktree.
- **Audit guardrails (`E:/Obsidian/Workspace/dawsu-rewrite/research/ponytail-audit-2026-12-02.md`):**
  - **Atomic writes & path safety:** Use `dawsu_foundation::safe_write` for persisted JSON/data/exports — never delete-then-rename on Windows or raw `fs::write` over live files. Require `rfd` picker or canonical root containment check for user-supplied load/write paths; never slice UTF-8 strings at raw byte indices (`as_bytes().get(..)` / char-boundary check).
  - **Unsafe / Win32 / RT audio:** Never hold `&*ptr` across `&mut *ptr` or form `&mut` over cross-process SHM (use raw field pointers); declare Win32 event handles *before* COM audio clients that borrow them (`Release()` before `CloseHandle()`); sanitize `NaN`/`Inf` to `0.0` before and after audio limiting/DSP; call `strip_unc_prefix` before `ShellExecuteW`.
  - **Workers & cleanup:** Guard in-flight flags (`reading`, `writing`) with drop guards (never wedge on panic); never cache fallible init in `OnceLock<Result<...>>`; abort stale-sample cleanup whenever sibling-diff `reservations` fail.

## Verification

Run relevant checks while iterating, and handoff gate before PR/merge:

- **One-command verifier:** `node tools/verify-handoff.mjs --auto` (`--nextest` uses `cargo-nextest`; runs Clippy + `cargo test --workspace --locked` + `cargo build -p dawsu-native --locked`).
- **Single gate owner:** implementer runs targeted tests during TDD + full gate once before handoff; `/ready-review` runs only touched tests unless editing code; orchestrator skips re-running an unchanged green gate.
- **Rust Clippy (CI gate):** `cargo clippy --workspace --all-targets --locked -- -D warnings`
- **Rust workspace:** `cargo test --workspace --locked`
- **Native editor build:** `cargo build -p dawsu-native --locked`
- **osu!lazer oracle** (when changing format/timing/hitsound rules or fixtures):
  `dotnet run -c Release --project tools/lazer-oracle -- tests/fixtures/lazer-oracle tests/fixtures/save-pack tests/fixtures/oracle-cases`

`.github/workflows/windows-checks.yml` is currently disabled manually on GitHub, so run local Clippy + `cargo test --workspace --locked` + `cargo build -p dawsu-native --locked` on every Rust/Cargo/asset/config change (and oracle when it applies).

**Native GUI smoke check (Windows, replacing retired Tauri `everyday-check.mjs`):** `tools/everyday-check.mjs` drove the removed Tauri WebView2 over CDP and was retired (`verify-handoff.mjs --with-everyday` reports `SKIP`). Until a native GUI driver (`egui_kittest` or AccessKit UI Automation) exists, run a manual checklist on a **copied** map in built `dawsu-native.exe` after UI/workflow changes (open map, menus/shortcuts, snap, place/move/delete hit, undo/redo, panels/dialogs, Save + verify files on disk) and paste results in PR (decided 2026-12-01).

**Merge gate (Yoge, 2026-11-21; updated 2026-12-01):** nothing merges into `main`, by person or agent, unless (1) workspace Clippy + tests + `dawsu-native` build pass and, on UI/workflow changes, the manual native checklist on a copied map passes on that exact commit (paste checklist + commit id in PR) and (2) every code/config PR has independent pre-merge review (`/ready-review`, default Orchestrator (Neon)) with a structured `READY` review comment posted on the GitHub PR (reviewer, audited SHA, verdict, findings/fixes, checks; only trivial docs/typo PRs may opt out with `Review skipped: docs/typo-only`). Verify the GitHub comment covers current head immediately before merging; re-review if non-trivial code commits follow. Never merge in same step that opens PR.

**Git & docs hygiene:** Run `git fetch origin` before committing or pushing to `main`. Merge `--ff-only` in `dawsu-rs-main`, push, then `checkout --detach origin/main` in feature worktree before `git branch -d`. Refresh `E:/Obsidian/Workspace/dawsu-rewrite/now.md` (and local gitignored `NOW.md` if used) and keep `AGENTS.md` in `caveman-compress` terse format.

**Windows notes:** For fresh worktrees run `pwsh -NoProfile -ExecutionPolicy Bypass -File tools/setup-worktree.ps1` (junctions `target/` to `E:/dawsu-build/`, keeps `C:` free, pre-starts `sccache`). User-level `CARGO_TARGET_DIR` (`E:/dev-caches/cargo-target`, auto-resolved by `verify-handoff.mjs`) holds the running `dawsu-native.exe`; when building while the editor is open or in 2-wide parallel worktree waves, set `CARGO_TARGET_DIR=<worktree>\target` so Cargo does not collide on `.cargo-lock` or a locked `dawsu-native.exe`. Both `setup-worktree.ps1` and `verify-handoff.mjs` run `sccache --start-server` before Cargo to prevent Windows port-bind races (`os error 10048`). Machine `~/.cargo/config.toml` configures `sccache` (`SCCACHE_DIR=E:/dawsu-build/sccache`), `rust-lld`, and `LIBCLANG_PATH` (`E:/Claude/drum-onnx/venv311/Lib/site-packages/clang/native`); keep `TEMP`/`TMP` and build/temp artifacts on `E:/dawsu-build/tmp`. NTFS dir mtime: never trust `DirEntry::metadata()` (`FindNextFileW` reads stale parent `$I30` cache) — filter with `entry.file_type()` and call `fs::metadata(&path)` for live mtime; sleep `>=30 ms` in mtime-mutation tests (~15.6 ms Windows clock tick).

## Context pointers

Read only reference matching task:

- **Feature parity matrix & docs:** [docs/FEATURE-COVERAGE.md](docs/FEATURE-COVERAGE.md), [docs/PRODUCT.md](docs/PRODUCT.md), [docs/DESIGN.md](docs/DESIGN.md), [README.md](README.md)
- **Agent skills & review prompts:** [.agents/](.agents/) (`skills/`, `agents/`, `skills.json`)
- **Oracle tool & `--audio` mode:** [tools/lazer-oracle/README.md](tools/lazer-oracle/README.md)
- **Design vault (ADRs, active sprint, UI spec, module map):** `E:/Obsidian/Workspace/dawsu-rewrite/` (`DECISIONS.md`, `now.md`, `design/ui-spec.md`, `architecture/module-map.md`) — read when changing architecture, UI layout, or domain rules.
