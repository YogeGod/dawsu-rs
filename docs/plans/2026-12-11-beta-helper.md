# Beta-user helper: implementation plan (SUPERSEDED)

> Superseded on 2026-12-12 by [2026-12-12-public-beta-helper.md](2026-12-12-public-beta-helper.md): the owner asked for one public exe with the chat and checklist behind a developer setting.

Status: draft, 2026-12-11. No code yet. Source: owner decision "Beta-user helper" (`E:\Obsidian\Workspace\dawsu-rewrite\DECISIONS.md`, 2026-12-11). This plan changes the "test builds only" release proof (helper plan section 3.9), so it needs a red-team review (`/plan-review`) and the owner's yes before any code.

## 1. Goal and non-goals

**Goal.** Beta users of dawsu! can send the owner a good bug report or UI idea from inside the app, without a server and without a key in the app. The helper pre-fills a GitHub issue (text + app info) and opens it in the user's browser. The user attaches the GIF and presses Submit. The user sees everything before it is sent.

Parts in the beta helper:
- Record a bug: drag a box, Record 5 s, note. Saves PNG frames + GIF locally (as today).
- Point at it: pick a widget, its name goes into the issue text.
- UI ideas: idea text + optional pick or box picture. No mockups.
- The mascot and its speech bubbles (PUBLIC line set, `quips.rs` `LineSet::Public`).

**Non-goals.**
- No Claude chat, no "What to test" checklist, no mockups, no `Send to queue`, no `dawsu-helper` CLI, no outbox/inbox files.
- No upload by the app. No GitHub token, OAuth or API call. No network code in the app at all for this feature.
- No settings reset: beta builds use the user's normal settings (the test-build `profile.rs` reset stays test-only).
- Stable releases (tags without `-beta`/`-alpha`) never contain any helper.

## 2. Current state (checked on `feat/gui-helper-astra`)

- One feature, `test-helper = ["dep:dawsu-test-helper"]` (`apps/native/Cargo.toml:18`, optional dep line 26). All helper UI is `#[cfg(feature = "test-helper")]` (`apps/native/src/debug_drawer.rs:5,23,111,113`, `apps/native/src/lib.rs:129`).
- Release proof (plan 3.9): `crates/dawsu-application/tests/architecture.rs:753` `gui_test_helper_stays_out_of_release_builds` checks the feature is optional and off by default (`:667`), that release paths never name `test-helper` (`:700`, `:762`), and that `checks.yml` uses it only in clippy/test/check steps (`:710`).
- Marker: `crates/dawsu-test-helper/src/marker.rs` `DAWSU_TEST_HELPER_MARKER`. `release.yml:76-83`, `:170-177`, `:250-257` fail when a built exe holds it; so do `tools/package-*.ps1/.sh`.
- `release.yml` builds every pushed tag (`on: tags`, line 3-5); `prerelease:` is set only for `-alpha` tags (line 313). Beta tags (`v2.0.0-beta.N`) build through the same jobs.
- Test-build-only parts: `profile.rs` (own settings folder, reset per build), window title `dawsu! TEST` (`apps/native/src/test_helper/mod.rs:48`), worker + mailbox channel to Claude (`worker.rs`, `dawsu_test_helper::mailbox`), checklist and ideas-queue flows.
- Bug data: `dawsu_test_helper::bug::write_bug` (`crates/dawsu-test-helper/src/bug.rs:172`) writes frames, GIF, note, `state.json` (`AppState`, `bug.rs:29`). `AppState.map_path` is the full map path (`display_path`), which holds the Windows user name.
- Opening a browser: `dawsu_application::folders::open_external_url` (`crates/dawsu-application/src/folders.rs:99`) validates `https://` and calls `ShellExecuteW` / `open` / `xdg-open`. Must run on the UI thread (STA note, line 95-98). Existing use: privacy link `apps/native/src/prefs.rs:333`.
- Opening a folder: `folders::open_directory` (`folders.rs:41`).

## 3. Design

### 3.1 Build flavour

