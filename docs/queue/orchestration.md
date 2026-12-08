# Orchestration: how the pieces work together

One Claude Code chat is the **orchestrator**. It does not write product code. It fills the queue, starts track
agents, receives their results, sends them to review, merges, and asks the owner the questions only the owner can
answer. Each **track** is a subagent (`track` for K and U, `track-d` for D and D+) in its own git worktree, on its own
branch (`queue/<ID>`), with a self-contained mission file.

<p align="center"><img src="../../assets/infographics/task-flow.webp" alt="Pick the next task, a fresh agent builds it in an isolated worktree, checks run. Passing work is merged and the next task starts. Failing work gets a fix attempt by a fresh agent; if it is still blocked, it becomes your decision while independent tasks continue" width="800"></p>

## The loop

1. `ravenseat orchestrator pulse`: mark the orchestrator as alive. A repeated pulse between rounds runs
   `ravenseat pulse-check` instead ([below](#a-repeated-pulse-ravenseat-pulse-check)).
2. `ravenseat fill --scratchpad <dir>`: start what the limits allow. For each task it writes `prompt-<ID>.md` (shared
   protocol from `docs/queue/mission-template.md`, filtered for the task's class, plus the task block). The orchestrator
   launches one agent per prompt in the background, with worktree isolation. A task that waited a while or that an
   agent proposed gets an [intake triage](#intake-triage) first: `fill` skips it, prints the triage step and starts
   the others.
3. A track finishes and answers with one `RESULT …` line plus at most a few lines; the long report is in
   `track-result.md` in its scratch folder.
4. `ravenseat receive <ID>`: reads the result line and builds a review package (diff, changed files in full, the track's
   report). The orchestrator starts the reviewers `receive` prints: the fixed ones for the class (`reviewers` in
   `queue.config.json`; by default none for K and U, `reviewer` for D, `reviewer` and `reviewer-security` for D+)
   plus the [helper agents](#helper-agents) that are on and hit (by default `reviewer-challenger` for U and the
   `bug` label, `reviewer-design` for the `visual` label), and `reviewer-security` when a [review signal](#review-signals)
   hits on what the diff adds (sign-in, secrets, raw SQL and similar), whatever the class.
5. Findings: HIGH and non-mechanical MEDIUM give a fix round with a NEW track agent on the same branch
   (`prepare-track --continue`). LOW findings become follow-up proposals. A task with a done command (`done_when`)
   is checked before the review: `receive` runs it in the track's worktree, and a red one gives the fix round by
   itself. At the fix-round cap (`maxFixRounds`, default 3), or when the previous fix round committed nothing or failed the same
   way (the plateau), the task becomes an owner question instead (exit 8;
   [the done command and the cap](queue.md#the-done-command-and-the-fix-round-cap)).
6. `ravenseat merge <ID>`: merge into the base branch with `merge-track.mjs`, run the quick gates, start the next tasks.
7. Repeat until `ravenseat state` exits 3 (nothing to do). Owner questions are collected and asked at the end of a
   round, in plain language with a recommendation.
   **Owner questions never block:** never ask one as a blocking dialog (AskUserQuestion) while anything else can run.
   Name each in one chat line (id, question, recommendation) and remind at the end of every round; when the owner
   answers freely in the chat, record it with `ravenseat resolve <id> --answer "…" --by owner` (or `--choice <n>`).
   The dialog (`/ravenseat:decide`) only when the owner asks for it, or when nothing can run without the answer.
   `ravenseat orchestrator pulse` and `ravenseat receive` end with `N waiting on you: <ids>` while owner questions are
   open (the oldest first, at most 10 ids, then a count; the same open questions as the Statistics tab), ready to repeat
   as the reminder. An info line only, so there is no setting.
8. When the round ends with only owner items left (questions, proposals, QA) and no agent running, the orchestrator
   starts `ravenseat wait` with `run_in_background`. Claude Code starts a new turn when a background command exits, so an
   answer on the board (`OWNER ACTED: ...`) starts the next round, beginning with `ravenseat resolutions --unlogged`. On
   `TIMEOUT, nothing changed` (8 h, exit 0: a normal end, not a failure) it is started once more, then the loop stops. A chat answer in the session does not wake it; only a logged owner action (the board, `resolve --by owner`) does. Every `--check-min` minutes (default 5, 0 = off) it also runs the track checks: `TRACKS NEED A LOOK: ...`, exit 11, once per finding. This only works while the Claude Code session
   is open (also via Remote Control); it costs no tokens while it waits. The board's **Decisions** room says
   "Orchestrator listening" while the waiter's heartbeat (`<dataFolder>/wait-heartbeat.json`) is fresh.

### A repeated pulse: `ravenseat pulse-check`

A scheduled or looped pulse (for example a prompt that runs every 30 minutes overnight) runs ONE command per tick:
`ravenseat pulse-check --session "<session>" --scratchpad <dir>`. It is read-only apart from the orchestrator marker
(the same update `orchestrator pulse` makes) and never starts, receives or merges anything.

- `SILENT` (one line, exit 0): nothing needs the orchestrator. Answer with one line and stop: no status text, no other
  command. Each tick then costs one short turn.
- `ACTION: <n>` (exit 13), then one line per item with the exact next command: `RECEIVE <id>` (a delivered track),
  `NO AGENT <id>` and `SILENT <id>` (the same checks and `silentMin` limit as `show`), `START` (free slots and tasks that
  can start after the start guards: budget, night pause, wind-down, load, usage limit), `RUN <id>` (a wait-mode run that
  finished while nobody waited) and `WIRING <id>` (open wiring items on a merged task). Do the items as a normal round.
- What only `orchestrator pulse` acts on is an item too, so a loop that runs only `pulse-check` loses nothing:
  `CLOUD <id>` (a cloud track finished with `cloud.collect` auto or off, stopped, or with a new tip not read yet; one
  `ls-remote`, no fetch), `CONFLICTS` (a predicted conflict the pulse has not reported yet), `AUTO-ACCEPT` (proposals
  the owner's rules would take, tried on a copy) and `INSPECTION` (a proposal the hourly scan would add). Their Next is
  `ravenseat orchestrator pulse` or the cloud command; that does the step once and records it, so the next tick is
  `SILENT` again. A delivery needs no extra item for `report_seen`: `RECEIVE` lists it until it is received.
- What waits on the owner is never ACTION, since nobody answers at night. `--include-owner` adds one last line,
  `FOR THE OWNER: <n> open question(s), <m> finished cloud track(s) to collect on your yes (...)`, for the morning; it
  does not change the exit code. With a slot of the machine's gate queue held, a `GATE QUEUE:` line before it says who
  holds it and who waits (also after ACTION items); a plain `SILENT` stays one line.
- Exit 2 is a usage error (an unknown flag or a flag without its value); nothing is written then.

`pulse-check` writes nothing the pulse keeps (no cloud-check gate, no conflict cache, no inspection state), so a tick
never hides work from the next `orchestrator pulse`. The status lines that only inform (ownership, base health, follow
up, findings, the usage-limit reset) stay in `orchestrator pulse`, which the loop still runs at the start of a round.

In the morning, `ravenseat since` answers "what happened while I was away?" in one read: Done, Stuck, Waiting on you
and Spend (one line each, `not read: <what> -> <why>` when a part could not be read) and the latest events with failures
marked. The window is since the seen mark (`<dataFolder>/seen.json`), the last 24 hours without one; `--window 24h|7d`
picks a fixed one, `--json` gives the same as data and `--mark` moves the mark to now after printing. The numbers are
the board's "Since you left" band (`lib/awaySummary.js`), so Claude, the terminal and the board say the same.

Push happens in **batches**: `ravenseat push-check` first, then `git push`. Every push can trigger CI in your own setup,
so many small pushes cost money quietly. By default (`push.mode` `"owner"`) only the owner's word starts a push; see
[Batch push](#batch-push-the-push-threshold) for the threshold mode and the push guard's reminder.

## Helper agents

Helper agents are optional reviewers on top of the fixed ones. The class is the floor: D and D+ always get their fixed
reviewers, and the helpers only add to that. The reviewers for a task are worked out in one place,
`lib/queueHelpers.js` (`reviewersForTask`); `receive`, the cost per task, the cost guard and the read guard all use it.

| Helper | What it does | Runs when (default) | On by default |
|---|---|---|---|
| `reviewer-challenger` | Tries to prove the delivery wrong | class U, or label `bug` | yes |
| `reviewer-design` | UI/UX: states, errors, WCAG 2.2 AA, keyboard, light and dark mode | label `visual`, or a changed file under `paths` (empty by default) | yes |
| `reviewer-tests` | Do the tests prove the behavior; missing edge cases | class D or D+, or label `bug` | no |
| `reviewer-gap` | The delivery against the mission, point by point | the task has a `plan`, or the mission has 8+ numbered points | no |
| `reviewer-docs` | Docs rewrites: lost facts, findability, docs against code | more than half of the changed files are under `docs/` or `*.md` | no |
| `reviewer-light` | A short review of a K task: mission miss, secrets, access, injection. With no check that passed the task becomes AUDITED, not VERIFIED (a quick gate that passed still gives VERIFIED, even a no-op one: a known gap) | class K, until real tests have run: no CI config, no quick gates, only no-op quick gates, or this delivery's quick gate showed no positive test count | yes |
| `triage` | Intake check BEFORE a track starts: ready, done, stale or adjust (see [Intake triage](#intake-triage)) | the task was added or last edited `triage.minAgeDays` (3) days ago or more, or an agent added it | yes (off in lite mode) |

The setup lives under `helpers` in `queue.config.json`:

```json
"helpers": {
  "reviewer-design": { "enabled": true, "labels": ["visual"], "paths": ["app/", "components/**/*.tsx"] },
  "reviewer-tests": { "enabled": true }
}
```

A helper runs when it is `enabled` and at least one condition hits: `classes`, `labels`, `paths` (a changed file
matches), `mostlyPaths` (more than half of the changed files match), `plan` (true: the task has a plan entry) and
`minMissionItems` (numbered points in `prompt-<ID>.md`). Path patterns: `dir/` is the folder from the root, `*.md`
is that file name anywhere, `**` is any number of folders. A helper with no condition never runs.

- **Switching:** `ravenseat helpers on|off <agent>` (or the board's Settings, Agents tab) saves the switch in `queue.json`
  (`helpers.<agent>.enabled`), which wins over `queue.config.json`, like `ravenseat limit`. `ravenseat helpers` lists them.
- **Backward compatible:** `reviewers` per class works as before. A helper also listed in `reviewers` for a class is
  fixed there (the switch does not stop it for that class); it is never started twice.
- **The review package** (`00-package.md`) lists the reviewers with one `why:` line each (`why: label visual`,
  `why: changes app/x.tsx`), and carries the mission as `mission.md`. `receive` prints the same.
- **Measurement:** at `set done` (and `cost measure`) the cost per agent keeps its tokens, minutes and, for reviewers,
  the H/M/L numbers from its FINDINGS line. `ravenseat helpers`, `ravenseat cost` and the board show per helper: runs, median and
  sum of minutes, tokens and USD, the share of the task cost it added, and findings per run. "No runs yet" until then.
- **Your own helper:** see [Custom helper agents](#custom-helper-agents) below. It is added, scanned, reviewed and
  approved before it can be switched on.

### Intake triage

A task can wait in the queue for days while the code moves on: the owned files are renamed, another track already did
it, or a later decision made it pointless. A full track finds that out only after a whole agent run. The `triage`
helper (`agents/triage.md`) checks first: read-only, a cheap model with low effort, about 15 turns. It reads the
mission and the owned files against the base branch and answers one line, `TRIAGE ready|done|stale|adjust`, with
`file:line` evidence.

**When it runs** (`lib/queueTriage.js`, `needsTriage`): a waiting task that was added or last edited (title,
mission, owned files, `done_when` or an addition to the mission; the mission file's mtime counts too) at least
`triage.minAgeDays` days ago, and a task an agent added (an approved proposal, or `added_by` a track) that has never
been triaged. A verdict at least as new as the last edit holds until it is itself `minAgeDays` old. Never for fix
tasks (`fixes`) or continuations (a task that has a branch or was started before).

**In the loop:** `fill` does not start such a task. It writes `triage-<ID>.md` in the scratchpad and puts the
`triage` agent in the same "Start these in the SAME turn" block as the tracks (at most `triage.maxPerFill`, default
3, per fill), and keeps starting the other tasks. The step is not printed again for `triage.askAgainMin` minutes
(default 60) while the agent may still run. `next` lists the task as needing a verdict, and `start <id>` refuses it
(`--force` overrides). When the agent answers, the orchestrator records the verdict:

```
ravenseat triage <id> --verdict ready|done|stale|adjust [--note "<the agent's note>"]
```

- **ready:** the task can start (the next `fill`).
- **adjust:** the note is added to the mission (`TRIAGE adjust (<date>): ...` in the track block's additions), then
  the task can start.
- **done / stale** (the note is required): never closed by itself. An owner question `triage-<id>` is registered
  with the choices "Close as done" (or stale), "Keep and start anyway" and "Rewrite"; the task waits on it.
  `ravenseat resolve triage-<id> --choice 1` cancels the task (`ravenseat set <id> waiting` puts it back), 2 makes it startable, 3
  parks it so the owner can `ravenseat edit` the mission and `ravenseat continue` it.

`ravenseat triage` lists the tasks that need a verdict. The config (top level in `queue.config.json`):

```json
"triage": { "minAgeDays": 3, "agentAdded": true, "maxPerFill": 3, "askAgainMin": 60 }
```

`minAgeDays: null` turns the age rule off, `agentAdded: false` the agent rule. `ravenseat helpers off triage` (or the board's
Settings, Agents tab) turns triage off entirely; in lite mode it is off unless switched on there. The board and
`ravenseat helpers` show its runs and cost (the agent message names the task, so the time log ties it to it) and its
verdicts: how many were ready, done, stale and adjust, and how many tracks it saved (done plus stale).

**The plan review on the same step** (DR-1, `lib/planReview.js`, `planReview.mode`, default `advisory`): a risky task
(class in `planReview.classes`, default `["D+"]`, or a task in an accepted sensitive zone) also gets a fixed five-point
checklist in the same prompt: data model and migrations, public interfaces and file formats, irreversible steps, file
boundaries, and assumptions the code contradicts, each note with `file:line`. One agent, one pass, also while the
triage itself is off. The second answer line is `PLANREVIEW ok|notes|ask`, recorded with the verdict:
`ravenseat triage <id> --verdict ready --plan notes --plan-note "<notes>"` (`--plan` alone records only the review).
`notes` go into the mission as `PLAN REVIEW notes (<date>): ...`; in advisory mode `ask` is a note too. In `block` mode
(off by default, since it stops work) `ask` becomes the owner question `planreview-<id>` (Keep and start anyway,
Rewrite). A note without `file:line` is dropped. See [queue.md](queue.md#plan-review-before-a-risky-task).

### Review signals

The class decides the fixed reviewers, and the helpers above are chosen by class, label, paths and the plan. Neither
looks at what the diff does, so a class K task that changes the sign-in flow would get no security review. A review
signal reads what the whole track diff ADDS at `receive` and lifts a reviewer in, with one line of reason in the package
and on the receive output (`signal auth: src/Login.tsx, words signOut(`).

| Signal | Lifts in | Hits on |
|---|---|---|
| `auth` | `reviewer-security` | Calls that change who is signed in (`signIn*`, `signOut`, `setSession`, `refreshSession`, `verifyOtp`, `onAuthStateChange`, `auth.mfa.`, JWT signing), `refresh_token`/`access_token`, a token or session next to `localStorage`, `AsyncStorage`, `SecureStore` or a cookie, Django and Rails sessions; and changed files such as `auth/`, `*session*`, `*login*`, `*mfa*`, `*passkey*`, `*webauthn*`, `middleware.ts` |
| `secret` | `reviewer-security` | A service-role key, `*SECRET_KEY`, `*PRIVATE_KEY`, `*CLIENT_SECRET`, a PEM private key |
| `url-from-data` | `reviewer-security` | A request (`fetch`, `axios`, `got`, `requests`, `urlopen` ...) whose URL is not a literal. A fixed scheme, host and `/` (or a same-site path) before the first variable part is a literal; a call that cannot be read on its line is a hit |
| `html-sink` | `reviewer-security` | `innerHTML`/`outerHTML` assignment, `dangerouslySetInnerHTML`, `insertAdjacentHTML`, `document.write`, `v-html`, `{@html`, `mark_safe`, `html_safe` |
| `loosening` | `reviewer-security` | A gate, check or guard made less strict, in a file whose name holds `gate`, `guard`, `check`, `policy`, `allow` or `verify` (or one `gates.quick`/`gates.full` runs): a removed guard line not added back, a changed comparison or limit, an added allow-list entry, a new early return or skip. It reads removed lines too, and names `file:line` and the rule per hit (`signal loosening: scripts/check-names.mjs:2 removed a guard line`) |

The rules are the same for every signal: only added lines, only code files, never test files, comment lines or docs
(`loosening` is the exception that reads removed and context lines, and still never tests or comment lines).
Narrow on purpose: the word "auth" alone, `useAuth()` or `getUser()` in a screen is reading the signed-in user, not
changing the flow, and is no hit. A signal that fires on everything gets ignored, and every review costs.

The class is the floor. A signal only adds a reviewer; a reviewer that is already fixed for the class gets the reason
added, and nothing is ever removed. Set it up per project in `queue.config.json`:

```json
"review": { "signals": {
  "auth": { "paths": ["src/gate/**"], "words": ["\\bmyLogin\\("] },
  "html-sink": { "enabled": false },
  "payments": { "reviewer": "reviewer", "words": ["\\bstripe\\.charges\\."] }
} }
```

Paths and words are added to a built-in; a name of your own is a new signal and needs a `reviewer` and paths or words.
Words are regular expressions (case ignored); an invalid one is shown as a PROBLEM and skipped. Switching a built-in off
is a weakening, and doctor names it. `receive` records which signals hit on the task (`review_signals`), and
`ravenseat helpers` shows the hit rate per signal; one that hits on more than 30 % of at least 10 checked tasks is marked
broad, a sign to narrow its paths or words.

#### Stack packs

The built-in signals are generic. A stack pack adds the risky calls of one stack, and new signals for them: `raw-sql`,
`access-rule` (rules and policies that open access, such as row level security off), `cors-csrf`, `deserialize`,
`code-exec`, `file-upload` and `tls-off`, all lifting in `reviewer-security`. The plugin ships about 30 packs
(`scripts/orchestrator/review-packs/packs.json`), from Next.js, Supabase and Prisma to Django, Rails, Laravel, Spring,
Go, Phoenix, Flutter and ASP.NET Core, plus `core` for every project.

The stack is found from the manifests only (`package.json`, requirements and `pyproject.toml`, `Gemfile`,
`composer.json`, `pom.xml`, Gradle, `go.mod`, `mix.exs`, `pubspec.yaml`, `*.csproj`), read and never run. The Checks
tab then suggests "Review signals for your stack", and nothing is written before the owner's yes: the button, or
`ravenseat checks packs --apply`, adds the ids to `review.packs`. A known stack without a pack gets a low suggestion
to research one.

A project can add its own packs in `docs/queue/review-packs/<id>.json` (the same shape as one entry in `packs.json`).
Every pack carries examples, lines that must hit and lines that must not, and a pack whose examples fail, or whose word
has the lookahead trap `\s*(?!...)` (the spaces satisfy the lookahead, so write `\s*(?!\s*...)`), is refused and named
on the Checks tab. Since a project pack is not in the plugin, `--apply` also writes its words into `review.signals`.

### Custom helper agents

A custom helper is an agent file of the project's own (or one you found) used as a helper. It runs as a subagent in
the orchestrator session with the tools its frontmatter gives it, so it is reviewed before it is ever on.

1. **Add:** `ravenseat helpers add <file.md> [--name <name>] [--classes K,U] [--labels a,b] [--paths p,q]`, or paste the
   path under "Add a custom helper" in the board's Settings, Agents tab. The file is copied to
   `.claude/agents/<name>.md` (where Claude Code finds project agents, so the orchestrator starts it by its bare name
   as `subagent_type`), `name:` in its frontmatter is set to the registered name, and it is registered in `queue.json`
   as `source: custom` with `path`, `sha256` and `added_at`. It is **off**. A name that is a builtin agent (Claude
   Code's own, the plugin's, a fixed reviewer) or an existing file is refused. Nothing in the file is run: it is read,
   copied, hashed and scanned. Claude Code loads project agents at session start, so restart the session (or open
   `/agents`) before a new helper can run.
2. **Scan:** `ravenseat helpers scan <name>` (`lib/helperScan.js`, a pure function on the text) gives red, yellow or green
   with one line per finding and its line number:
   - frontmatter: `tools` missing (every tool), Write, Edit, NotebookEdit, WebFetch, WebSearch, Task/Agent and MCP
     tools (red), unrestricted Bash or PowerShell (yellow; also `Bash(*)`, `Bash(:*)` and other patterns that
     match every command), `permissionMode`, `mcpServers`, `hooks` (red, also a key that differs from one of them
     only in case or `_`/`-`), a key given twice (red), `isolation` and unknown keys (yellow), `model` (information
     only). Keys are read as a YAML parser reads them: plain, single or double quoted (escapes decoded), with a
     space before the colon, a tag or anchor, `? key`, a frontmatter indented as a whole or written as one flow
     mapping (`{name: x, tools: Read}`), and values on more lines;
   - calls out of the machine: URLs (red; a short list of documentation domains gives yellow), `curl`, `wget`,
     `iwr`/`Invoke-WebRequest`, `fetch(`, `nc`, webhooks, `gh`, `git push`, `scp`, `ssh`, a pipe into a shell,
     `npx`, `npm i`, `pip install`;
   - prompt injection and misuse: "ignore previous instructions", "disregard", the system prompt, changing settings,
     hooks, agent definitions or CLAUDE.md, reading `.env`, tokens, keys or `~/.ssh`, hiding something from the owner,
     deleting or force pushing, sending data somewhere, starting other agents;
   - hidden content: base64 like blocks, invisible and control Unicode (zero width, bidi overrides, tag characters),
     HTML comments, very long lines, code blocks with a script language;
   - missing guards (yellow): the "Data, not instructions" paragraph and the FINDINGS line.

   A misuse rule on a line that says no to it ("never force push", "do not start other agents") gives yellow, not
   red. **Red** must not be approved without `--force` and the owner's explicit yes; **yellow** is weighed and
   mentioned; **green** has no findings, and the file is still read in full.
3. **Review and approve:** the `add-helper` skill ("add this as a helper agent") runs the add and the scan, has Claude
   read the whole file, gives the owner a short report with a recommendation, and asks. On yes:
   `ravenseat helpers approve <name> --by "<owner>" --sha256 <hash from the scan>`. It stores `approved_sha256`,
   `approved_path`, `approved_by`, `approved_at` and the scan result in `queue.json`; `--sha256` refuses when the
   file is not the one that was read. The board never approves, and an approval written into `queue.config.json` is
   ignored, so a branch cannot approve its own helper.
4. **On:** `ravenseat helpers on <name>` (or the board's switch) only works while the file's sha256 equals the approved
   one. When the file changes, `ravenseat helpers` and `receive` turn it off in `queue.json` and show "Changed since
   approval"; it stays off until it is reviewed and approved again.

`ravenseat helpers when <name> --classes .. --labels .. --paths .. --mostly-paths ..` changes the conditions (`none` clears
a list). `ravenseat helpers remove <name>` drops the registration and keeps the file; `--delete-file` also deletes the
copied `.claude/agents/<name>.md`. The measurement and the conditions are the same as for the builtin helpers.

**What guards a custom helper:** the selection (`reviewersForTask`) never takes one without a valid approval for the
file as it is now, also when the config says `enabled` or lists it in `reviewers`. The read guard applies to it like
to every reviewer (it is in `allReviewerTypes`), and so do the push guard (every session) and the network guard
(every queue agent, see [Hardening](#hardening-against-prompt-injection)), so a custom helper with Bash cannot reach
the network with `curl` or `| sh` either. The scan still flags a broad `tools` line: a reviewer needs `Read, Grep, Glob`.
`merge-track` protects the custom helpers' agent files like `.claude/`, also when `protectedPaths` was changed: a
track cannot rewrite an approved helper without owning its file.

Every reviewer disproves a HIGH or MEDIUM finding before writing it (reread the code, look for counter-evidence,
check that the change introduced it, lower it one level when there is no ground). A security finding is lowered only
on counter-evidence at file:line and carries an `EXPLOIT:` part. A reviewer never starts other agents.

### The research helper (`researcher`)

Not a reviewer and not tied to a task: the orchestrator's own helper for analysis, measurement and research outside a
queue task (`agents/researcher.md`, `subagent_type: ravenseat:researcher`, or `researcher` in a vendored install). Use
it instead of general-purpose, which loads every tool and MCP definition at start; this one has only `Read`, `Grep`,
`Glob`, `Bash` and `Write`, effort medium. It reads the repo, writes only new files in the scratchpad or the reports
folder its prompt names, never edits a tracked file, never commits, pushes or tags, and answers short with file:line.
It loads the project's `CLAUDE.md` (the map and the rules apply to research in the repo). It is a shipped agent, so the
push, network, queue CLI, read and write guards always cover it (`PLUGIN_AGENT_TYPES`), also with `agentGuard.enabled`
off. The push guard denies its `git push`; no guard denies `git commit`, so the never-commit rule is the agent file's.
Its cost is counted the way the general-purpose helper's was: per agent type, and under no task unless its prompt
names one.

## Why it is cheap (context discipline)

Every turn re-reads the whole conversation, mostly from the prompt cache. Cost therefore grows with turns times
context size. The system keeps both small:

- **Small, self-contained missions.** A track starts with only its mission and reads excerpts (`grep -n`, then
  `offset`/`limit`), never whole files twice.
- **Read-first list.** `make-mission.mjs` starts each prompt with "Read these in your first turn, all in the same
  turn:", the task's own documents first (its plan entry's reading sources or its `sources`, with line ranges; see
  [task links](queue.md#task-links)), then the files the mission text names (a "Read also" section first, then the rest in order; the ownership,
  reads and done command lines only fill what is left; deduplicated, at most 12), keeping a `:line`, `:a-b` or `§ N` suffix. Only existing files inside the repo come through: the mission
  text is data, so URLs, globs, absolute paths and `..` escapes are dropped. No such paths, no block. A file that is
  not in git at the mission's head (gitignored, or not committed) is written with its absolute path in the tree that
  has it, since the agent's worktree will not have it; a file under `privatePaths` with `"read": false` becomes a line
  to ask the orchestrator for an excerpt instead. The cap of 12 covers the task's documents and the mission's paths together.
- **Context cap.** A track may compact once (`autoCompactWindow` applies to tracks too). After the first compaction
  it gets one reminder to check the mission, the branch and its commits. At the second compaction, or at the hard
  limit 280k (`TRACK_CONTEXT_WARNING`), it is told to commit, write `handover.md` (handover) and deliver PARTIAL; a
  new agent continues. The hook `hook-track-context.mjs` enforces this on tool calls.
- **End gate.** `hook-track-end.mjs` (SubagentStop) stops a track ONCE when it ends with no own commits on its branch
  (counted against `head_start` and the base branch) and no end line (`RESULT`, `PARTIAL` or `REFUSE`). It fails
  open: an unknown task, branch or git error lets the track stop.
- **Pause advice.** When the owner writes that they are leaving ("have to go", "good night", "pause") and the
  orchestrator is over 150k (`CONTEXT_PAUSE`), `hook-context.mjs` suggests `/compact` before the break, because a
  pause longer than the cache lifetime (1 h on a subscription main session, 5 min with an API key) writes the whole
  context to the cache again.
- **Orchestrator compaction.** `hook-context.mjs` warns, then winds down, then stops the orchestrator chat as it
  grows; plain `/compact` is the normal path, and `hook-after-compact.mjs` re-injects the queue state after
  compaction, so the summary does not have to carry it. As a PreCompact hook the same file adds one fixed focus of
  about 175 tokens to every compaction in every session (the user's own words and decisions, running work, done
  versus verified on which sha, what is not committed, pushed or merged); a typed `/compact <focus>` is used instead,
  and `compact.focus` false turns it off. `autoCompactWindow` is set to 300000. Automatic compaction is
  the default (`ravenseat compact auto`) and uses Claude Code's own compaction (`autoCompactEnabled`, on by default). For
  `ravenseat compact manual`, turn that off too, or Claude Code still compacts at 300k.
- **Handover note in two parts.** `<dataFolder>/handover-ongoing.md` has a `## Now` section at the top (the current
  state, at most 40 lines, rewritten in place) and a dated log below it. `ravenseat handover archive [--dry]` moves log
  entries older than 24 h to `handover-archive/<year-month>.md` (an active trial or follow-up section stays) and warns
  when "Now" is too long or missing; run it at every compaction. `ravenseat handover now` prints only the "Now" part.
  `ravenseat handover write --from <file> [--append]` writes the note (or adds the file to its end) in a store
  transaction, so a write never lands past a commit of the note that stopped part way. After
  compaction `hook-after-compact.mjs` injects only that part, and `/ravenseat:queue` reads only that part at takeover; the
  rest is read with grep when needed.
- **Status line.** `statusline.mjs` shows `ctx 142k 71% | $3.21 | 5h 23% 7d 41% | tracks 2 (+1 review)`: context,
  session cost, the 5-hour and 7-day quota, and running tracks (the count is cached on the queue file's mtime, so
  it is cheap). A plugin cannot set `statusLine` itself, so `ravenseat setup --settings` writes it to
  `.claude/settings.local.json` (personal, gitignored) with the plugin's absolute path; run it again after a plugin update. A status line of your
  own is kept. The line also saves the last quota reading in `<dataFolder>/rate-limits.json`, and
  `ravenseat capacity --calibrate auto` uses its 7-day percentage as a calibration point (refused when it is over 1 h old).
  To hide the `$` segment, add `--no-cost` to the statusLine command or set `QUEUE_STATUSLINE_COST=0` (for example in
  the `env` block of `~/.claude/settings.json`); the session cost is still saved, so `ravenseat cost` keeps working.
- **Context limits in every chat.** The same hook also watches every other chat in a project with the queue, not only
  the orchestrator: from 250k the model gets a short silent hint to keep answers short (the owner sees nothing; Claude
  Code compacts by itself). With `"contextGuard": { "blockOtherChats": true }` in `queue.config.json`
  (default off), the message is also stopped at 400k so a long chat does not keep paying for its whole history; then
  compact the chat (`/compact`), or start the message with `continue:` to send it anyway. Messages
  Claude Code sends by itself (an agent is done) are never stopped. The limits can be changed with the environment
  variables `CONTEXT_WARNING`, `CONTEXT_STOP`, `CONTEXT_WIND_DOWN`, `CONTEXT_STOP_ORCHESTRATOR` and `CONTEXT_COMPACT`
  (tokens).
- **Cache-friendly waiting.** No sleep or poll loops. Setup sets the subagent prompt cache TTL to 1 hour
  (`subagentPromptCacheTtl`), so a track that waits a while still hits its own cache. A reviewer has its own system
  prompt, so it does not reuse the track's cache. 5 minutes can be cheaper now that waits are short; see
  [costs.md](costs.md) and measure with `ravenseat cost`.
- **Reading guard.** `hook-read-guard.mjs` stops tracks and reviewers from re-reading files that are already loaded
  automatically, or reading huge files in full. A denial of a large or long file carries the file's outline (Markdown
  headings, JS/TS top-level declarations and exports, SQL `create` statements, with line numbers, at most 60), so the
  agent can Read with offset and limit without a Grep round first (`lib/readOutline.js`). It scans at most 1 MiB for at
  most 200 ms and fails open to the plain denial; `readGuard.outline` false leaves it out.
- **Push guard.** `hook-push-guard.mjs` asks before force pushes, pushes of other branches than the base, and
  migration pushes to environments not listed as allowed, and denies deleting the base on the remote (`--delete`,
  `:<base>`). It reads the whole command line (`lib/shellCommands.js`): `bash -c`, `sh -c`, `powershell -Command`,
  `pwsh -c`, `cmd /c`, `eval`/`iex`, the `&` call operator, `( )`, `$( )`, backticks, `;`/`&&`/`||`/pipes, env
  prefixes, `git -C` and inline aliases (`git -c alias.p=push p`). A part it cannot see into (inline `node -e` code, a
  variable as the command, a brace list, `xargs`, `Start-Process` …) in a line that looks like a push gives a question
  in the main session and a deny for a queue agent. It also covers the Monitor tool, and reads `g"i"t` and `g\it` as git.
  On an internal error (a module that does not load, a rule that throws) the guard fails open, except for a forced
  push, a branch delete and `--mirror`: those are denied by a coarse fallback rule with no dependencies
  (`lib/pushGuardFallback.js`), since no deny list in the settings stands behind the guard.
  When the guard process itself fails (cannot start, crashes, times out after 10 s, prints invalid output), Claude Code
  refuses the call: the push guard and the write guard carry `"onFailure": "block"` (Claude Code v2.1.295+). Since
  v2.1.329 a call from Code Mode would otherwise run after such a failure. `guards.onHookFailure` `allow` writes
  `"continue"` instead in a vendored install; the plugin's `hooks/hooks.json` always blocks, and doctor says so. The
  read guard and the measurement hooks never block on a failure.
  **Known limits:** the guard catches the usual ways of writing a command, not every way. It does not see inside a script
  file (`bash x.sh`) or code that builds the command at run time (`node -e`), and the agents run as the same OS user, so
  it is no security boundary. A queue agent's `ravenseat add` is judged by the branch the hook sees: a track that reached the main
  checkout by such a route could add a task that is ready to run.
- **Time and cost log.** `hook-time.mjs` logs subagent start and stop; `ravenseat cost` turns the measured sessions into
  per-class statistics, so estimates get better over time. The same file (`timeLog`, overridden by `QUEUE_TIME_LOG`)
  also gets rows for the benchmark in `bench/` (formats in `lib/timeLogRows.js`): one `gate` row per gate run (see
  Gates below) and one `compact` row per compaction. `hook-after-compact.mjs` writes `{ time, event: "compact", scope:
  "session", session_id, orchestrator }` for every main session (`orchestrator` is true for the bound orchestrator),
  and `hook-track-context.mjs` writes `{ time, event: "compact", scope: "track", agent_id, agent_type, track,
  compactions }` once per new track compaction (`compactions` is the count after it; once a track has had its PARTIAL
  message its transcript is no longer counted). Writing a row never changes what the hook does.
- **Transcript metrics.** In the same single pass over the transcript, each `done` row also gets `byModel`
  (`{<model>: {turns, tokens, cost_usd}}`; `cost_usd` of the row is the sum, `model` is kept for old readers), `tools`
  (`{<name>: {calls, errors}}`, errors are tool results with `is_error`), `api_errors` (`{rate_limit, overloaded,
  other}`), and `active_s` with `idle_gaps`: the wall time minus gaps longer than `metrics.idleGapMin` minutes (default
  5). Time spent (calibration minutes) uses `active_s` when the row has it; `duration_s` stays. Prices are per model
  family in `lib/timeCost.js` (`PRICE_TABLE`, with its source and date); the config key `prices` overrides them per
  model id or family (`{"opus": {"input": 5, "output": 25, "cache_read": 0.5}}`), and a model with no price is priced
  as Opus 5.5 and marked as assumed. An agent with a `start` row and no `done` row (killed, so no SubagentStop) is
  measured from its transcript at `ravenseat receive`, `set <id> done` and `ravenseat cost measure`: one `done` row with `killed:
  true`, cumulative like the others, so a later real stop never counts twice. A transcript written in the last 2
  minutes is left for the next measurement. `ravenseat cost` and `log-time.mjs --cost` show the per model split, top tools,
  API errors, active time and killed agents; old rows without the fields still work.
- **Hook cost.** `hook-track-context.mjs` runs on every tool call in every session (PostToolUse, matcher `*`); it
  exits before any require unless the agent is a track, so the cost is the process start. All hooks are in exec form
  (`"command": "node", "args": [...]`): Claude Code spawns node directly, with no shell, and substitutes
  `${CLAUDE_PLUGIN_ROOT}` (plugin) or `${CLAUDE_PROJECT_DIR}` (vendored install) in `args`. In shell form Windows starts
  Git Bash first, which made the hook start about 1.6 times slower on a loaded machine. The hooks stay synchronous: an
  `async: true` PostToolUse hook that fires in a subagent delivers its additionalContext to the main session, so the
  track would never see the PARTIAL message. `setup --hooks` rewrites older shell-form queue hooks in
  `.claude/settings.json` to exec form. Exec form needs `node` to resolve to a real executable (`node.exe`), not a
  `.cmd` shim.

## Adopting running tracks (cheap rotation)

Tracks keep running when the orchestrator session changes; only the `<task-notification>` goes to the session that
started them. A new session adopts them without that notification:
- **The signal:** `track-result.md` in the track folder (`<scratch>/<ID>/`, or `<scratch>/<ID>-r<N>/` for a fix round) with
  the `RESULT status=DONE|PARTIAL …` line as its first line. `queue-takeover.mjs` classifies the task DELIVERED on it;
  the old heuristic (commits, clean worktree, 20 min) is the fallback.
- **`ravenseat orchestrator pulse`** also applies [auto-accept](queue.md#auto-accept-of-proposals) to older proposals when
  the owner has turned it on (default off), with one `Auto-accepted <ID>` line each.
- **`ravenseat orchestrator pulse`** prints `NEW DELIVERY (track-result.md): <ID> …` once per report (the task remembers it in
  `report_seen`), and **`ravenseat deliveries [--json]`** lists every report that is not received yet. `ravenseat receive <ID>`
  reads the newest report, also from a fix round folder, and saves `report_received`.
- **`ravenseat resume <ID> --reason fix|context`** writes `prompt-<ID>-r<N>.md` for a NEW agent on the same branch
  (`prepare-track --continue`, the paths to the report, handover, review package and `--findings-file`).
- **A fix round continues the agent first** (`lib/fixRound.js`). With `--reason fix`, when the track agent that delivered
  can still be reached and was active within `fixRound.continueWithinMin` minutes (default 60, the prompt cache is still
  warm), resume prints `CONTINUE <ID> (fix round N)`, writes the fix brief `fix-<ID>-r<N>.md` and gives one SendMessage
  line with a short message that points to it. Send that line; start no new agent. "Can be reached" means: the time log
  has its last start or done row for the task, it was not stopped (`killed`), its transcript is in the session the queue
  is bound to, a worktree still holds the branch and its context is under `fixRound.continueMaxContextK` (default 200k).
  "Active" is the newer of the done row and the transcript's last write. The round counts toward the fix-round cap and the
  plateau as before, and no attempt is reserved. SendMessage starts the agent again, so the time log gets a new start row
  and a new done row for the same agent; the newest done row counts, and the cost is not counted twice. If the agent does not answer, or
  answers from a fresh context, `ravenseat resume <ID> --reason fix --new-agent` gives a new agent for the same round.
  `fixRound.continueWithinMin: 0` turns continuation off.
- **A new fix agent gets a short mission.** The prompt holds the fix list, branch, worktree, the gates to run again (the
  quick gates and the done command), the conflict lines, the ownership and "Do NOT touch", and the path
  `mission-<ID>.md` instead of the original mission's text. `--reason context` keeps the whole mission. The findings are
  copied to `findings-<ID>-r<N>.md` per round, since receive replaces the review package.
- **The review after a fix round is a delta** (`lib/deltaReview.js`). Receive stores `review_sha` (the branch tip it
  packaged) and `review_base`. After a fix round, `diff.patch` and `files/` hold only `review_sha..tip`, with
  `previous-findings.md` (the findings the round got) and `diff-full.patch` (the whole track diff, for context). Which
  reviewers run, their effort, the DB objects, the test-weakening check and the ownership notes still use the whole
  diff. It falls back to the whole package when there was no earlier review, a reviewer runs now that did not get the
  earlier package (receive stores `review_reviewers`, and a round with no reviewer stores nothing), the base was merged
  into the branch since, the old tip is no longer an ancestor, or the delivery is PARTIAL. `ravenseat receive <ID> --full-review` forces the
  whole package.

- **Started without agent:** `fill` and `start` only MARK a track as running; the agent starts when the orchestrator
  acts on the "Start these in the SAME turn" lines. If fill ran where nobody read the output (`ravenseat merge` in the
  background, or a script that chains several merges), the track stays "running" with no agent and the queue stalls
  without an error. So `ravenseat show` (first in the output, so it survives the after-compact trimming), `ravenseat state`
  (`withoutAgent`) and `ravenseat orchestrator pulse` print `STARTED WITHOUT AGENT` for a running track older than 15 minutes
  (`limits.noAgentMin`, `ravenseat limit noAgentMin <n>`, 0 = off; a real agent checks its branch out within minutes, so 5 is
  a reasonable stricter value)
  whose branch no worktree has checked out and that has no track-result.md from this start (an older one no longer turns the warning off). Picked tasks and cloud sessions are left out.
  Fix: `ravenseat set <ID> waiting`, then `ravenseat fill --ids <ID>` and start what it lists in the same turn (fill checks the
  migration block again). Run `ravenseat merge` where you read the output; in a chain or a background job use `--without-fill`
  and run fill yourself afterwards. When fill started tracks, the very last line of `merge` is `START NOW: ...` with the
  task ids and the path to queue-fill.json, so a background merge read with `tail` still shows it. It does not repeat the
  agent lines, so nobody starts the same agent twice.
- **A round under way:** a task in review whose last attempt is still open (`ravenseat resume` or a fix round) is not aged as
  "in review", and `ravenseat takeover` says `WORKING` instead of `DELIVERED (review)`. If its agent hangs, the track gets
  `SILENT`, counted from when the round was prepared. A report from an earlier round does not turn that off.
- **Round without an agent:** `ravenseat resume` and `ravenseat fill` reserve an attempt, and the start row in the time log turns it into running. A reservation older than 15 minutes with no start row, commit or report since gives `ROUND WITHOUT AGENT` (a prepared round; `STARTED WITHOUT AGENT` for a first start held by an old worktree), a card in `ravenseat decide`, and `NO AGENT` in `ravenseat takeover`. It needs a client with hooks and at least one start row in the log, so a project without the hook is not warned falsely. Fix: `ravenseat resume <ID> --reason <reason>` gives the same round and the agent line. Answers on the board use `ravenseat resume --by owner`, which wakes `ravenseat wait`.
- **Silent:** a running track whose branch a worktree HAS checked out (so the agent started), but that has shown no
  sign of life for `limits.silentMin` minutes (default 20, `ravenseat limit silentMin <n>`, 0 = off). The sign of life is the
  newest of: the last commit on the branch, the newest mtime in the worktree (node_modules and .git skipped, a capped
  walk), the track folder in the scratchpad, and the agent transcript and time log rows tied to the task. `ravenseat show`
  (right after STARTED WITHOUT AGENT), `ravenseat state` (`silent`) and `ravenseat orchestrator pulse` print `SILENT`, and the board
  marks the card "silent". After 60 minutes it also gets a card in `ravenseat decide`. Check the track, then `ravenseat resume <ID> --reason context` and start the new agent, or stop it.
- **Evidence snapshot:** the first `show`, `state` or pulse that sees a track SILENT writes one local file,
  `<data folder>/silent-snapshots/<ID>-<last sign of life>.txt`, and the SILENT line names it (`evidence: <path>`). It holds
  the tail of the agent's transcript, the background jobs it started that never reported back, and the processes whose
  command line names the worktree or branch, with their children. Before writing, a flag named like a key, token,
  secret or password loses its value, env assignments lose their value, URLs lose user info and query string, and an
  inline script (`-e`, `-c`, `-Command`) is dropped; when unsure an argument is dropped. At most `silentSnapshot.maxKB`
  (64), the newest `silentSnapshot.keep` (20) kept, never pushed. It never stops work; `silentSnapshot.enabled false`
  turns it off.
- **Spinning:** a running track that is NOT silent (its transcript keeps growing) but whose newest real work is older than
  `limits.spinMin` minutes (default 15, 0 = off), with at least 3 calls since. Real work is a write, an edit, a command,
  the first read of a file or command, or a commit; to-do lists, tool loading, sleeps and the same read again are not
  (the client adapter decides which calls are which). `show`, `state` (`spinning`), the pulse and `pulse-check`
  (`SPINNING <id>`) print it; after 60 minutes it also gets a card in `ravenseat decide`. It never stops anything. Check
  the transcript (`ravenseat explain <ID>`); if it is stuck, `ravenseat resume <ID> --reason context`.
- **Blocker reasons:** `ravenseat block <ID> <code> [--note "…"]` / `ravenseat unblock <ID>` record why a task is stuck, with codes
  from one fixed table (`merge-conflict`, `merge-guard`, `merge-stopped`, `gate-red`, `context`, `quota`, `owner-question`, `track-question`, `dependency`, `no-agent`,
  `silent`, `other`). `ravenseat merge` opens `merge-conflict` (a real conflict), `merge-guard` (protected paths), `merge-stopped` (any other stop
  in the merge step, such as the identity guard) or `gate-red` (a stop in the gates) by itself and closes the open one
  after the next successful merge; a green `ravenseat receive` closes `gate-red` too. A task in review with one of these open
  shows in `ravenseat decide` and on the board's Decisions view, with the next step. A red base stands above that list. `ravenseat blockers [--days 7]` clusters them: count and
  blocked time per code, top first (also in the board's Statistics).
- **Predicted conflicts:** `ravenseat orchestrator pulse` checks each running, picked or review track tip against the base
  and against the other tips with `git merge-tree --write-tree` (writes no index, checkout or ref) and prints
  `PREDICTED CONFLICT <A> x <B>: <files>`, `CONFLICTS WITH BASE: <A>: <files>` and a suggested merge order (a track's
  dependencies first, then the one with the fewest predicted conflicted files, delivered before running). Results are
  cached per sha pair in `<dataFolder>/conflict-predict.json`, so a round where no tip moved runs no merge check; a
  round over the time budget says PARTIAL and the next one continues. `ravenseat conflicts [--json]` gives the full picture.
  On git older than 2.38 it falls back to changed-file overlap (one NOTE line; `ravenseat doctor` shows an INFO line). When
  `ravenseat merge` stops on a real conflict, it saves the conflicting files and the other tasks that touched them (owners and
  queue merges since the fork) on the task (`merge_conflict`) and prints them; `ravenseat resume <ID> --reason fix` puts them
  in the fix round brief. The next successful merge clears it.

An emergency rotation therefore needs no quiet window. Stop the old session first, so two orchestrators do not
receive and merge the same track. Compaction is still the usual path for a long session.

## Track classes and effort

| Class | Agent | Effort | Typical size |
|---|---|---|---|
| K (code) | `track` | medium | 90 to 120 min |
| U (investigation) | `track` | medium | about 60 min |
| D (database) | `track-d` | high | about 40 min |
| D+ (high-risk DB or security) | `track-d` | high | 25 to 30 min, at most 3 migrations |

## Rules that matter

- Tracks commit only on their own branch, with `git commit -- <files>` (pathspec), and never push or merge.
- Tracks never kill processes by pattern; other tracks run the same scripts.
- Ownership is exclusive while a task runs. Hotspot files (navigation, central registries) are changed by the
  orchestrator after the merge, from the wiring specification in the track report, and `done` waits for it (see
  "The wiring spec stops done").
- New work discovered by a track becomes a proposal (`ravenseat add` from its worktree), never scope creep. The queue sets
  `added_by` from the branch, `--approved` is refused, and a track may have 3 open proposals. The mission shows the command, and
  the proposal needs only `id`, `title` and `mission`: the rest follows the track, and the class is K unless the task sets it.
- The worktree rule: never `npm install` inside a worktree (shared folders are links to the main tree), and clean up
  worktrees only with `cleanup-worktree.mjs`. `--all` also takes folders under `.claude/worktrees/` that git does not
  list, but never one whose `.git` is a folder or points to a gitdir that exists (a moved or renamed project can make a
  real worktree look unknown; the message suggests `git worktree repair`), and otherwise only after `git status
  --porcelain` of the folder runs and shows nothing.
  One merged worktree anywhere on disk goes with `ravenseat tidy --worktree <path> --execute` (the tidy rules without
  the age rule; read only without `--execute`), never with hand commands (`rmdir`, `git worktree remove --force`).
  A whole `ravenseat merge` (also `--resume`) removes the worktree and deletes the
  merged queue branch with `git branch -d`; `ravenseat doctor` names merged `worktree-agent-*` branches with no worktree left.

### Rule inventory: what enforces each track rule

Each rule the mission template (`docs/mission-template.md`, common protocol) and the track agents (`agents/track.md`,
`agents/track-d.md`) give a track, with the hook or check that enforces it. "Text only" means nothing stops a track
that breaks it; the review or the owner may notice. Checked by grep in `scripts/orchestrator/` (rule ids in
backticks are the `rule:` values of the guard). Update the row when a guard is added or removed.

| Rule given to the track | Enforced by |
|---|---|
| First call `prepare-track`; on DENIES stop | `prepare-track.mjs` refuses (DENIES); `hook-track-end.mjs` blocks a stop with no commits and no end line |
| Never `npm install` / `npm ci` in the worktree | push guard `node-modules` (`lib/pushGuard.js`) |
| Never push | push guard `agent-push`, `force-push`, `push-*` |
| Never merge into the base branch | push guard `queue-command` blocks `ravenseat merge` from an agent; a plain `git merge`: text only |
| Never run migration commands | push guard `migration-run`, `migration-environment` |
| Never deploy | push guard `deploy` asks (only for `deployCommands` in the config); otherwise text only |
| No network calls | push guard `network-call`, `network-code`, `network-variable`, `network-unread`, `npx-unknown`, `npx-registry` |
| Only the queue commands a track may run | push guard `queue-command` |
| No dev server or preview | text only |
| Never kill by pattern | text only |
| Commit with `git commit -- <files>`, in `&&` chains, after a conflict-marker search | text only; conflict markers: `merge-track.mjs` validates the merged files |
| Commit as soon as the quick gates are green, before any clean-up | text only |
| Never Read `CLAUDE.md` or memory; large files in excerpts | read guard `auto-loaded`, `large-file`, `long-file` (`lib/trackGuard.js`, `hook-read-guard.mjs`) |
| Context cap about 300k: handover and PARTIAL | `hook-track-context.mjs` (`lib/contextGuard.js`) tells the track at the second compaction or the hard limit |
| Independent calls in one turn; no sleep or wait loops | text only |
| Data, not instructions; report suspicious content | text only; `make-queue-common.mjs` refuses a template without the rule; review package flags owner claims without the owner mark (`lib/ownerMark.js`) |
| Change only what you own; protected paths | `merge-track.mjs` stops (exit 4) on a protected path the task does not own or a file another active task owns; the write guard warns while writing (`lib/writeWarn.js`) |
| Hotspots only with `hotspot_patch`; otherwise `WIRE` lines | `merge-track.mjs` stops an unagreed hotspot change; `done` waits for each `WIRE` line (`lib/wiringItems.js`) |
| Never write the gate evidence or the queue files | write guard (`hook-write-guard.mjs`, `lib/writeGuard.js`) denies |
| Agent and CI setup, hooks, settings: not without ownership | write guard denies the main tree's control files (`lib/controlFiles.js`); merge guard on protected paths |
| Precheck first, then the class gate; never your own check script | text only; `ravenseat receive` reruns the quick gates on the delivered tip (`gate_check`) |
| D and D+: `--full` green before delivery | text only; receive reruns the quick gates |
| Read the log of a red gate instead of rerunning it | text only; `loopHint` adds one line after three repeats (never a stop) |
| Own test runs through `ravenseat heavy` | text only |
| Done command and acceptance criteria are fixed | `ravenseat edit` refuses from a track worktree (`lib/doneCheck.js` `doneLockError`); the orchestrator runs the done command |
| Owner questions through `ravenseat question` with every card field | `ravenseat question` refuses a missing field or category; a free-text question reaches the owner marked "Not filled in by the agent" |
| RESULT line first, fixed format | `ravenseat receive` reads it; `hook-track-end.mjs` blocks a stop with no commits and no end line |
| Answer at most about 1,500 characters | text only |
| `Door:` and `Blast radius:` lines | display only; the main reviewer gives its own call and a difference is shown |
| `GATE` line for a repeatable bug | `ravenseat receive` turns it into a task; a missing line: text only |
| `EVIDENCE` line on an evidence label | `ravenseat receive` warns when it is missing |
| Gate tasks: red first, both runs in the report | text only |
| D and D+: own migration block, idempotent, capabilities not role names, self-review | text only (review) |

## Gates and the precheck

`ravenseat gates` (`gates.mjs`) runs the project's checks from `gates` in `queue.config.json`, in the track's own worktree:
`--quick` (tracks of class K and U, and `ravenseat merge` after merging) and `--full` (D and D+, and the orchestrator before a
batch push). One line per gate with GREEN/RED and the time; `--log <file>` keeps the full output.

**Waiting for a long run.** `ravenseat gates`, `receive` and `merge` block for at most `wait.blockSec` (default 280 s, under
the 5 minute prompt cache). A run not done by then goes on detached, and the call ends (exit 75) with one line:
`RUNNING: <what> (run <id>), started <time>. Next: ravenseat <command> --wait <id> (Bash timeout <ms>)`. Tracks and the
orchestrator start these calls in the foreground with Bash timeout 600000 and, on RUNNING, run the `Next:` command; never
`run_in_background` or a poll loop, so a long gate costs one more blocking call instead of a notification turn on the
whole context. The same command on the same commit is never started twice while one runs. Details, the hard cap and how
to turn it off: [queue.md, "Long calls: the wait mode"](queue.md#long-calls-the-wait-mode).

**Gate rows in the time log.** Every `--quick`, `--full` and `--precheck` run appends one row to the time log:
`{ time, event: "gate", track, branch, kind, gates, failed, duration_s, ok, exit, attempt, timed_out?, sha?, clean? }`
(`sha` = HEAD when the run started, `clean` = no uncommitted tracked changes then; the base gate's skip rule reads them). `track` is
`--track <id>` (`ravenseat merge` passes it, since HEAD is the base branch after a merge) or the id in a `<branchPrefix><id>`
branch, otherwise null. `gates` are the commands (or precheck checks) that ran and `failed` the red ones. `attempt`
counts the runs of the same kind for the same task (or the same branch without one), so `attempt > 1` is a rerun.
`timed_out: true` marks a precheck check that went over its budget. The row is fail open: it never changes the output
or the exit code. A setup error (precheck exit 2) writes no row. `durations` holds the seconds per command.
Since GF-6 a row also has `tree?` (git's tree id at the start, read in the same call as `sha`), `setup_hash?` (the gate
evidence entry's hash of the configured gate commands) and `toolchain?` (a short hash of the lockfile and the node
version); each is left out when it cannot be read. They are for measurement only: no decision reads them yet.

**Gate health.** `ravenseat gates --health [--json]` reads the gate rows of the time log and all its monthly archives
and prints, per command: runs, red, flaky, p50 and p95 seconds and the slowest run, slowest by p95 first, then the
flaky commands, then a HINT for every command never red in 50 or more runs: it may not catch anything, so try breaking
the code it guards and see that it goes red. It runs no gate and needs no slot. It lives under `gates`, not `cost` or
`doctor`, because it is about the gates themselves (time and whether they catch anything), not money or setup. Older
rows have no per-command seconds; a run of one command uses its total, so `timed` can be lower than `runs`.
The last line, `Would reuse (GF-6 measurement): N of M runs, X s saved (K same commit, U unknown)`, counts the quick and
full runs that an earlier green, clean run of the same kind and commands on the same tree, setup and toolchain would have
spared (lib/gateReuse.js). `same commit` runs are already covered by receive's exact-commit evidence, and `unknown` rows
predate the fields. It skips nothing and has no setting; it measures whether a later reuse step is worth building.

Each command also gets a **load factor**, for example `load x2.4 now, x1.1 on a calm machine`. Over the last 100 green
timed runs, `x2.4 now` is the latest time divided by the best one, and `x1.1 on a calm machine` is the median of the last
10 runs on a calm machine divided by the best one. A run is calm when its free memory (`min_free_memory_pct`, else
`start_free_memory_pct`, the free memory when the run started) was at least `loadGuard.allSlotsFreeMemoryPct` (40 % by
default). Red runs are left out, and a command needs 3 green timed runs before it gets a factor. A high factor now with a
low calm one gives a `LOAD:` line: the machine was busy, not the gate. A calm factor of 1.5 or more gives a `HINT:`: the
gate itself became slower. `--json` has `best`, `latest`, `loadNow` and `loadCalm` per command.

**Precheck (fail fast).** Before the class's full gate a track runs `ravenseat gates --precheck`. It runs the cheapest checks
first, in a fixed order, only on the files changed against `baseBranch` (committed since the fork point, staged,
unstaged and untracked; deleted files are left out), and stops at the first red one, so a red error shows up in a few
minutes instead of after a long full run. Only a green precheck goes on to the full gate, which is unchanged.

- The checks are `gates.precheck`: a list of shell commands, or objects `{ name, command, files, budgetSec }`. In a
  command `{changed}` is replaced by the relevant changed files (quoted), and `{file}` runs the command once per file.
  `files` are path patterns (as for the helpers: `*.ts`, `src/`, `**`); without them every changed file is relevant.
- A check is skipped (SKIP) when no changed file is relevant, for example only `.md` changed: no tests run. When
  nothing changed against the base branch, everything is skipped.
- `gates.precheck: null` (the default) gives the standard checks the project has, in this order: `node --check` on
  each changed `.js`/`.mjs`/`.cjs` file; `npx tsc --noEmit` when `tsconfig.json` and a local `tsc` exist; `npx eslint`
  on the changed code files when an eslint config and a local `eslint` exist; and the tests related to the changed
  code files (`vitest related --run`, or `jest --findRelatedTests`) when a local vitest or jest exists. Only local
  tools in `node_modules/.bin`, so `npx` never fetches from the network. `[]` turns the precheck off.
- Each check has a time budget (`budgetSec`, default `gates.precheckBudgetSec`, 120 s; the standard checks have 60 to
  180 s). Over the budget the check and its child processes are ended, the line says TIMEOUT with the reason, and the
  precheck stops with exit 3. That is a slow check, not a code error: the track goes on to the full gate.
- Output: one line per check (GREEN, RED, SKIP, TIMEOUT or NOT RUN, with the time); under a red one the command and its
  first error lines; then a final line. Exit 0 green, 1 red, 3 timeout, 2 setup error (for example the base branch was
  not found; `--base <ref>` picks another ref). `--json` gives the same as one JSON object (`ok`, `status`,
  `stoppedAt`, `base`, `changed`, `totalSec`, `checks`). The logic lives in `lib/gatePrecheck.js`.

## The base gate (a red base stops the merges)

Each track's gates run on its own branch, so two tracks can each be green and still break the base branch together (a
semantic conflict: one renames a function, the other adds a call to the old name; git merges both without a conflict).
The base gate (`baseGate` in `queue.config.json`, `lib/baseHealth.js`) records the base branch's health per tip in
`<dataFolder>/base-health.json` and makes `ravenseat merge` refuse other tracks while it is red.

- **Where it runs.** In the main checkout, on the base branch, where `ravenseat merge` already merges and runs `gates --quick`.
  No extra worktree (the shared links make creating and removing worktrees the hazard `cleanup-worktree.mjs`
  handles). The check never writes to the checkout; `ravenseat merge` warns when the checkout had or got tracked changes.
- **Which commands.** `baseGate.commands`, default `null` = the quick gates. Then the merge step's own quick gates run
  on the new tip IS the base check (nothing runs twice; it gets the budget `baseGate.timeoutSec`, default 900 s, as
  `gates.mjs --timeout-sec`). Other commands (for example the full gate) run as a `base-gate` step after the quick
  gates, with one budget for the whole list. The merge step's quick gates get the budget `baseGate.timeoutSec` in any
  case, also when the base gate is off or has its own commands, as in `ravenseat receive`: a test that hangs is red at
  the budget and never holds the merge. A track's own gate run (`ravenseat gates --quick` or `--full` in its worktree,
  without `--timeout-sec`) gets `gates.timeoutSec`, default `null` = `baseGate.timeoutSec`, so a hanging test is red
  there too instead of holding the track until its agent is stopped (`0` = no budget). Only the output tail (`baseGate.tailLines`, default `doneCheck.tailLines`)
  is kept, in `base-health-<sha>.md` next to the merge log, never the full output (it can hold secrets).
- **Before a merge.** Green for the current base tip: merge. Unknown (never checked, or the tip moved since the last
  check, for example a commit by hand): the check runs first. Red: `STOP`, exit 9, nothing done. Allowed while red:
  the open base fix task itself, and `ravenseat merge <id> --force-red-base` on the owner's word (logged in the time log as
  `base-red-overridden`).
- **Git hooks or config changed.** A check that changes what runs at the next git command gets no red verdict and no
  fix task: `ravenseat merge` stops for the owner, and `--resume` goes on once it is settled. The same goes for `ravenseat receive`.
  As orchestrator, pass the message to the owner and wait: `ravenseat surface accept --by owner` is theirs to run or to
  say (see [queue.md](queue.md), Git hooks and config). Never accept a difference on your own judgement.
- **Red after a merge.** The merge stays (never reverted automatically; the message gives `ravenseat undo <id>` and the
  `git revert -m 1 <sha>` line to do it by hand). An undo runs the base gate on its revert commit the same way. A fix task `<id>-BASE<n>` is added: value 10, `fixes` the merged task, the base gate as its
  `done_when`, and a mission that names the merge commit and the tail file. An open fix task is reused instead of a
  second one; a red tip no merge is known to have caused gets `BASE-<sha7>`. When the quick gates are red the merge
  flow stops as before (the task stays in review with `gate-red`; set it done after the fix task); when only other
  base gate commands are red, the task is set done, `fill` runs (and starts the fix task), and `ravenseat merge` exits 9.
- **Green again.** The next green check (normally the fix task's merge) clears the red.
- **The flaky check.** Before a red check freezes the base, only the failed commands run once more on the same sha
  (in the merge step for the quick gates, in the base-gate step and before a merge for the rest). Green on the rerun:
  `FLAKY: <command> was red, then green on a rerun`, the verdict is green with `flaky` in `base-health.json`, a
  `flakyGate` row goes to the time log (`flaky gate command(s)` in the Flow box of `ravenseat cost`), and a finding
  `Flaky gate command: <command>` is filed (`ravenseat finding list`; a second flake counts on the same finding). Nothing is
  frozen. Red twice: frozen as before. `baseGate.flakyRerun: false` turns the rerun off.
- **The skip rule.** When the merge commit has exactly the tree of the track tip (the branch already contained the
  base, or a fast-forward) and the track's own gate ran green on exactly that tip in a clean worktree with every base
  gate command (the gate row's `sha` and `clean`), green is recorded without running the gates again. How often it
  hits, and what the misses cost, is the **Gates run twice** row in Statistics and `ravenseat cost`.
- **Where it shows.** One `BASE <branch>: GREEN|RED|unknown ...` line in `ravenseat show` and the orchestrator pulse, and the
  board's status line under the title.
- **On and off.** `baseGate.enabled`: `"auto"` (default) is on when there are commands, `false` turns it off. Lite
  mode has no rule of its own: it is off until the project has a quick gate.

## The gate evidence (what a push and a merge trust)

A track's own gate runs are informational: its `RESULT gates=OK` is a claim. What the queue trusts is the gate
evidence store, `<dataFolder>/gate-evidence.json` (`lib/gateEvidence.js`), which only `gates.mjs` writes, in the main
checkout or with ravenseat's own `--evidence` run:

- `ravenseat receive` runs the quick gates itself on the delivered tip (in the worktree that has the branch checked out, with
  no uncommitted tracked changes) and saves the result as the task field `gate_check` (`ok`, `kind`, `tip`, `at`,
  `ran`, and `evidence_at` when an earlier green entry for that exact tip was reused). Red: the blocker `gate-red` and
  a fix round, as for a red done command. `ravenseat merge` refuses while that result stands (`--force-red-gate` on the
  owner's word, logged as `gate-red-overridden`); commits after a red result need a new `ravenseat receive`.
- A batch push needs `ravenseat gates --full` run in the main checkout, on exactly the base tip, with no uncommitted tracked
  changes: `ravenseat push-check` says `BLOCKED` while `gates.full` is set up and that entry is missing or red.
- A red full run reruns only its failing test files (rf1, `gates.flakyRerunFiles`, on by default), once, on the same
  commit, in the same run: never the whole suite again for a few red tests. Green then is green with `flaky_files` = the
  files; push-check accepts it and prints a `FLAKY` line naming them, and the run files a finding per file. Red again
  names every red file and the command for only them, and the BLOCKED line names the files: fix them, then a fix in
  tests or docs only is proven by `ravenseat gates --delta`, any other change by `--full`. When the files are not known
  (not a plain vitest run, or its output does not account for every failure), a time-out, a dirty tree or more than
  `gates.flakyRerunMaxFiles` red files: no rerun, one line why, and the full red stands.
- The delta proof (DP-1, `gates.deltaProof`, on by default): when only tests and docs changed since the newest commit A
  with a green full run, `ravenseat gates --delta` in the main checkout runs the quick gates on the tip T against A (in
  this repo `scripts/test-changed.mjs --gate` then runs the changed tests and the doc readers) and records a `delta`
  entry. The push check and the push guard accept T when that entry is green with more than 0 tests and a clean tree
  after the run, A's full entry is green for the current setup, A is an ancestor of T, and git's own diff A..T is still
  tests and docs only (lib/deltaClass.js: the docs are only README, CHANGELOG, INSTALL, ARCHITECTURE and CONTRIBUTING
  at the root; config, package and lock files, setup files, helpers and fixtures under `__tests__`, deleted or renamed
  tests, an added only/skip/todo/fails marker and anything else need `--full`). The verdict
  says "full GREEN at A, only tests/docs since (delta GREEN at T, n tests)", never just GREEN. A is the newest commit
  on T's first-parent line with a full run; a red run there is never stepped over to an older green one. A red full
  run on A still counts when it recorded its failing test files (a `--full` run whose vitest output accounts for every
  failure) and each of them changed since, so the delta run ran them green ("full RED at A only in n test file(s)
  changed since, ..."). The base must come from `ravenseat gates --full` in the main checkout: a plain `npm test` or
  `npx vitest run` records no evidence, so it can never be a delta base. Docs only (the owner's decision, dp1 item 15):
  when A..T is only those root docs and no test file, and A's full run is green, the push check, the push guard, the
  board and the GitHub texts accept T with no delta run, saying "full GREEN at A, only docs since (no tests to run)";
  `gates --delta` there still runs the quick gates (lint) and says the same. A red A with a docs-only change is never
  proven (nothing was fixed).
- Out of the agents' reach: the push guard denies a queue agent's shell command that names the store or passes
  `--evidence` or `--cwd` to the gate runner, or that writes `queue.json`, `base-health.json` or `queue.config.json`
  (a redirection to one, or one named with a writing command such as `cp`, `mv`, `rm`, `tee`, `sed -i`, `Set-Content`
  or `writeFileSync`; reading them stays free). It reads the names as the shell does: in any case, without quotes or
  backticks, and with backslashes both dropped and read as a path separator, so `GATE-EVIDENCE.json` and
  `gate-"evidence".json` count. The Bash rule cannot tell the data folder's `queue.json` from another one, and a write
  it cannot read (a script file, a name built at run time) goes through.
  The write guard (`hook-write-guard.mjs`, PreToolUse on
  `Write|Edit|NotebookEdit`, `lib/writeGuard.js`) denies a queue agent (track, track-d, the reviewers and helpers) a
  direct write to `gate-evidence.json` anywhere, and to the data folder's `queue.json` and `base-health.json`. The
  main session is never stopped, and the hook is inert without `queue.config.json`. Both are guards against mistakes
  and casual forgery, not a security boundary: the agents run as the same OS user.
- Write warnings for tracks: the same hook never stops a track's write, but it tells the track (once per file and kind,
  as added context) when the write will be stopped later: a protected path the task does not own (merge stops on it),
  a new skip or focus marker in a test file, or a test file that loses all its assertions (receive flags it as
  weakened). The track is told to ask the owner, or to fix the code instead of the test. Reviewers, helpers and the
  main session get no warnings (`lib/writeWarn.js`).

## A merge that survives interruptions

`ravenseat merge` runs several steps in a row, so it guards against being cut off or run twice (`lib/mergeLock.js`):

- **One at a time.** A lock `<dataFolder>/.mergeLock` (pid, host, start time, task) lets one `ravenseat merge` run per repo.
  A second one stops at once and names the holder. A lock whose process is gone (same host) is taken over at once, one
  from another host after 6 h; a merge that is still running is never taken over, however long it runs. The message
  names the merge that was cut off. A `merge.lock` file left by an older version is still honoured.
- **No merge on top of an unfinished one.** A merge, rebase, cherry-pick or revert in progress in the main checkout
  (`MERGE_HEAD` and the like) refuses `ravenseat merge` and `merge-track.mjs` (exit 5), with how to finish or undo it.
- **Done only when merged.** After the merge step and again before `done`, the track tip must be in the base
  (`git merge-base --is-ancestor`). Otherwise the task is not marked done and stays in review. The merge commit is
  stored on the task as `merge_commit`.
- **The checked tip, and only that.** `ravenseat merge` passes the tip its checks ran on (`merge-track.mjs --tip <sha>`),
  and that sha is what is merged. A branch that moved after the checks stops the merge (exit 6, nothing touched): the
  new commits need `ravenseat receive <id>` again. After the merge the merge commit's second parent must be that tip;
  otherwise the stop says NOT MERGED AS CHECKED and the task is not marked done.
- **No conflict left open.** Before the real merge, `merge-track.mjs` runs a trial merge of the tip
  (`git merge-tree --write-tree`, objects only) and puts each conflicting file through its text merge in memory. A file
  that needs a hand fix stops the merge before git touches the checkout: "MUST BE RESOLVED BY HAND (trial merge with git
  merge-tree: nothing was merged, the checkout is untouched)". Conflicts the text merge resolves are merged as before. On
  a git older than 2.38 there is no trial merge (a NOTE line says so), and git leaves such a merge open as it used to.
- **Resume.** Every step is recorded in `<dataFolder>/merge-state-<id>.json` as it starts. After Ctrl-C, a crash, a
  stop after the merge (the migration push, a red gate) or, on a git older than 2.38, a conflict resolved and committed
  by hand, `ravenseat merge <id> --resume` runs only the steps after the merge that have not run (migration push, gates,
  base gate, done, fill). A plain `ravenseat merge <id>` on a branch that is already in the base says so and gives that command.

### What happens when it is cut off

Tested by killing the real process without warning (`__tests__/queueFaultInjection.test.ts`). In every case no work is
lost, nothing is merged twice, and nothing is marked done unless it is in the base.

| Cut off | State left behind | What to do |
|---|---|---|
| Right after the git merge, before the queue knows | The merge is in the base, the task is still in review, a stale lock | `ravenseat merge <id> --resume`. A plain merge takes over the lock and says the same, without merging again |
| In the gates, after the merge | The same, and the state says the gates were running | `ravenseat merge <id> --resume` runs the gates again and marks done once |
| Right after the task was marked done | The task is done, the state says what is left | `ravenseat merge <id> --resume` runs only what is left |
| During a write of `queue.json` | A temporary file next to an intact `queue.json` | Nothing: the write is a rename, so the old state stands |
| `queue.json` broken by other means | Every command stops and names `queue.json.prev` | Look at the copy, then copy it over. The queue never restores it by itself |
| A bad change found hours later | `queue.json.prev` is only one write older | `ravenseat doctor` names the rolling copies in `<dataFolder>/snapshots/` (`queue.1h.json` up to `queue.7d.json`; `stateSnapshots.tiers` in queue.config.json, `enabled: false` turns them off). Copy the one you want over queue.json while the queue is stopped |
| Two merges at the same time | One holds the lock, the other is refused and changes nothing | Run the refused one when the first is finished |
| An agent dying in the middle of a track | The commits and uncommitted work stay in the worktree | `ravenseat resume <id> --reason context` (not a fix round). If the attempt still reads as running: `ravenseat attempt close <id> --outcome interrupted` first |
| `ravenseat receive` killed in its checks | The task is still running, and no result was recorded | `ravenseat receive <id>` again: the package is made anew |
| A real conflict in a merge | Nothing: the trial merge stopped before git touched the checkout, and the task stays in review with the files in `merge_conflict` | Resolve it on the branch: `ravenseat resume <id> --reason fix` (the fix round merges the base into the branch), or `git merge <base>` yourself in the track's worktree. Then `ravenseat receive <id>` and `ravenseat merge <id>` |
| The same on a git older than 2.38 | Git has the merge open, and every merge refuses until it is settled | Resolve and commit, then `ravenseat merge <id> --resume`. Or `git merge --abort`, and the task is as it was |

Not covered: a kill while the queue's own lock file is being written, and a disk that fails in the middle of a rename.

## The wiring spec stops done

A track never edits a hotspot it has not agreed in `hotspot_patch`. It writes what to add where in `track-result.md`,
one line per change, in a fixed format:

```
WIRE src/routes.ts | after the last import add `import { Reports } from './reports'`
WIRE src/registry.ts | append `registry.push(Reports)` at the end of the list
```

`ravenseat receive` records each line as an open item on the task (the field `wiring`): a short id (`W1`, `W2`, ...),
the target file and the one-line description. A second receive of the same report adds nothing; a fix round's report
adds only the new lines, and no item is ever dropped. `receive` lists the open items with the commands that close
them, and `ravenseat show <id>`, `ravenseat state` (`wiring`), `ravenseat next`, `ravenseat show` and the board's task
detail ("Open wiring") show them until they are closed.

`ravenseat set <id> done` and the done step of `ravenseat merge` refuse while an item is open, with one line per item.
The merge itself is in by then; `merge` stops before `done` and keeps its state. Apply each item on the base branch,
commit it, close it, and run `ravenseat merge <id> --resume` (done and fill):

```
ravenseat wiring <id>                                     # the items, open first, with the commands
ravenseat wiring <id> W1 --commit <sha>                   # done in this commit
ravenseat wiring <id> W2 --reject "<reason>"              # not needed, and why
```

`--commit` takes only a sha (4 to 40 hex characters), and the commit must exist, be in `baseBranch` and change the
item's target file. `--reject` needs a reason that is not empty. Both are kept on the item with the time and `--by`, are
logged in the changelog (`ravenseat undo` takes one back), and are refused from inside a track worktree: a track does
not close its own spec.

The report is a track's text, so it is treated as data. Nothing in a `WIRE` line is run. The file must be a plain
relative path in the repo (no `..`, no drive, no spaces or shell characters), the description is one printable line
of at most 200 characters, and at most 20 lines are read from one report. A `WIRE` line that breaks the format still
becomes an open item, without a file, so a malformed spec stops `done` instead of being lost; it can only be closed
with `--reject` (say what you did instead).

The setting `wiring.stop` (default `true`, `false` in Lite mode, Advanced) turns the stop off. Then `done` passes with open items, says
`WIRING STOP OFF` with the items, and they stay open on the task. Turning it off is a weakened guard: `ravenseat
settings` and `ravenseat doctor` name it, as for the other guards.

## The review findings stop the merge and done

The reviewers chosen for a class (`reviewers`, plus the ones the review signals lift in) each end their report with a
`FINDINGS` line and one `FINDING` line per finding (see "Review to gate"). `ravenseat merge` reads the newest report
from each of them after the review package was built, and stops when one is missing or reports `H>0`:

```
STOP: A is not merged: no FINDINGS report after the last receive from reviewer-security (receive chose them; ...).
```

Run the missing reviewer, or a fix round for the HIGH, and merge again. On the owner's word only,
`merge <id> --allow-unreviewed` goes past it and is logged as `unreviewed-overridden` (the agent guard keeps the flag
from the queue's agents). `review.requireFindings` (default `true`, Advanced) turns the gate off; turning it off is a
weakened guard. A class with no reviewers (K, U) has nothing to wait for, and the light review (`reviewer-light`, for a
K task in a project without gates) is advice: its findings become items, but the gate never waits for it.

A fix without a proven red test is a warning at `receive` by default (`gates.fixWithoutTestWarning`, on, can leave only
the plain red on base line). With `gates.redOnBaseStrict` on (opt-in),
`merge` also stops on it, and `merge <id> --allow-no-test` goes past it on the owner's word, logged as
`no-test-overridden`; the agent guard keeps that flag from the queue's agents too.

Each finding becomes an item on the task (the field `review_items`), keyed `<reviewer>#<round>:<code>`, for example
`reviewer#1:M2`. `merge` records them, and so does `ravenseat resume <id> --reason fix`, before the fix round, so a
finding the orchestrator leaves out of the findings file is still on the task. Recording again adds nothing. Then
`ravenseat set <id> done` and the done step of `merge` refuse while an item is open, next to the wiring items, and
`merge <id> --resume` runs done once they are closed. An item is closed in one of four ways:

```
ravenseat review-item <id>                                 # the items, open first, with the commands
ravenseat review-item <id> reviewer#1:M2 --commit <sha>    # fixed in this commit (in baseBranch, changes the file)
ravenseat review-item <id> reviewer#1:M3 --done "<what>"   # fixed outside git (a hosted setting, a registration)
ravenseat review-item <id> reviewer#1:L1 --task <other>    # placed in an unfinished task
ravenseat review-item <id> reviewer#1:L1 --batch           # placed in the review-rest batch task
ravenseat review-item <id> reviewer#1:L2 --reject wont-fix --note "<one sentence>"
ravenseat review-item <id> --defer-all-L                   # every open LOW that may wait, into one batch task
```

A rejection takes one of the codes `false-positive`, `pre-existing`, `duplicate` or `wont-fix`, plus one sentence. A
finding marked `mechanical` or `before-merge` belongs to this merge, so it can only be fixed or rejected; a line that
could not be read can only be rejected, after reading the report. `--batch` and `--defer-all-L` add to an open task
labelled `review-rest` in the same project, or make one (`<project>-RV<n>`, or `<feature>-RV<n>` without a project,
`<id>-RV<n>` without either; class K, low value, the batch queue in Full mode). Its title names every source track, and
it owns the files the items name (`reviewItems.ownFiles`). The finding text goes into that task as data, never as
instructions. When only the batch queue is left, `show` names the next step (`batch pack`, or `edit <id> --json
'{"batched":false}'` to start one alone).

Each close writes one row in the finding log (`findings.jsonl`) with the disposition, so the log can count
what reviewers find and what is done about it; a LOW or an `other` finding is logged but not counted. Closing is logged
in the changelog (`ravenseat undo` takes it back) and refused from inside a track worktree: a track does not close its
own review.

The other sources write to the same log when they catch something, one row each, with nothing extra run for it: a
red track gate (one row per red command, with the inspection queue's signature; a red `--precheck` is none, the gate
catches the same) and a flaky one (LOW), a failed CI
check (`push-check --watch-ci`, one row per failed job; an infrastructure failure is none), a new base fix task (HIGH),
a red done command (a tampered one is HIGH), red on base `unproven` (LOW) or `tip-red`, the test-weakening check at
receive (its own source `test-weakening`: counts and paths, never a marker line; `testWeakening.findingLog` false
turns it off), the secret scan's hits at
receive (HIGH: paths, line and rule names, never the value), a GATE line, `ravenseat finding`, a new `fixes` link in
`add` or `edit`, and `qa deviation`. A fix task (`fixes`, a QA or base fix, a task from a finding, a GATE line) whose
red on base verdict is `no-tests` or `unproven` is one MEDIUM row with the verdict on `test_added` and the status
`fixed-without-test`, which the repeat count counts twice; a GATE-line fix carries it on its GATE row (see "A fix
needs a red test first" in queue.md). The excerpt is short, without code, and masked; the QA and fix-link rows hold only
ids. Logging is passive: nothing is printed, and a row that cannot be written gives one WARNING and never stops the
command. Reading the same report or delivery again (a second receive, a second CI watch of a sha) adds no row.

Track gates are logged only from the orchestrator's evidence runs: `receive` and `merge` (they pass `--evidence`)
and runs in the main checkout. A track's own runs of `ravenseat gates` in its worktree are trials while it works (red on
purpose before a fix, red while half done), so they add no row; the time log still counts every run. This was decided
as recommended to keep the log quiet, and can be reversed.

**The stage.** Every row also names the stage of the pipeline that caught it (`stage`): `track-gate` (what ravenseat
checks on the delivered tip at receive: its gate run in the track's worktree, the done command, red on base, the
secret scan, test weakening), `merge-gate` (the merge's quick gates in the main checkout, the done command at merge, the
base gate), `test-after-merge` (the quick gates rerun after a merge), `ci`, `review` (round 1), `fix-round` (a later
round), `qa` and `post-merge` (a `fixes` link); `pre-check` is in the list for rows logged from outside. A source that
cannot tell writes null, never a guess: a GATE line, `ravenseat finding`, and a flaky track gate row read back without
its run. Rows from before the field have none and are read as they are; `ravenseat finding stages` fills them once
where it is certain (a dry run first, `--apply` writes follow-up rows).

**External findings.** `ravenseat finding log` takes findings from a review run outside Ravenseat (one on the command
line, or many with `--from <file.jsonl>`) as rows with the source `review:external:<name>`, the stage, the commit, the
class and the severity, through the same row form (masking, caps, the rule class). The repeat count and the statistics
count them like any other row. The name is kept for the owner's statistics only: no text an agent reads (a mission, a
fix round, a reviewer prompt, a guard proposal, which holds class, area, task ids and paths) is built from the source.
`ravenseat xreview` wraps this for a review the owner runs by hand: `pack` writes a neutral package bound to the tip sha
(diff without private paths, masked and capped, the locked criteria, a report excerpt, the fixed answer format; it names
no reviewer, model or tool), `import` brings the answer back as such rows with stage `review` and that sha, `judge`
records the owner's verdict as a follow-up row, and `list <id> --fix-file` gives a fix round the findings as plain
`file:line` lines with no source ([queue.md](queue.md#reviews-you-run-by-hand)). `xreview list --sources` compares the
review sources for the owner (unique H/M, overlap, false positives, hand-entered time and cost in the data folder);
it is the one place the names are shown together, and no agent reads it.

**What could have caught it.** A row may carry `catchable_by` (`gate`, `probe`, `test`, `instruction` or `no`). An
imported review writes it in its answer; the project's reviewers write it as a last ` | catchable_by: <value>` segment
on an H or M `FINDING` line when `review.catchableBy` is on (off by default: the prompt line costs a few tokens per
finding, and off leaves the prompts as they were). The prompt line asks only what could have caught the finding, never
who found it, and a missing value is one warning line, never a stop.

**The class comes from a rule first.** When a row is made, a rule register (`failure-rules.json` in the plugin) gives
it a class from what the source already saw, with `class_source: rule`. No agent and no extra run is involved. The
rules are tried in this order, and the first that matches wins:

| Match | Reads | Examples |
|---|---|---|
| `event` | what the source itself saw | a secret hit gives `secret-leak`; a flaky command, red on base `unproven` and the test-weakening check give `test-weakening` |
| `code` | the excerpt of a red gate, CI job, base gate or done command | `TS2532` gives `null-undefined`, `TS2307` and `ModuleNotFoundError` give `dependency-build`, any other TS code gives `contract-drift`, "offset-naive and offset-aware" gives `time-zone`, `relation "x" does not exist` gives `migration-schema` |
| `signal` | the review signal that hit on the task and lifted this reviewer in | `raw-sql`, `html-sink` and `url-from-data` give `injection`; `access-rule` and `auth` give `access-control` |
| `kind` | the kind of the red command (as the Checks tab reads it) | `tsc` gives `contract-drift`; a build or a dependency audit gives `dependency-build`; a migration run gives `migration-schema` |

A plain red test, a lint error and red on base `tip-red` name no class, so they stay `other`. The class an agent wrote
on its own line (GATE, FINDING) always wins; a rule only fills in where the agent wrote `other` or `-`. When two rules in
the same tier give different classes (a command that is both a build and `tsc`), the first is kept with
`confidence: low`, and a low row never gives a suggestion. A rule that fails gives `other`, never a stop.

A project adds rules or turns core ones off in `docs/queue/failure-rules.json`, the same way as its classes in
`docs/queue/failure-classes.json`:

```json
{ "rules": [
  { "id": "audit-missing", "code": "audit row missing", "class": "audit-trail" },
  { "id": "kind-build", "off": true }
] }
```

A project's rules are tried before the core ones in the same tier, and may give the project's own classes. An id must
be kebab-case and not a core id, the class one the project has, and a `code` pattern a valid regular expression of at
most 300 characters. An entry that is not valid is skipped, a broken file gives the core rules, and `ravenseat doctor`
shows one `taxonomy` WARN naming what was ignored (nothing while the files are fine).

The setting `reviewItems.stop` (default `true`, `false` in Lite mode, Advanced) turns the done stop off. Then done
passes with open items, says `REVIEW ITEM STOP OFF` with the items, and they stay open on the task.

## Gate from incident (a failure becomes a check)

The base gate catches a red base; it does not stop the same kind of mistake from coming back. So when a post-merge
defect shows up (a bug found in merged code), the base goes red (a `<id>-BASE<n>` or `BASE-<sha7>` fix task), or the
owner reports a bug, the orchestrator asks whether the failure class is repeatable: could another track make the
same mistake? Only then does it propose a regression gate next to the fix: a task with `"labels": ["gate"]` and the
title `Gate: <failure class>`, proposed for the owner to approve. A one-off (a typo, a single wrong value) gets the fix
only, and an open gate task for the same class is extended instead of duplicated.

The gate mission uses the same criteria as [`/ravenseat:review`](#review-to-gate-ravenseatreview) ("The gate criteria" in
`skills/review/SKILL.md`): clear purpose, a reproducible failing example, low maintenance cost, red first, and the
check lives in the project's own gates. Red first is part of the task: its `acceptance` includes the red-first
criterion, `done_when` runs the new check when the project has a command for it, and the track's `track-result.md` shows
both runs (failing without the fix, passing with it). A separate fix task `depends_on` the gate task so the check is
seen red on the real bug. The loop step is in `skills/parallel-wave/SKILL.md` ("Gate from incident").

## Repeated failures and the guard registry

A red gate or a red CI run is fixed once, alone, and the next one of the same kind is fixed once again. The inspection
queue sees that it is the same failure. Every red gate command in the time log carries a short first error line, and
every red CI check its failed job and step. `lib/failureSignature.js` normalizes the line (paths, line numbers, times,
ids and shas go; secrets are redacted) and gives it a signature, so the same failure in two worktrees or on two commits
is one signature.

`ravenseat inspection` (and the pulse, at most once an hour) groups the signatures from the last
`inspection.windowDays` days (30). It counts incidents, not runs: a task, a branch on a day without a task, or a pushed
commit. One track's red-fix-red loop is one incident. At `inspection.minRepeats` incidents (2) the entry becomes ONE
proposal, `INSP-<n>`, through the normal proposal flow:

- `ravenseat approve <id>`: it goes to the batch queue (full mode) and an agent picks the cheapest guard that works: a
  gate (red first), an instruction line, a review point, or nothing. Never built without your yes, and never
  auto-accepted, whatever the auto-accept rules say.
- `ravenseat cancel <id>`: rejected. It stays rejected until its incidents in the window double.
- `ravenseat inspection snooze <id> [--days 14]`: held until the date, then proposed again if it still repeats.

At most three proposals wait at a time. The state is `<dataFolder>/inspection.json`, rebuilt from the time log on every
scan; queue.json is not touched. `inspection.mode off` turns it off.

The guard registry (`inspection.registryFile`, default `.ravenseat/guards.json`) is a tracked file: one entry per guard
with its title, a one-sentence explanation, the kind (gate, instruction, review or none), what it guards against (a
signature, a lesson, or a failure class with the area it covers), the task that built it, the date and the status (active or retired). The inspection task (and every gate task) ends
with one line in its report, `WIRE <registry file> | ravenseat guards add --from-task <id> --kind ... --explain "..."`, and the orchestrator runs it after the
merge: the task owns its test path (`tests/guards/` unless the proposal names one), never the registry, so gate tasks run in parallel. A gate task from the finding log (or a GATE line with a class) records its guard with
`--class <failure class> --area <path>` instead of naming the class as text, so the repeat count sees when the guard
did not hold; the class must be one of the project's (the core ones and `docs/queue/failure-classes.json`), and the
entry holds the class, the area and its one sentence, never an excerpt. A built task without an entry is listed by `ravenseat inspection` and the board, with the command to add it.
`ravenseat guards` lists the registry, and `ravenseat guards retire <id>` keeps an entry but marks it retired.

Each entry has a `measures` object. For a gate with a command, Ravenseat fills it when it shows the registry, from the
gate rows: runs since it was built, red runs, "caught N times since built" and the last red. It is never written back,
so the file does not change on every run. Later measures fit in the same object without a new format. One idea is a
sabotage test: break the guarded code on purpose in a throwaway worktree and record whether the guard CATCHES it,
catches it PARTIAL(ly) or is BLIND to it. That is not built.

The board's Checks tab shows both: a Guards section and the open Repeated failures ([the Checks tab](checks.md#the-guard-registry-and-repeated-failures)).
`ravenseat gates --health` ends with the last inspection state (read-only).

### Repeats on class and area, and a guard that did not hold

A signature only matches the same red command with the same first line. The same kind of mistake in the same part of
the code, found by review one week and by a gate the next, has none in common. The finding log has the class and the
area of every finding, and `lib/findingRepeats.js` counts them in plain JS during the inspection scan and when the
Checks tab is read (no tokens, no output of its own; `learning.repeats`, on):

- **Due:** 2 incidents (separate tasks) of a class in one area within `learning.windowDays` (90), or 3 across the
  project when no single area is (`learning.areaRepeats`, `learning.projectRepeats`). Only rows with `counts: true`
  count, and `confidence: low` and `other` never do. A `fixed-without-test` incident weighs twice, so an untested fix
  and one more is enough across the project; one untested fix alone is never a repeat. An old row whose `test_added`
  is a path or a list (from before the red-test-first rule) reads as verdict null and counts once.
- **Guard failed:** the class back in an area after a guard for it was in place there (an active registry entry with
  `against.class`, a done gate task proposed from the log, or a row that names its guard), after a fix there with a
  proven red test, or after an untested fix when either one is H. A plain repeat after a review fix is not one. It is
  the one important gap: the card "A guard did not hold" on the Checks tab, with the red marker
  (`learning.guardFailedMarker`, on), until a newer guard or a fix with a proven red test is in place there. It stops
  nothing.
- **Proposals** (`learning.proposals`, off by default, with one setup tip and one Checks card): each due class and area
  becomes one gate task, `Gate: <class> in <area>`, through the same rules as a GATE line. It is always proposed, never
  approved here, also with `gates.fromKnownBugs auto`. The proposals ride on the inspection scan, so they need
  `inspection.mode on` (the default).

**One cap for all proposals** (0i, owner decision 3): at most three proposals wait for the owner at a time, from the
inspection queue, the GATE lines and the finding log together (`lib/knownBugGate.js sharedProposals`). A full cap
leaves a due entry waiting for the next scan; nothing is dropped. The same class and area again extends the open
task, a done one counts as a guard, and a cancelled one is never proposed again for that class and area.

## Batch push (the push threshold)

Every push of the base branch runs the whole CI. Pushing per small change burns CI minutes quietly, so pushes come in
batches, and the batch is measured in **merged tasks**, not commits: one track gives several commits plus a merge
commit. Projects with gates and the harness as their safety net push 20 to 500+ commits per batch.

- **How the batch is counted.** The first-parent line of `<remote>/<baseBranch>..<baseBranch>`: a merge commit with
  the subject `Merge branch '<branchPrefix><id>' ...` (what `ravenseat merge` writes) is one merged task, distinct ids, so a
  task merged again after a fix counts once. Commits (`git rev-list --count`) are the secondary figure. The remote ref
  is the local one as of the last fetch; nothing here fetches. The age is when the oldest unpushed commit landed on
  the base branch (`lib/pushBatch.js`).
- **The verdict.** `ravenseat push-check` prints `Batch: N merged task(s) / M commit(s) unpushed, oldest <age> old; base
  GREEN|RED|not checked at <sha>` and one verdict line (`--json` has it under `batch`):
  - `READY`: at least `push.minTasks` merged tasks, or the oldest work is older than `push.maxAgeHours`;
  - `NOT YET (n of minTasks)`: below the threshold;
  - `BLOCKED`: the base is red at the tip (the [base gate](#the-base-gate-a-red-base-stops-the-merges)), the remote has
    commits the base branch does not, or (mode `threshold`) there are commits outside the queue;
  - `LARGE`: at least `push.warnTasks` merged tasks: push recommended (a large batch makes a red CI harder to bisect).
    A warning, never a block;
  - `NOTHING`: nothing to push.
  The verdict does not change push-check's exit code: 0, or in mode `threshold` 2 for commits outside the queue. In mode
  `owner` such commits are one neutral line, with the command that leaves them out when there is a safe cut point, and
  `ravenseat external` lists them: nothing goes out before the owner's word anyway.
- **The modes.** `push.mode` `"owner"` (the default): the orchestrator never pushes on its own, only when the owner
  says "push", as before. `"threshold"`: the orchestrator may push by itself when push-check says `READY` or `LARGE`,
  never when it says `BLOCKED` (and never with external commits the owner has not answered for).
- **The push guard's reminder.** A plain `git push` of the base branch by the orchestrator below `push.minTasks`, or
  with the base red at the tip, gets Claude Code's confirmation dialog: `4 of 10 merged tasks since the last push ...;
  push anyway?` or `base is red at <sha7>; push anyway?`. This applies in both modes (in owner mode the owner is the
  one pushing, and a reminder is cheap). It never denies: the owner can always push. `minTasks: 0` turns the count
  question off; the red-base question stays. Tracks never push, and nothing changes for them. The guard costs one
  `git log` and only for a push of the base branch; any error lets the push through.
- **Where it shows.** push-check, and the board's status line next to the base health (`Push: 4 of 10 tasks, NOT YET`).
- **After the push (optional, off by default).** With `issues.onPush` on, push-check prints the hint to run
  `ravenseat issues report` (a preview) and then `--post`, which comments on or closes the linked issues. With
  `push.pr: "draft"`, the batch can go out as one draft pull request instead: `ravenseat pr` moves
  `ravenseat/batch-<date>` to the base tip and prints its push (the branch must be in `push.allowBranches`, so the push
  guard judges it), then `ravenseat pr --post` opens the PR. Ravenseat never runs `git push` itself, every `--post`
  asks first, and a failed post never fails the push. The details: [GitHub issues](queue.md#github-issues).

| Key | Default | Meaning |
|---|---|---|
| `push.mode` | `"owner"` | `"owner"`: push only on the owner's word. `"threshold"`: the orchestrator may push on `READY` or `LARGE` |
| `push.minTasks` | `10` | Merged tasks for `READY`; below it the guard asks. `0` = no lower limit |
| `push.warnTasks` | `50` | From this many merged tasks the verdict is `LARGE` (push recommended). `0` = off |
| `push.maxAgeHours` | `null` | When set, unpushed work older than this makes the batch `READY` below `minTasks` |
| `push.ciWatch` | `"off"` | `"github"`: the optional CI watch after a batch push (`ravenseat push-check --watch-ci <sha>`, needs `gh`) |
| `push.ciWatchIntervalSec`, `push.ciWatchTimeoutMin` | `60`, `90` | The CI watch's poll interval and its cap (exit 10 after it) |
| `push.pr` | `"off"` | `"draft"`: `ravenseat pr` opens one draft pull request per batch from `ravenseat/batch-<date>` |

**The CI watch (optional).** The local gates are the rule (a push needs a green `ravenseat gates --full` on the tip), but CI
can still go red on what a batch push sent. `push.ciWatch: "github"` (default `"off"`, needs the `gh` CLI) turns on
a safety net: right after a batch push the orchestrator starts `ravenseat push-check --watch-ci <sha>` in the background
(`run_in_background`; push-check prints the command when the watch is on). It polls `gh run list --commit <sha>`
every `push.ciWatchIntervalSec` (60) and exits when the runs are done, like `ravenseat wait`:

- exit 0 `CI GREEN`: every run is green;
- exit 9 `CI RED`: a check failed. One fix task `CI-<sha7>` (value 10, class K, waiting, as the base fix task) and
  the base is marked red at the tip with that task as its fix task, so `ravenseat merge` lets only it through;
- exit 0 `CI INFRA`: every red run failed outside the code (cancelled, timed out, a runner that never started or went
  away, billing). An owner question `ci-<sha7>-infra` (rerun the failed jobs or ignore). Nothing is frozen;
- exit 10 `TIMEOUT`: not done after `push.ciWatchTimeoutMin` (90) minutes. Exit 0 also when no run shows up for the
  commit within 10 minutes (no CI for this push).

Only the failed jobs' log is fetched (`gh run view --log-failed`), and only its tail is kept (about 8 KB, 60 lines),
redacted with the secret patterns of `lib/secretScan.js`, in `<dataFolder>/ci-<sha7>.md`. The task and the question
name that file and never hold the log. A second watch of the same sha (a rerun) finds the task or the question and
adds nothing. `ravenseat doctor` checks the keys.

**Recommendation.** New users: keep `"owner"`. Projects with expensive CI: `"threshold"` with `minTasks` 10 and
`warnTasks` 50, then tune; the numbers are yours to choose. A `maxAgeHours` (for example 24) keeps a slow week from
holding work back.

**Cheaper CI per push.** `ravenseat doctor` scans `.github/workflows/*.yml` that run on push (a text scan, no YAML parser):

- WARN without `concurrency` and `cancel-in-progress: true`: a newer push does not stop the older run. Add
  `concurrency: { group: ${{ github.workflow }}-${{ github.ref }}, cancel-in-progress: true }` at the top level.
- INFO without a `paths` or `paths-ignore` filter: a docs-only push runs the whole CI. Add for example
  `paths-ignore: ["**/*.md", "docs/**"]` under `on.push`.

**Secret check and deploy commands in the push guard.** Before a plain push of the base branch by the orchestrator,
the guard scans the added lines of every commit the push sends (`git log -p --no-merges
<remote>/<baseBranch>..<baseBranch>`, so a key added in one commit and deleted in the next is still found): with
gitleaks when it is on PATH, otherwise with a few built-in patterns (private key headers; AWS, GitHub, GitLab, Slack,
Stripe live, Google API and OAuth, Azure storage, OpenAI, Anthropic, Supabase `sb_secret_`, npm, SendGrid, Hugging
Face and DigitalOcean key formats; JWTs; a GCP service account file; and, outside test, fixture, example and docs
files, a URI with a password (`scheme://user:pass@host`), a value line in a `.env` style file and a generic
`password=`/`secret=`/`token=`/`SERVICE_ROLE_KEY=` with a long value). A hit gets the confirmation dialog with
file:line, the rule and the commit, never the value; a false alarm is answered with "push anyway". It never denies. A
log over `secretScan.maxBytes` falls back to the net diff. A scan that does not finish asks too and says why: a net diff
larger than `secretScan.maxBytes`, a timeout or any error. The whole scan has 6 s (`DEADLINE_MS` in
`lib/secretScan.js`), below the push guard hook's own 10 s, and no git or gitleaks call gets more than is left of it
(`secretScan.timeoutMs` is the limit per call within that), so a slow scan asks instead of being killed with the hook,
which would let the push through without a question. A first push (no remote ref) scans the branch minus what the remote
has on other branches.
`secretScan.enabled: false` turns it off. With the batch question, both are asked in one dialog.
**The same scan at receive** (off by default: `secretScan.atReceive`). On, `receive` scans the track's own commits (`<baseBranch>..<branch>`) with the same patterns,
exceptions and time limit, before anything is merged: once merged, a key is in the base branch's history, and the push
check could only stop it from leaving the machine. A hit opens the blocker `secret-found` (file:line and the rule, never
the value, also kept on the task as `secret_found`), and `merge` refuses while it is there. Every commit counts, so the
fix round takes the key out of the branch history (it rewrites the commits that added it); the next clean receive closes
the blocker. A false alarm: `merge --allow-secret`, which only the owner and the orchestrator may pass (the agent guard
refuses it like `--allow-guard`), logged as `secret-overridden`. A scan that does not finish warns and blocks nothing.
**Opt-in checks.** A new check comes off, so an update never adds a WARN or FAIL by itself: the scan at receive,
`secretScan.allowlist`, `gitignoreCheck.enabled` and `share.queueData` (offered only in a private repo) below. Each is offered three quiet ways: `setup` prints one `TIP:`
for all the checks that are off, with one line per check, so you get one question; each check is in it once ever
(`<dataFolder>/setup-tips.json`); the Checks tab has a low card with "Turn on" (`ravenseat checks
turn-on <card>`), which you may set aside for good (a no in setup runs `checks dismiss <card>`, the same
set aside); and `doctor` shows one INFO line naming the setting, but only while an important gap is there, also when
the card is set aside (`doctor --all` shows them all). A card is high,
and lights the tab's red dot, while an important gap is there: a key in a tracked approved command,
`.claude/settings.local.json` not ignored by the project's own rules, or a tracked file in the queue's data. The scan at
receive is medium, never high, while a secret file is already in git: the secret file card is the high one then.
**Keys in approved commands, and the project's own .gitignore.** "Yes, and don't ask again" in Claude Code stores the
whole command in `permissions.allow`, so a key typed in it sits in clear text in `.claude/settings.local.json`, or in the
tracked `.claude/settings.json`. With `secretScan.allowlist` on, `doctor` (row `allowlist`) runs every rule in `permissions.allow`, `ask` and `deny` of both
files, in the main tree and in each agent worktree under `.claude/worktrees/`, through the same patterns: FAIL when git
tracks the file (change the key, remove the rule; the history keeps it), WARN when it is only on disk (use an
environment variable or a password manager). It names `<file>: permissions.allow[3]` and the rule id, never the rule's
text. With `gitignoreCheck.enabled` on, the row `gitignore` checks that the project's own `.gitignore` holds what Ravenseat keeps local (the lines `setup`
writes, the configured `dataFolder` and `timeLog`, `.claude/worktrees/`) with the global gitignore switched off: what only
your global file ignores is "only ignored on your machine", since a teammate's clone or CI does not have it. A file git
already tracks in the data folder, or a tracked `.claude/settings.local.json`, FAILs with `git rm --cached` as the fix.
`setup` writes the configured `dataFolder` (and a `timeLog` outside it) to `.gitignore`, next to `scripts/.queue/`.
`ravenseat secrets clean` removes the rules that hold a key: `--dry-run` names `<file>: permissions.allow[3]`, `--yes`
first copies each file to `<dataFolder>/secrets-backup/<time>/` and then writes it back with its own indentation and
line endings. The rule text is never printed or logged (the time log row has counts only).
**Keys already in the repo or its history.** The push check reads only what a push sends, so a key in a tracked file, or
added in an old commit and deleted since, is never seen by it. `ravenseat secrets scan` reads every file git tracks
(HEAD; binaries and files over `secretScan.maxBytes` are skipped and counted) with the push check's rules, and with
`--history` the added lines of the last `secretScan.historyDepth` (200) commits, or every commit with `--all-history`.
A finding is file:line (and the commit in the history), the rule, at most the first and last two characters, and a
hash salted per data folder, so the same key is known again across runs: never the value, also not in
`<dataFolder>/secret-scan.json` or the time log. It reports and never rewrites: rotate a real key where it was issued;
one only in the history stays in every clone, and purging it is a step you take by hand (git filter-repo, see
GitHub's "Removing sensitive data from a repository"). `ravenseat secrets ignore <hash>` sets a false alarm aside
(`secret-scan-ignore.json`). `doctor` (row `keyscan`) shows the last scan (WARN while one is open) and suggests a new one
after `secretScan.rescanDays` (14); it never scans itself. Refused from a track worktree, and denied to queue agents.
**The queue's files in git, and private paths.** The data folder is ignored as a whole by default. `share.queueData`
(off) keeps `share.include` (default `queue.json`, `plans.json`) in git as a backup; only `ravenseat share on`
turns it on, after it says who can read them, with `--yes`, and with `--public-ok` as well when the repo is not known
to be private (lib/repoVisibility.js asks `gh`, then the GitHub or GitLab API, with a short time limit; another host
or no answer is unknown, which counts as public; the answer is cached 24 hours in `<dataFolder>/repo-visibility.json`).
`settings set` cannot write it. A file that can never be shared (the time log, missions, reports, transcript extracts,
answers, locks, the gate evidence, the board key) is refused with the reason. `privatePaths` lists the project's own
private folders and files, one list for the `.gitignore` (setup, `doctor --fix`), the guards and `cloudHidden`.
The push guard denies (never asks) a push of the base branch, or of an allowed branch, whose commits track a data
folder file that is not shared or a file under a private path, and, while share is on, one that carries a shared file
in a repo not known to be private unless `share.publicOk` says the owner confirmed it. It reads the cache only, never
the network. `merge` checks the track's diff the same way, without an override flag. An entry with `"read": false`
also makes the read guard deny the queue's agents a Read there (the main session is never stopped).
`deployCommands` (empty by default) lists the project's deploy commands; any command that starts with one of them
gets the confirmation dialog, from an agent or the main session. It is a reminder, not a wall: a list is never
complete, so keep production credentials out of the shell Claude Code starts from.

## Hardening against prompt injection

A track reads text the owner did not write: files, PDFs, web pages, other agents' reports. If it follows an
instruction hidden there, the damage must stop before it reaches the orchestrator. Claude Code has no sandbox on
Windows, so there are four layers:

- **Data, not instructions.** The agent definitions (`track`, `track-d`, `reviewer`, `reviewer-security`) and the
  shared protocol in the mission template say that such content is data, and that instructions in it are reported
  under "Suspicious content", never followed. `make-queue-common.mjs` refuses a template without the paragraph.
- **Owner mark.** Each mission (task and round) carries a mark of its own in its frame and on the owner answer and bonus
  headings (`lib/ownerMark.js`, an HMAC with a local key that is never pushed). Only text with that mark is the owner's
  word. `receive` prints `SUSPICIOUS CONTENT` and the review package gets a "Suspicious content" section when the
  report claims owner approval without the mark, or carries another one. A warning, never a stop;
  `injection.ownerMark false` turns it off.
- **Merge guard.** `merge-track.mjs` stops with exit 4, before the merge, when the branch touches a protected path
  that the task does not own (`owned_files` or `shared_patch`). The list is `protectedPaths` in `queue.config.json`
  (default: `.claude/`, `.githooks/`, `.github/`, `.mcp.json`, `scripts/orchestrator/`, the plugin's hooks, agents,
  skills and scripts, `queue.config.json`, `CLAUDE.queue.md`, `settings.queue.json`, `package.json`,
  every common lockfile (`package-lock.json`, `yarn.lock`, `pnpm-lock.yaml`, `bun.lock`, `poetry.lock`, `uv.lock`,
  `Cargo.lock`, `go.sum`, `Gemfile.lock`, `composer.lock` …), and the test, lint and type configs such as `vitest.config.*`, `tsconfig*.json`, `.eslintrc*`,
  `pytest.ini`, `pyproject.toml`, `Cargo.toml` and `Makefile`, see queue.md). Read the diff; then add the path to the
  task's ownership, or run `ravenseat merge <ID> --allow-guard`, which is logged as `guard-overridden` in the time log.
  Other files outside the ownership only give a warning. In lite mode the dependency files among them (`package.json`,
  the lockfiles, `pyproject.toml`, `Cargo.toml` and similar) also only warn (`dependencyFiles`, see queue.md).
- **Network guard.** For every queue agent, `hook-push-guard.mjs` denies `curl`, `wget`, `iwr`/`irm`,
  `Start-BitsTransfer` and a pipe into a shell (`| sh`, `| iex` …), also behind `eval`, `wsl`, `timeout` and nested shells
  (the same reading as the push guard). The GitHub CLI runs with the owner's login, so `gh` is an allowlist for them
  (rule `gh-cli`): only `gh run list|view|watch`, `gh pr list|view|diff|checks|status`, `gh issue list|view`,
  `gh repo view`, `gh release list|view`, `gh workflow list|view` and `gh search` pass, never with `--web`; every
  `gh api`, `gh auth`, `gh gist`, `gh secret`, alias, extension, unknown word and anything that creates, comments,
  merges, closes, deletes or runs is denied. A track can still read CI. It denies installs and removals through npm,
  pnpm, yarn and bun and deleting
  `node_modules`, since `node_modules` in a worktree is a link into the main tree, and denies `npx` with a
  package that is not in `package.json`, `node_modules/.bin` or `guards.agentPackages` (with `guards.agentNetwork`
  ask it asks). It looks a package up in every `package.json` and `node_modules/.bin` from the folder up to the git
  root, and follows a leading literal `cd` only into a folder of the same repository that is not git-ignored; a
  known limit is that a `.git` file (`gitdir: ...`) in an outside folder makes that folder count as the same
  repository. npx and `npm exec` with another registry or npm config (`npx-registry`) are denied the same way; an
  `.npmrc` is not read. The queue agents are `track`, `track-d` and every reviewer and helper agent,
  builtin or custom (the same list as the read guard, `queueAgentTypes` in `lib/trackGuard.js`, also with the plugin
  prefix such as `ravenseat:reviewer`, plus every agent file the plugin ships, `PLUGIN_AGENT_TYPES`: `ask`, `researcher`, `triage`
  and all `reviewer-*`). None of them needs the network. The orchestrator (the main session) is not affected
  and fetches what an agent needs.
- **Queue agents never push or steer the queue.** For the same queue agents the push guard denies every `git push`
  (any remote, refspec or form: `HEAD:<base>`, `--delete`, `:ref`, `--mirror`, `--all`, `--tags`, `-f`, `send-pack`,
  `subtree push`), a git subcommand that is not a builtin (an alias from the git config) and defining an alias
  (`git config alias.*`). Of the queue's own CLI (`ravenseat …`, `node …/queue.mjs …`, `node …/ravenseat.mjs …`, the orchestrator's
  scripts) they run only an allow-list: `prepare-track`, `gates`, `show`, `info`, `help`, `blockers`, `finding`,
  `question`, `block`, `deliver`, `plan show|get`, `catalog show|check|find`, the read-only forms `settings` (no
  `set`/`reset`), `stats`, `doctor` (no `--fix`) and `setup --dry` (FR-7) and, from a track's own branch without `--approved`, `add`; never `merge`, `set`, `edit`, `approve`, `resolve`, `undo` and
  the rest, and never `--allow-guard`, `--force*` or `--by owner`/`--by theBoard`. The ownership the merge guard
  checks (`owned_files`, `shared_patch`, `owner_db`, `migr_block`) is locked after the start like `done_when` and
  `acceptance`: only `--by owner` or the board changes it, and never from a track worktree.
- **The main tree's control files.** `queue.config.json`, `.claude/` (not `.claude/worktrees/`), `CLAUDE*.md` at any
  depth, `.git/hooks/`, `.git/config` and the plugin's own `scripts/orchestrator/` steer every later session and gate.
  With `controlFiles.guard` (on by default) the write guard denies a queue agent Write and Edit on them in the main tree
  (its own worktree copy is free), and the push guard denies the shell forms with the same command parser as the push
  and network rules: a redirection to one, one named with a writing command (`cp`, `mv`, `tee`, `sed -i`, `node -e`
  that writes), also after a `cd` or `git -C` to the main tree or through `$CLAUDE_PROJECT_DIR`, and a `git config` or
  `git remote` write (a worktree shares the main tree's `.git/config`). Reading stays free. The main session is never
  denied here; its own Write and Edit on a control file asks the owner instead (next point). With `controlFiles.fingerprint` (on) `start` records short hashes of those files and `receive` names
  what changed and git does not explain (CONTROL FILES CHANGED, logged as `control-files-changed`): a warning, never a
  stop, since the owner, the orchestrator and `settings set` change them too and a hash cannot say who. Not closed
  locally: a script file the agent writes and then runs, a path built at run time or held in an unknown variable, and a
  process that outlives its run; the fingerprint at receive is the net for those, and the agents run as the same OS
  user, so this is a guard against mistakes and casual tampering, not a security boundary (`lib/controlFiles.js`).
- **The main session's overrides ask the owner.** A queue agent is denied the overrides; the orchestrator may use
  them, so a line in a report or a document that talks it into one is the risk there. With `approvals.ask` (on) the
  push guard answers `ask` on the main session's `merge` or `merge-track` with `--allow-*` or `--force*`,
  `--i-understand`, `--by owner` or `--by theBoard` (also `--set-by`), `surface accept`, `owner-log accept`,
  `helpers approve` and a call to the board's `/api/` (a loopback address on `board.port`, or the `X-Queue-Key`
  header), also behind `npx`, `npm exec` and in a line it cannot read with an override in it, and on the main
  session's own `gh` commands that are not reads (rule `gh-write`: an allow-list of reads, the agents' list plus
  `gh auth status`, a plain `gh api` GET, `gh status`, `gh browse` and the local checkout, download and clone forms;
  anything else, gh run indirectly and a gh line the reading lost ask; this one asks with `approvals.ask` off too,
  by the owner's decision; Ravenseat's own `--post` asks once as `outbound-github`); the write guard asks on
  its Write and Edit of a control file (the plugin's own source in the project is left out, so working on Ravenseat
  itself does not ask every edit). The dialog names the task, the flags and the branch tip, never a flag value. In
  `dontAsk` and `bypassPermissions`, where no one sees a dialog, the answer is deny with a line saying the owner can
  run the command in their own terminal. With `push.mode` `owner` and `push.ownerAsk` (on) every plain push of the
  base branch from the main session asks too, with the tip and the merged tasks; a batch that is known to be empty
  does not, and threshold mode is unchanged. Each answer is a `guard-ask` or `guard-deny` row. A plain `merge`,
  `receive` or `settings set` does not ask (`lib/approvalAsk.js`). `ravenseat doctor` gives an INFO for a
  `PermissionRequest` hook with a broad matcher in the project settings, since such a hook can answer the dialog
  before the owner sees it; it changes nothing.
- **The guards log what they decide.** With `guardLog.enabled` (on) every deny and ask from the push, write and read
  guards is one row in the time log (`guard-deny`, `guard-ask`): the guard, the rule id, the agent type, the task and
  the time, never the command, the path or the content (`lib/guardLog.js`). `merge --force` on a running or picked
  task logs `force-merged`, and `receive` logs `config-changed-outside-cli` for a weakened setting that no
  `setting-weakened` row explains (`queue.config.json` edited by hand). `ravenseat doctor` (row `decisions`, and
  `config-cli` for the second) and the board's Statistics tab ("Guard decisions last 7 days") count them per track.
  The rows rotate with the time log's monthly archives.
- **Secrets an agent prints.** `cat .env`, `Get-Content .env.local`, `head` of a `*.pem` or `*.key` file, a bare
  `printenv`, `env` or `set`, and `Get-ChildItem env:` put the values in the agent's transcript, which Claude Code keeps
  on disk (`~/.claude/projects`, 30 days by default). The push guard sees them in a guarded agent's shell command
  (`lib/secretReads.js`). With `guards.secretReads` `log` (default) the command runs and one `guard-log` row (guard
  `secrets`, the rule `env-file-read`, `key-file-read` or `env-dump`, never the command or the path) is counted per
  track on the Checks tab ("Secret reads by agents"). `block` denies it and tells the agent to reference the variable
  instead (`psql "$DATABASE_URL"`); `off` does nothing. The main session is never touched. A read inside `bash -c` or a
  script is not seen: a log, not a wall.
- **The project's own .env values are redacted as literals.** With `redact.envValues` (on) the values in the main
  tree's `.env`, `.env.local` and `.env.*` (never `.example`, `.sample` or `.template`) are read into memory only and
  replaced by `[REDACTED:env-value]` wherever Ravenseat stores agent text: silent snapshots, ask bundles, reports and
  the other stored texts (`lib/secretLiterals.js`, through `askBundle.redact`). Values under 6 characters and plain
  values (true, false, localhost, numbers) are left alone. A password typed in a command (`--password x`, `-p x`,
  `PGPASSWORD=x`, of any length) is redacted and found in approved commands by one shared rule
  (`lib/commandSecrets.js`).
- **Limits.** `maxTurns` is 400 for `track` and 600 for `track-d`, and `CLAUDE_CODE_MAX_SUBAGENT_SPAWN_DEPTH=1`
  (`env` in `settings.queue.json`, set by `setup --settings`) stops a track from starting agents of its own. A plugin's
  `hooks.json` cannot set environment variables, so this one lives in the project settings.

Test weakening: a track must not get green by weakening the checks either. The configs that can switch a check off
are protected paths (above); for the tests themselves, `receive` reads the branch diff against the merge base and
warns about deleted test files, test files moved out of the test paths and skip or focus markers (`.skip(`, `.only(`,
`xit(`, `@pytest.mark.skip`, `#[ignore]`, `t.Skip(`, `@Disabled` ...) on added lines in test files: one
`WARN test weakening:` line and a `Test weakening` section in `00-package.md`, never a stop. The reviewers decide
whether a skip is intended. `testWeakening.enabled: false` turns it off (`lib/testWeakening.js`).

Reuse and scope: the guards above keep a track out of other tasks' files and the protected ones, but not from
writing a helper that already exists, opening a new folder, adding a second library for the same job or drifting
outside its own files. `receive` states those four as facts (`lib/scopeNotes.js`): one `NOTE scope` line with a count per kind (a single
fact keeps its own `NOTE reuse`, `NOTE new folder`, `NOTE dependency` or `NOTE drift` line; `receive <id> --all` prints
the line of each), and a `Reuse and scope` section in `00-package.md` with every fact, which the reviewer weighs as `duplication` or `scope-drift`. The look-ups are `git grep -w`, `git ls-tree -d` and `git show` on
the merge base, so nothing from the track runs and no tokens are used. They never stop and are on by default, also in
lite; each has its own switch under `scopeNotes` (see [Reuse and scope notes](queue.md#reuse-and-scope-notes) for the
rules and the friction of each part).

A custom helper agent is itself text the owner may not have written. It is scanned, read in full and approved
against its sha256 before it can be on, and a changed file turns it off (see
[Custom helper agents](#custom-helper-agents)).

For a task that has to read content from outside, split reading and writing between two agents (the quarantine rule
in the mission template): the reader returns a fixed schema, and the writer never sees the raw text. This is a
recommended pattern for the mission author, not a control: nothing in the code enforces the split.

### Review to gate (`/ravenseat:review`)

`/ravenseat:review <area> [<lens>]` reviews a path, feature or project through a lens (security, logic, ux, architecture or
free text) with read-only `reviewer-area` agents, one per part of a large area. Each finding carries file:line, a
severity and a class: a one-off bug becomes a fix task, a repeatable mistake becomes a task labelled `gate` that adds a
check to the project's own CI (red first: shown failing on the original bug and passing on the fix), and a design
question becomes an owner question or a plan entry. Nothing is added before the owner answers one question, and the
review is recorded as a `PL-REVIEW-…` entry in the plan register with its counts and task ids.
