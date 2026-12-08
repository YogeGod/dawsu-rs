# Clients

Ravenseat is a Claude Code plugin, and the orchestrator is always a Claude Code session. Other coding clients only
run tracks or reviews, by hand, through the same pick, deliver and receive path as any task. Each client is an adapter
in `scripts/orchestrator/lib/clients/<client>/`, registered in `lib/clients/index.js`.

| Client | Id | How a task runs | Status |
|---|---|---|---|
| Claude Code | `claude` (the default) | as an agent of the orchestrator (`fill`, `start`) | in use |
| Codex CLI | `codex` | by hand: `ravenseat pick <id>` prints the `codex exec` command | read-only first (CX-0b) |
| Antigravity | | | waits (owner 06.12) |

A task names its client with `"client"` (or `"runner"`, the same field); see
[Tasks for another client](queue.md#tasks-for-another-client).

## Codex

The adapter (`lib/clients/codex/`) is pure: it builds text and an argument list and never starts a process.

- The command: `codex exec --sandbox read-only --cd <worktree> --output-last-message '<scratch>/<id>/track-result.md' '<prompt>'`.
  The prompt is built from the mission descriptor: it names the track and the mission file, says that the sandbox
  refuses writes, commits and network, and asks for the report as the final message with the RESULT line first.
- Why the mission file is named, not piped: PowerShell has no `<` redirect, and a mission is often longer than a
  command line. The command is one line that quotes the same way in bash and PowerShell (single quotes); a path with a
  single quote, or a curly single quote (PowerShell ends a quote at those too), gets the argument list printed instead.
  A path with a backslash is always quoted, since bash drops an unquoted one (`C:\x\y.md` would become `C:xy.md`).
- Run it in bash or PowerShell, not cmd: cmd takes single quotes as text and `<scratch>` as a redirect. The printed
  line says so.
- Writing work: only the read-only form exists, so `add` and `edit` warn when a Codex task has class K, D or D+
  (the task is stored as given). Class U (investigations and reviews) fits.
- Why the report is the final message: in a read-only sandbox the agent cannot write `track-result.md`, so the codex
  process writes the final message there (`--output-last-message`).
- Capabilities: `sandbox` yes (read-only), `resume` no (a fix round is a new run), `usage` no (cost is not measured),
  `hooks` no (the plugin's hooks do not run inside Codex), `cloud` no.

**To be checked:** the flags (`exec`, `--sandbox read-only`, `--cd`, `--output-last-message`) come from the Codex docs
as read on 2026-11-03 (`plans/client-adapter-plan.md`) and were not run here. Check them against `codex --help` and
`codex exec --help` of the installed version first; the facts live in `lib/clients/codex/facts.js`.

Not yet: a runner that starts Codex in the background, writing tracks (`workspace-write`), Codex as a reviewer, and
any handling of `AGENTS.md` (protected first, TTM-3).