- New feature `beta-helper` in `apps/native/Cargo.toml`, also optional, also off by default. It turns on `dep:dawsu-test-helper` with that crate's new feature `beta`, which compiles out the mailbox, CLI-facing protocol, checklist and mockup code paths.
- `test-helper` and `beta-helper` are exclusive: `compile_error!` when both are on.
- A second marker, `DAWSU_BETA_HELPER_MARKER`, in the beta build only. The test marker must not be in a beta exe.
- In the app, the plugin reads one `const FLAVOUR: Flavour` (`Test` or `Beta`). Tabs, More menu items and line set follow it: Beta shows Record a bug, Point at it, UI ideas; line set `Public`; no "Claude: listening" line; title stays `dawsu!` (no `TEST`).

### 3.2 Delivery: pre-filled GitHub issue

```mermaid
flowchart TD
  U[Beta user] -->|Record / Point at it / UI idea| H[Beta helper in dawsu!]
  H -->|frames, GIF, note, state.json| F["%LOCALAPPDATA%/dawsu-rs/beta-helper/bugs/&lt;id&gt;/"]
  H -->|"Preview issue" panel: title + body, editable| P[User reads and edits]
  P -->|"Open on GitHub"| B["open_external_url(issues/new?title=..&body=..)"]
  P -->|"Show the GIF"| E["open_directory(bug folder)"]
  B --> G[GitHub new-issue page in the browser]
  E -->|user drags clip.gif| G
  G -->|user presses Submit| I[Issue on YogeGod/dawsu-rs]
```

- URL: `https://github.com/YogeGod/dawsu-rs/issues/new?template=beta-report.md&title=<enc>&body=<enc>`, percent-encoded. Labels come from the issue template (query `labels=` needs repo rights the reporter may not have).
- Body (plain Markdown): the user's note; "Pointed at: <label>"; app version + build; OS; window size in points and pixels, scale; screen and mode; unsaved changes yes/no; selection count; "Attach clip.gif from the folder that just opened." Never the map path; at most the `.osu` file name, and only if the user ticks "Include the map file name".
- Size cap: keep the URL under 8,000 bytes (GitHub and browsers cut longer URLs). If the note makes it longer, the body is cut with "(note shortened; paste the rest)" and the full note is copied to the clipboard too.
- The "Preview issue" panel shows the exact text before the browser opens. Nothing leaves the PC until the user presses Submit on GitHub.
- A repo issue template `.github/ISSUE_TEMPLATE/beta-report.md` (labels `beta`, `from-helper`).

### 3.3 Release proof changes (replaces "test builds only" in plan 3.9)

1. `architecture.rs`: both features optional, neither reachable from `default`, never both on; release paths still never name `test-helper`; they may name `beta-helper` only in the beta job.
2. `release.yml`: stable tags build without any helper (unchanged). Beta tags (`-beta.`) build with `--features beta-helper`. Every job still fails on `DAWSU_TEST_HELPER_MARKER`. Stable jobs also fail on `DAWSU_BETA_HELPER_MARKER`; beta jobs fail when it is missing.
3. `package-release.ps1` / `package-*.sh`: same two checks, keyed on the version string (`-beta.` or not).
4. `prerelease:` (release.yml:313) also becomes true for `-beta` tags, so a beta never shows as the latest stable release. (Owner question: beta.1/.2 shipped without this.)
5. `cargo tree -p dawsu-native -e normal` without features still has no `dawsu-test-helper`.

## 4. Tasks (each tests-first)

