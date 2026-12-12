# Public beta helper (owner task 2026-12-12)

Supersedes `docs/plans/2026-12-11-beta-helper.md` (two exclusive features, no chat in the beta exe). Owner brief, relayed by the main session: "make it ready for a beta release the public is going to use. Usable, tailored to noob end users who want to report bugs easily and fast and share their ideas. Turn it on and off with a setting in a menu. Ask at the start whether you want to use it. Explain a little, add explainer things. Instead of saying Onii-chan, say Yoge."

## 1. Goal and non-goals

Goal: a new dawsu! user can report a bug or share an idea in about 30 seconds, sees exactly what goes in the report, and nothing leaves the PC by itself.

Non-goals (first version): no upload, no server, no API key, no GitHub token.

> **Superseded 2026-12-12 (owner):** "everything on the GitHub, send it to the GitHub. If someone doesn't have an account, find a solution." Reports now go to GitHub issues: signed in with a GitHub App (device flow, public client id, token in the Credential Manager), or without an account through the relay in `tools/report-relay/` (Worker secrets only). No token or secret is in the exe or the repo. A build without the client id and relay address keeps the zip and prefilled-issue route. Nothing is sent without a click. No change to the release workflows or `package-release.ps1` in this task (see 5).

## 2. Build flavours

- New feature `beta-helper` in `apps/native/Cargo.toml`: the helper module, the mascot, Report a bug / Share an idea, the welcome question, intro cards, the Preferences switch and Help › Bug & idea helper.
- `test-helper = ["beta-helper"]` adds only the owner's test-build parts: the reset test profile (`profile.rs`), the `dawsu! TEST` title, and the developer tools on by default after the welcome Yes.
- The public beta exe is built with `--features beta-helper`.

## 3. Runtime settings (`Preferences.helper`, serde default, old files load)

| Field | Default | Meaning |
|---|---|---|
| `asked` | false | The welcome question was answered. Never asked again. |
| `enabled` | false | Mascot and panel show. Off: nothing drawn, no worker thread. |
| `developer` | false | Claude chat, What to test, UI ideas mockups, Point at it, Record a bug. |
| `intro_seen` | false | The 3 intro cards were shown once. |

The worker thread (Claude mailbox, checklist, ideas files) runs only when `enabled && developer`. A live toggle starts or stops it.

## 4. Report a bug / Share an idea

- One text box, a kind (bug or idea), and one checkbox per item: screenshot of the window (taken before the form opens), app version + OS, the last 4 KB of `crash.log`.
- The preview shows the exact text that goes in. The same redacted bytes go into the zip, the clipboard and the issue URL.
- Redaction: the Windows user name in any path (`C:\Users\<name>`, either slash, any case) and the bare user name become `<user>`.
- Save writes `%LOCALAPPDATA%\dawsu-rs\reports\<time>-bug.zip` on a short-lived thread (never on the egui thread). Then: Copy report, Open GitHub issue (prefilled `https://github.com/YogeGod/dawsu-rs/issues/new` URL, no paths, 8,000-byte cap with a short body fallback), Show the zip.
- Zip: the workspace `zip` crate (already used by `dawsu-osu-format`), no new dependency.

## 5. Left for later (owner)

- Shipping the helper in a tagged release: `package-release.ps1` refuses exes with the test marker; a beta release job needs its own proof (old plan task B1).
- Which tags are pre-releases (`release.yml:313`).

## 6. Checks

kittest smoke tests per item, unit tests for redaction, URL cap and zip contents, `cargo clippy --features beta-helper` and `--features test-helper` with `-D warnings`, `node tools/verify-handoff.mjs --auto`.