| # | Task | Acceptance criterion | Verified by |
|---|---|---|---|
| B1 | Release proof first: `beta-helper` feature (empty), exclusive with `test-helper`, beta marker, architecture test rows, release.yml + package script checks | Red then green: test fails while `beta-helper` is reachable from default or both features can be on; stable package refuses a beta-marker exe; beta package refuses a test-marker exe | `cargo nextest run -p dawsu-application --test architecture`; `node --test tools/verify-handoff.test.mjs` with scratch exes |
| B2 | Crate split: `dawsu-test-helper` feature `beta` builds bug + recording + ideas store only | `cargo check -p dawsu-native --features beta-helper` green; the mailbox, listener and checklist modules are behind `#[cfg(not(feature = "beta"))]`, so a beta exe cannot write an outbox file; clippy `-D warnings` both flavours | Commands in section 6 |
| B3 | App flavour: tabs, More menu, title, `LineSet::Public`, no profile reset, no worker mailbox | Smoke tests in a beta harness: only the 3 tabs exist; no Chat/Checklist labels; settings folder is the normal one; bubble text is in the public set | `cargo nextest run -p dawsu-native --features beta-helper` |
| B4 | Issue builder (pure function in `dawsu-test-helper`): `issue_url(report, include_map_name) -> (String, Option<String> clipboard_rest)` | Unit tests: percent-encoding round-trip; no full path ever (a path with a user name in it never appears); URL <= 8,000 bytes with a 20 KB note; template parameter present; non-ASCII note survives | `cargo nextest run -p dawsu-test-helper --features beta` |
| B5 | Preview panel + "Open on GitHub" + "Show the GIF" | Smoke: Open calls the browser seam once with the built URL (fake seam in tests); Show the GIF opens the bug folder; nothing is opened before the button | beta harness smoke tests |
| B6 | UI ideas in beta: idea + pick/box picture, same issue flow (box picture: "attach context.png") | Smoke: no Create mockup / Send to queue buttons; Open on GitHub builds an idea-type issue | beta harness smoke tests |
| B7 | Docs: wiki page for beta users (what is sent, what is not), PRIVACY.md line, issue template | Docs name every field in the body; privacy line says nothing is sent until Submit | `/ready-review` docs pass |

Order: B1 first (it is the safety net), then B2, B3, B4, B5, B6, B7. About 14 hours in total (B1 3 h, B2 2 h, B3 2.5 h, B4 1.5 h, B5 2 h, B6 1.5 h, B7 1.5 h).

## 5. Risks and mitigations

- **A test build ships as a beta, or a beta helper ships in a stable release.** Two markers, checked in every job and package script (B1), before any feature code.
- **Private data in a public issue.** Map path holds the Windows user name; the body uses no paths at all (B4 test). The GIF can show anything in the box; the user sees it before attaching. The preview shows the exact text.
- **URL too long or cut by the browser.** 8,000-byte cap with clipboard fallback (B4).
- **Reporter has no GitHub account.** The issue page asks them to sign in; the wiki says so. Fallback: "Show the GIF" + "Copy report text" so they can post on Discord or the osu! forum thread.
- **Spam or duplicate issues.** One issue per press; the issue template asks to search first. No automation posts anything.
- **Mascot picture in public builds.** Owner decision (2026-12-11, "Mascot final, revised") keeps the current picture in all builds; no change here.
- **Two features that refuse each other break `--all-features`.** If `beta-helper` and `test-helper` cannot be on together (`compile_error!`), any `cargo ... --all-features` step fails. The red-team checks `tools/verify-handoff.mjs`, the CI workflows and the release jobs for such a step before B2.
- **`open_external_url` must run on the UI thread** (folders.rs:95-98): call it from the button handler, not the worker.
- **Issue-roast comments** (separate owner decision) run on every new issue; they must roast only the owner, never the beta reporter. Out of scope here; listed so the template text does not invite roasts of the reporter.

## 6. Verification commands

- `cargo nextest run -p dawsu-test-helper --features beta`
- `cargo nextest run -p dawsu-native --features beta-helper`
- `cargo clippy -p dawsu-native --features beta-helper --all-targets -- -D warnings` (and the same with `test-helper`)
- `cargo nextest run -p dawsu-application --test architecture`
- `node tools/verify-handoff.mjs --auto`
- Manual on a copied map, beta build: record a bug, press Open on GitHub, check the page text, check no path is in it, attach the GIF, do NOT submit (use a fork or a test repo for one real submit).

## 7. Open questions for the owner

1. Mark `-beta` tags as GitHub pre-releases (`release.yml:313`)? Recommend yes: a beta should not show as "Latest".
2. Map file name in the issue: off by default with a tick box, or never? Recommend off by default with the tick box.
3. Issue repo: `YogeGod/dawsu-rs` issues, or a separate feedback repo? Recommend the main repo with a `from-helper` label.
4. Keep the mascot speech bubbles on in beta by default, with "Mute mascot" in More? Recommend yes.
