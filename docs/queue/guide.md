# Guide

Install options, lite mode in detail, the first run in full mode, daily use, how the loop works, cloud sessions, the
board's detail panel and settings, the full safety baseline, guarantees and limits, and what is not included. The
[README](https://github.com/vegardjorg/ravenseat/blob/main/README.md) has the short version and links here. What full mode adds and why: [full mode](full-mode.md).

## What it solves

One chat can carry a feature. A project of weeks needs more, and without help you become the memory, the merge order
and the one who checks whether "done" is true. Each row names a pain, what happens without Ravenseat, what it does
instead, and the part that does it.

| The pain | Without Ravenseat | With Ravenseat | Feature |
|---|---|---|---|
| The long chat is the memory | It grows toward 1M tokens, every turn pays for all of it, and a compaction keeps a summary, not the plan | Each task gets a **fresh agent** and a short mission; the main chat compacts at 300k and reloads the queue from files (about 6 turns back to work, against 17 from a handover note) | [Missions](mission-template.md), [compaction](costs.md) |
| The plan lives in a chat that ends | Close it, crash, or start a second chat, and the plan is gone or split in two | The queue, each task, the plan register and accepted design choices are **plain files** in your repo | `queue.json`, [plan register](plan-register.md), [catalog](catalog.md) |
| Two chats, one checkout | They edit the same files and undo each other | Each task has its **own worktree and branch**; merges go one at a time | [Worktrees and merge order](orchestration.md) |
| "Tests passed," says the agent | You take its word, or check every run yourself | Ravenseat **runs your checks itself** on the exact commit, and only that record opens a merge | [Gates](queue.md), [guarantees](#guarantees-and-limits) |
| Rules in `CLAUDE.md` hold most of the time | Now and then an agent pushes, edits its own config or skips a test | The rules that matter are **enforced by code**: agents cannot push, write control files or mark their own work tested | [Guards](#safety-baseline-in-full), [red team tests](redteam.md) |
| You are asked about everything, or about nothing | Small things interrupt you, big things are decided silently | Only what **needs a person** reaches you, with a recommendation and the work it blocks; each delivery lists what the agent assumed | [Decisions](board.md#a-tour) |
| A red run is your evening | You debug each failure by hand | A **fresh agent** gets the findings and fixes it; still blocked, it becomes one decision while other tasks go on | [Fix rounds](orchestration.md) |
| Last month's decision is forgotten | An agent brings back the library you rejected | Accepted choices go into every mission, and a proposal that matches something you **chose not to build** gets a note | [Catalog, Not building](catalog.md#not-building) |
| The bill comes later | You learn the cost at the end of the week | `ravenseat cost` shows it per task, and a **daily budget** stops new tasks | [Costs](costs.md), `limits.dailyBudget` |

## Install

As a Claude Code plugin (recommended), in the project that uses it (project scope, the recommended default; see
[Which scope?](#which-scope)). The easiest way: open Claude Code in the project, paste this and let it run the commands
(it asks first): *"Install the Ravenseat plugin for this project: in this project's folder, run
`claude plugin marketplace add vegardjorg/ravenseat --scope project` and then
`claude plugin install ravenseat@ravenseat --scope project`, then `claude plugin marketplace update ravenseat` and
`claude plugin update ravenseat@ravenseat --scope project`."* Or open a terminal yourself (Windows: Windows key, type
`PowerShell`, Enter; Mac: Cmd+Space, type `Terminal`, Enter), go to the project's folder (`cd <your project folder>`)
and run these commands, one at a time:

```
claude plugin marketplace add vegardjorg/ravenseat --scope project
```

```
claude plugin install ravenseat@ravenseat --scope project
```

Then these two, which fetch the newest marketplace copy and bring the plugin up to date:

```
claude plugin marketplace update ravenseat
```

```
claude plugin update ravenseat@ravenseat --scope project
```

Had Ravenseat installed before? `install` says it is already installed and keeps the old version, and `marketplace add`
does not refresh the copy it already has. Run the two update commands.

`marketplace add` adds this repository as a place to get plugins from; `install` installs Ravenseat. It then works in the
terminal and in the Claude desktop app. `claude plugin list` shows it. After install or update, restart Claude Code in
a terminal; in the desktop app, start a new session (or restart the app), since a running session keeps the old skills
and agents. Inside Claude Code in a terminal, `/plugin marketplace add vegardjorg/ravenseat` and
`/plugin install ravenseat@ravenseat` do the same (pick "Install for all collaborators on this repository (project
scope)"); in the desktop app `/plugin` only opens the plugin settings page, so use the terminal there.

### Which scope?

Claude Code installs a plugin at one of three scopes. Your queue is per project whichever you pick
(`queue.config.json` and the data folder live in the project), so the scope decides which Ravenseat version loads
where, not which queue you get.

| Scope | Who gets it | Written to | Committed |
|---|---|---|---|
| `project` (recommended) | everyone who works in this repository | `.claude/settings.json` | yes |
| `local` | only you, only in this repository | `.claude/settings.local.json` | no (git-ignored) |
| `user` | only you, in every project | `~/.claude/settings.json` | no |

- **Project** is the default here: each project keeps its own version and updates when it is ready, and a project
  without a queue pays nothing (no skill list in context, no hooks starting). `claude plugin marketplace add
  vegardjorg/ravenseat --scope project` writes the marketplace under `extraKnownMarketplaces` in `.claude/settings.json`
  and `install --scope project` turns the plugin on there, so a teammate who clones the repository is offered both.
- **Local** suits a shared repository where your teammates do not use Ravenseat: project scope would commit the choice
  for everyone. Use `--scope local` on both commands.
- **User** is for someone who wants it everywhere: leave out `--scope` (user is Claude Code's default).

**From a global install to project only.** Uninstall the user-scope copy first, then install per project:

```
claude plugin uninstall ravenseat@ravenseat --scope user
```

Then, in each project that uses it, the two `--scope project` commands above. Your queue data stays.

**Keep the global copy, but turn it off in one project** (without uninstalling it): add this to that project's
`.claude/settings.local.json`, then run `/reload-plugins` (or start a new session):

```
"enabledPlugins": { "ravenseat@ravenseat": false }
```

**A pinned copy kept inside the project** (its own version, read straight from a folder in the project):
`ravenseat pin-local` copies the running plugin to `.ravenseat/plugin/` without Ravenseat's own tests and fixtures,
writes a marketplace named `ravenseat-<folder>` (the name `ravenseat` is taken by your own marketplace), and prints the
`claude plugin marketplace add ./.ravenseat --scope local` and `claude plugin install ravenseat@ravenseat-<folder>
--scope local` commands to run. Both copies are named `ravenseat`, so turn a global copy off in that project with the
`enabledPlugins` line above. `--yes` adds `/.ravenseat/` to `.git/info/exclude` (without it, the command prints the line;
`.gitignore` is the alternative for everyone who clones). `--dir <folder>` picks another folder. To update it, run
`pin-local --refresh` from the newer Ravenseat (the update banner gives the exact command); a refresh replaces
`.ravenseat/plugin/` as a whole, so keep your own edits outside that folder.

`ravenseat doctor` lists every install, says which are on in this folder, and warns when a user-scope install and a
project- or local-scope one are both on here, with the line that removes or turns off one.

Installed the old `cq` plugin? Swap it in a terminal (add `--scope project` to the first and last if you installed it for one
project; your queue data stays). Then open Claude Code in the project, ask it to run `ravenseat setup --overwrite --settings`
(the command is only on the PATH inside Claude Code), and commit:

```
claude plugin uninstall cq@ravenseat
claude plugin marketplace update ravenseat
claude plugin install ravenseat@ravenseat
```

Then open your own project and type `/ravenseat:setup` yourself; Claude cannot start the setup skill for you. It:
- creates `queue.config.json`, `docs/queue/` and `CLAUDE.queue.md`, and adds the queue's data, the agents' worktrees, your personal settings and `.env` files to `.gitignore`;
- keeps the queue's data in `scripts/.queue/`, the `dataFolder` setting ([project and git settings](queue.md#project-and-git));
- asks before it changes `CLAUDE.md` or `.claude/settings.json`;
- fills in your checks (type check, lint, tests) and your project's areas with you;
- creates the empty queue and runs a short smoke test;
- offers to turn your existing notes, TODOs and issues into plan entries and tasks.

The plugin's hooks do nothing in projects without a `queue.config.json`, so it is safe to keep installed.

`CLAUDE.queue.md` loads in every session. Its "Orchestrator rules" end with the writing-style lines that
`communication.mode` picks: `coworker` (the default: answer first, short, plain words, plus a calm coworker's voice
used sparingly), `engineer` (the same rules, all technical) or `default` (no style lines, 0 tokens). `ravenseat settings
set communication.mode <value>` rewrites your copy at once and keeps your own edits in it
([board and advice settings](queue.md#board-and-advice)).

Update with the two update commands above (or `/plugin update` in Claude Code in a terminal), then run `ravenseat setup --settings` in the project: it refreshes the settings and names the
project files older than the plugin, such as the mission template your agents get (**After a plugin update** under
[how it works](#how-it-works) says how to replace them). The board shows a banner when a new version is out, with the steps, and
`ravenseat show` and `ravenseat doctor` say it in one line for those who do not use the board (`ravenseat update dismiss`
hides a version; turn the check off with `"updates": { "check": false }`, see [board](board.md#update-banner)). To try it without installing:
`claude --plugin-dir <path-to-this-repo>/plugin`. Keep that copy outside your project if you can; if it sits inside
the project folder, add that folder (for example `.ravenseat/`) to the excludes of your own vitest, jest, eslint and tsc
(a wide `include`), or they pick up Ravenseat's own tests and can hang.

Without the plugin system you can copy everything into the project instead ("vendored" install): open Claude Code in
your project and say *Install Ravenseat from `<path-to-this-repo>`; follow its INSTALL.md*. See
[INSTALL.md](https://github.com/vegardjorg/ravenseat/blob/main/INSTALL.md).

Requirements: Node.js 20 or newer, git and Claude Code. No npm packages are needed at run time. The project must be a
git repository with at least one commit (the agents work in git worktrees). For a new folder, run
`git init` and then `git commit --allow-empty -m "Initial commit"` in it first.

### In git or local?

Setup asks nothing about this: it writes the files, and you decide what to commit. The agents work in git worktrees,
so a git-ignored file is not in a worktree; the table says what then happens.

| File or folder | Must be in git | May be local | What happens if it is local |
|---|---|---|---|
| `queue.config.json` | no | yes | Every command and hook in a worktree reads the main tree's copy. A copy a track commits is stopped by the merge guard (a protected path). |
| data folder (`dataFolder`, default `scripts/.queue`) | no | yes (the default) | Found from any worktree. Moving it, for example to `.ravenseat/data`, works end to end. |
| time log (`timeLog`) | no | yes | Unset, it follows `dataFolder` (`<dataFolder>/times.jsonl`). A `timeLog` you set stays where it points; doctor warns when it is still at the old default after `dataFolder` moved. |
| `CLAUDE.queue.md` | no | yes | Not in a worktree, so the mission names its main-tree path first in the list the agent reads first. The compaction hook reads the main tree's copy. |
| the `@CLAUDE.queue.md` line | in a tracked `CLAUDE.md` | `--claude-md local` writes it to `CLAUDE.local.md` | `CLAUDE.local.md` is usually ignored too, so a worktree has neither the line nor the file; the mission's entry above covers it. |
| `docs/queue/mission-template.md` and the copied docs | no | yes | The mission is built from the main tree's copy; the track gets the text, not the file. |
| `docs/queue/failure-classes.json`, `docs/queue/failure-rules.json` | no | yes | Read from the main tree, also from a worktree. |
| `docs/queue/catalog/` | no | yes | `catalog show`, `check`, `find` and the zones read the main tree's catalog, also from a worktree. A track cannot change it anyway (a protected path). |
| `docs/queue/checks/`, `docs/queue/review-packs/` | no | yes | Read from the main tree. |
| guard registry `.ravenseat/guards.json` | yes | no | It is read from the tree, so a track sees only a committed registry. `pin-local` no longer hides it (it excludes only its own copy). |
| `.claude/settings.json` (the recommended settings) | recommended | `--settings local` writes `settings.local.json` | Setup puts the status line in `settings.local.json` with an absolute plugin path. A session started inside a worktree does not see a local file. |
| `.gitignore` | yes | no | It is what makes the rest local. |
| pinned plugin `.ravenseat/plugin/` | no | yes (`pin-local` excludes it) | Not in a worktree; the pinned CLI and its hooks work from a worktree when called by the main-tree path. |

### One root folder (opt-in)

`ravenseat setup --root .ravenseat` keeps Ravenseat's files in one folder instead of the project root:

```
.ravenseat/queue.config.json   the config
.ravenseat/CLAUDE.queue.md     the rules (CLAUDE.md gets @.ravenseat/CLAUDE.queue.md)
.ravenseat/queue/              the copied docs and the mission template (docs/queue/ in the root layout)
.ravenseat/data/               the data folder (dataFolder; setup adds it to .gitignore)
.ravenseat/guards.json         the guard registry
.ravenseat/plugin/             a pinned copy (pin-local)
```

It is only for a project without a `queue.config.json` yet; nothing changes for an existing project. Every command,
hook and the board look for `queue.config.json` at the root first and then in `.ravenseat/`; when both exist, the root
one wins and `ravenseat doctor` warns and names it. A later `ravenseat setup` keeps the layout it finds. Setup never
moves files: to move an existing project, move the files by hand and remove the root `queue.config.json`.

To keep everything local, git-ignore the folder's contents but keep the guard registry in git
(`/.ravenseat/*` and then `!/.ravenseat/guards.json` in `.gitignore`), and keep in mind:
- `.gitignore` itself stays in git;
- the `@.ravenseat/CLAUDE.queue.md` line in a tracked `CLAUDE.md` points at nothing in a fresh clone; `--claude-md local`
  writes it to `CLAUDE.local.md` instead;
- the settings: `--settings local` (a session started inside a worktree does not see them);
- the rows of the table above hold as they are: the mission names the rules file, and the catalog, the failure classes
  and the rules are read from the main tree.

## Lite mode in more detail

- **Init:** `ravenseat init --lite` (a fresh `ravenseat init` is lite too) writes `"mode": "lite"` to `queue.config.json` and an
  empty queue in `scripts/.queue/`. In a git repo it adds that folder and `.claude/worktrees/` to `.gitignore` unless git already ignores them, and when the
  config names no base branch and `main` does not exist, it writes the current branch as `baseBranch`.
- **Where the history lives:** `scripts/.queue/` holds the queue (`queue.json`) and the time log (`times.jsonl`). The time
  log starts a new file each month and keeps the old ones next to it (`times-2026-10.jsonl`), and done tasks older than
  30 days move to `queue-archive.json`, where `ravenseat info <id>`, the plans and the statistics still find them. Both
  only keep the files small; `history` in `queue.config.json` changes them (see the History and storage table in
  `queue.md`).
- **A mission:** add one when the title is not enough:
  `ravenseat add "Fix the login bug" --mission "Users with a + in the email cannot log in; add a test"`.
- **Priority:** `--priority 1-10` moves a task up (5 is normal); otherwise tasks run in the order you added them.
- **Questions:** `ravenseat question` lists them and `ravenseat resolve <id> --answer "..."` answers one. A question can come with
  2-4 answer options (`ravenseat question <id> --text "..." --choice "Yes" --choice "No"`): pick one with
  `ravenseat resolve <id> --choice 1`, or with one click on the board.
- **What else is on:** the plan register (`features.plans` is on by default; `"features": { "plans": false }` in
  `queue.config.json` hides the Plans room) and one helper: `reviewer-light` gives class K tasks a short review when the
  project has no CI config or no gates, or until a delivery's quick gate has run real tests green (`ravenseat helpers off reviewer-light` turns it off). Lite tasks get class K, which
  has no fixed reviewers, and the intake triage stays off unless you switch it on.
- **Under the hood** `/ravenseat:queue` runs `ravenseat fill` (start one agent per task in its own worktree), `ravenseat receive` (take in
  what it delivered) and `ravenseat merge`.

## First run in full mode

1. **Install** (above).
2. **Set up the project:** open your project and run `/ravenseat:setup` (it asks first), or do it by hand with
   `ravenseat setup --settings` and `ravenseat init --full` (the config, the docs, the recommended settings and the empty queue). Commit
   what they wrote: a task that owns an uncommitted file is held back.
3. **Add a task:** say "add to the queue: <what you want done>", or write a JSON file and run `ravenseat add --file task.json`.
4. **Start the queue:** `/ravenseat:queue`. It shows the state and asks before it starts any agent.
5. **Open the board:** `/ravenseat:board` opens the local board in your browser. Answer questions in Decisions ("Waiting on you" at the top opens it); an empty queue
   shows the same three steps.

Cloud sessions and follow-up entries are off by default, and so are the Legal, Launch and Documents surfaces in
Plans. Turn them on with `features` in `queue.config.json` (see [configuration](queue.md#configuration)).

## Daily use

You do not need the commands. Talk to Claude Code as usual: "add this to the queue", "what's next", "start the
queue", "show the board". The skills pick that up, in any language, and when you have planned a task together,
Claude offers to queue it. The slash commands below are the explicit way to do the same.

1. **Add work.** Say "add it to the queue" (or `/ravenseat:add-to-queue` followed by what you want done), or `/ravenseat:plans`
   to work on a plan. Tasks you add can start at once; tasks that agents propose wait for your approval.
2. **Start the loop.** Open a chat and run `/ravenseat:queue`. It reports the state and asks before it starts. Then it fills
   the free slots with track agents, reviews and merges what they deliver, and starts the next tasks, until the queue
   is empty, the daily budget is used, or everything left waits on you.
3. **Make the decisions.** Run `/ravenseat:decide` (or say "what is waiting on me?") to answer them in the chat, one at a
   time. Or run `/ravenseat:board` for the board and use the Decisions tab; the orchestrator picks the answers up either way.
4. **Push when you are ready.** Merges stay local. Nothing is pushed until you say "push", and then in one batch.
   `ravenseat push-check` counts the merged tasks since the last push and says READY, NOT YET, BLOCKED or LARGE; with
   `push.mode: "threshold"` the orchestrator pushes by itself when the batch is ready (see
   [Batch push](orchestration.md#batch-push-the-push-threshold)).

Other skills: `/ravenseat:pick` to take one task and do it yourself in the current chat, `/ravenseat:parallel-wave` for the full
orchestration rules, and `/ravenseat:start` to open a session cheaply before you paste a task (it only answers "ready";
`ravenseat show` gives the queue state).

## How it works

```
 you ──> orchestrator chat (/ravenseat:queue) ──> ravenseat fill ──> track agents in worktrees (queue/<ID> branches)
                 ^                                            │
                 │                                   RESULT line + track-result.md
                 │                                            v
          questions for you <── review (reviewer agents) <── ravenseat receive
                 │
                 └──> ravenseat merge ──> base branch ──> batch push when you say "push"
```

1. Each task gets a mission file: the shared rules from `docs/queue/mission-template.md`, filtered for its class,
   plus the task's own description.
2. The track works in its own worktree and branch, runs the checks (`gates` in `queue.config.json`), and ends with
   one machine-readable `RESULT` line. A fail-fast precheck (`ravenseat gates --precheck`: syntax, type check, lint and the
   related tests, only on the changed files, stopping at the first red one) runs before the full gate, so a red
   error shows up in minutes. When the full gate is red, it reruns only the failing test files once on the same commit:
   green then counts (marked flaky, with the files named), and a test that stays red is named with the command that
   runs only it, so a few red tests never cost a second run of the whole suite.
3. The orchestrator builds a review package, runs the reviewer agents the class needs (plus the security reviewer when
   a [review signal](orchestration.md#review-signals) hits on what the diff adds), and starts a fresh agent for
   any fix round. A task can name a done command (`done_when`, e.g. `npm test -- src/x.test.ts`): `ravenseat receive` runs
   it in the track's worktree first, and a red one gives a fix round instead of a review. After `maxFixRounds` (default
   3) fix rounds, or sooner when a fix round commits nothing or fails exactly as before, the task becomes a question
   for you instead of another round.
4. When the review is clean, it merges the branch, runs the quick checks and fills the free slot. The base gate
   records whether the base branch itself is green after each merge: two tracks that are green alone can break it
   together, and then `ravenseat merge` refuses other tracks and adds a high-priority fix task until it is green again.

Hooks support the loop: they warn the orchestrator and the tracks when their context gets large, block force pushes,
pushes of branches other than the base branch and migration pushes to the wrong environment, put the queue state
back into the chat after compaction, and log the time and tokens of every subagent. The hooks run in exec form (node
is spawned directly, no shell), which matters on Windows, where a shell-form hook starts Git Bash on every tool call.

**Context limit in every chat.** In a project with the queue, the model in every chat gets a short silent hint at 250k tokens of context
(you see nothing; Claude Code compacts by itself).
With `"contextGuard": { "blockOtherChats": true }` in `queue.config.json` (off by default), the message is also
stopped at 400k so a long chat does not keep paying for its whole history; compact the chat (`/compact`), or start
the message with `continue:` to send it anyway. The limits can be changed with environment
variables ([orchestration](orchestration.md)).

**After a plugin update.** Run `ravenseat setup --settings` (it refreshes the status line path) and `ravenseat doctor`. If you keep
the settings in `.claude/settings.local.json` (an earlier `--settings local`, or the values already there), `--settings` writes
there too and says so; the committed `.claude/settings.json` is not touched. The docs and
the mission template in `docs/queue/` are your project's own copies, so an update leaves them as they are. `ravenseat setup
--settings` (and `setup --record`) brings a copy you never edited up to the plugin's text and says so per file; an edited
one is kept, and doctor and setup name it. Doctor also warns when the imported `CLAUDE.queue.md` has no "Orchestrator
rules" section. `ravenseat setup --update` merges the edited ones three
ways: a copy you never edited takes the plugin's text, your own edits stay, and edits on both sides in different places are
merged. An edit of yours and the plugin's in the same place is a conflict: the copy stays as it is, and the merge with markers
is saved in `scripts/.queue/setup-merge/` for you. `--update --dry` shows it first. A copy from before setup recorded what it
wrote is left alone; `ravenseat setup --overwrite` replaces it (your edits in it are lost, `queue.config.json` is kept).
Commit the result.

**Cleaning up.** `ravenseat merge` removes the worktree and the branch of what it merges. For the rest, `ravenseat doctor` lists what is
left: `ravenseat cleanup-worktree --all` lists the worktrees of merged work, and `--execute` removes them. `ravenseat set <id> cancelled`
deletes nothing and says what is left; `ravenseat cleanup-worktree <branch> --abandon --execute` removes that worktree and keeps
the branch, and `git branch -D <branch>` drops the commits too. Claude Code's auto mode can refuse these when an agent
runs them, since they delete things; run them yourself in that case.

**Status line and handover.** `ravenseat setup --settings` adds a status line with context, cost, quota and running
tracks (run it again after a plugin update). The orchestrator keeps a handover note; after compaction it reads only
the "Now" part, and a new orchestrator chat can adopt tracks that are still running (`ravenseat deliveries`, `ravenseat resume`).

**Follow-ups and QA evidence.** `ravenseat follow add` tracks something over a period (board page `/follow`; off by
default, turn it on with `"features": { "follow": true }`), and tracks write an `EVIDENCE` line that `ravenseat qa auto --run`
uses to close QA entries that are green.

**Local time.** The night pause, the daily budget and the statistics per day use the machine's time zone. Set the
`TZ` environment variable to use another.

## Cloud sessions

Tracks can also run in Claude Code's cloud sessions on claude.ai instead of on your machine, on a normal subscription
(Pro, Max, Ultra or Team; Enterprise with premium seats). A session counts against your plan's usage limits like the rest
of your use, and there is no separate charge for the machine it runs on. Cloud is off by default: `ravenseat cloud on`
turns it on, tab included, and `ravenseat cloud setup` lists what it needs, what is in place and the next step. `cloud off`
hides all of it again and keeps your settings. Tasks still out there keep running, and the pulse names them until you have
collected or cancelled them.

`ravenseat cloud settings` shows what can be set: sessions at once, the offer when you leave, what happens when a session has
finished, whether the branch is removed after the merge, and tasks per session. Change one with `ravenseat cloud set <setting>
<value>`, or in the board's gear, under **Cloud**. There is no upper limit on the numbers: sessions cost your plan, so that is
your call.

What it needs: a GitHub remote with your base branch pushed, a claude.ai login, and the
[Claude GitHub App](https://github.com/apps/claude) on the repo. The app matters: without it `claude --cloud` uploads a
copy of your local repo instead of cloning it, and on Windows that copy includes uncommitted changes in tracked files, so
any secret sitting in one goes too. Ravenseat cannot see from here whether the app is installed.

A session is told never to push to your base branch, but nothing on GitHub's side stops it unless you add a rule. If the
repo matters, protect that branch on GitHub (Settings > Rules > Rulesets, or Branches).

- **What can go to the cloud:** ordinary code tasks (K and U) without migrations or database changes. The queue
  decides which tasks fit, and the board's **Cloud** tab lists them, grouped into bundles of up to 4 tasks per session.
- **Start:** run `node "<plugin folder>/scripts/orchestrator/ravenseat.mjs" cloud-start <id> [<id> …]` in your own
  terminal from the project folder (ask Claude for the full path), or copy the command from the Cloud tab. It opens
  `claude --cloud`, because that needs a real terminal. Once the session is going you can close it.
- **Start without a terminal (optional):** a scheduled task with an API trigger is the documented way to start a session
  without a terminal. You create it on claude.ai, set `"cloud": { "start": "routine", "fireUrl": "<its URL>" }` and put the
  token in the environment variable `RAVENSEAT_CLOUD_TOKEN`; `ravenseat cloud setup` has the steps. Then
  `ravenseat cloud send <id>` starts a session. It only runs when someone runs it, nothing sends tasks on its own, and it
  never retries: every accepted call makes a new session on your plan. The endpoint is marked experimental.
- **Several at once, when you are leaving:** `ravenseat cloud-go 3` starts three sessions on the highest priority tasks that
  fit, and `--dry-run` shows which first. Related tasks share a session, one after another; `--single` gives each task its
  own, so they run side by side. It says first if your base branch is not pushed. Run it in a terminal and stay until it says
  the sessions have started: the first time in a folder, claude asks whether you trust it, and nothing runs until you answer.
  Then close the machine. Tell the
  orchestrator you are logging off and it offers this once; `"cloud": { "offerOnLeave": false }` in `queue.config.json`
  turns the offer off, and the command still works.
- **Limits:** at most `cloud.maxSessions` sessions at once (default 3; a bundle counts as one). Nothing documents a hard
  limit, but parallel sessions use your plan faster. During a [usage limit pause](queue.md) no cloud session starts either
  (exit 12; `--force` overrides), since the limit is the same one.
- **Knowing it has finished:** the last commit a session pushes says `CLOUD-DONE <id>` or `CLOUD-STOP <id> <reason>`.
  `ravenseat cloud check` reads that from the branch, in one read of the remote, and the pulse does it at most every 5
  minutes. There is no way to ask the CLI for a list of cloud sessions, and a session that waits for an answer shows up as
  "no finish marker yet": look at it on [claude.ai/code](https://claude.ai/code).
- **Back home:** `ravenseat cloud collect` takes what has finished, one at a time: it fetches the branch, makes a worktree and
  runs the quick gates on your machine. That run is the evidence, whatever the session says it ran. Then `ravenseat merge <id>`
  as for any other track, which also removes the branch from GitHub (`cloud.deleteBranch`). The `cloud.collect` setting says
  what the orchestrator does when a session has finished: `ask` (the default) asks you first, `auto` runs it without asking,
  and `off` leaves it to you, with `cloud done`, `receive` and `merge` as separate steps. No setting merges for you.
- **Costs:** a session's use is on your plan, not on this machine, so `ravenseat cost` leaves cloud tracks out of its figures
  and says how many there were. See them on your plan's usage page.
- **Push first:** a cloud session starts from your base branch on GitHub, so it only sees what is pushed.
- **Dependencies:** a session starts without them. `ravenseat cloud setup` suggests a line from your lockfile for the cloud
  environment's setup script on claude.ai/code. It must exit with zero, or the session does not start.
- **What a session does not have:** the Ravenseat plugin, your user settings and a database. Hooks in the repo's own
  `.claude/settings.json` do load. The GitHub proxy rejects tags, branch deletions, `gh pr` and `gh issue`. The package is
  written with that in mind. Choose the session's environment with `/remote-env` in Claude Code.
- **A separate credit (optional):** if you have one, `ravenseat capacity --cloud-credit <usd left>` records it next to your
  plan's weekly quota.

**How much it relieves your machine:** a cloud track takes the agent, its worktree, its edits and all its test and gate
runs off your PC, which is where most of the load is. It does not take everything: `cloud done` fetches the branch, `receive`
runs the quick gates once on the tip, `merge` runs them once more on the base, and the batch push runs the full gates. Those
runs are one at a time through the gate queue, and they stay at home on purpose, because an agent does not grade its own
homework. With slow gates, merge in quiet periods; a lean `gates.quick` helps every track.

## The board in detail

### Task detail

<p align="center"><img src="../../assets/screenshots/light-05-task-detail.jpg" alt="A task opened in the side panel" width="800"></p>

Click a card to open it: the mission, the files it owns, what it waits on, cost and time so far, and the actions
for its status. The chain of tasks before and after it is highlighted on the board.

- **Waiting:** *To the top of the queue*, *Pick* (a person takes it), *Put on hold* / *Take off hold*, *Add to
  batch queue* / *Take out of batch queue*, *Edit* (value 1-10, content minutes and class) and *Cancel task* (you
  confirm first, with an optional reason saved as a remark). Cloud-suitable tasks also get *Copy cloud package* and
  *Started in cloud*.
- **Proposed** (added by an agent): *Edit*, *Decline* (cancels the proposal, with an optional reason), on hold and
  batch queue. Approve proposals in **Decisions**, where each one also has *Decline*.
- **Running and review:** nothing that stops the work, since an agent may be working on it. The panel shows the
  command to cancel it from the CLI (`ravenseat set <id> cancelled --remark "<why>"`).
- **Picked:** *Release*. **In a cloud session:** *Completed in cloud* and *Cancel cloud*. **Built with a visual
  check:** *QA ok* and *QA deviation*.

Edit, cancel, decline and the bulk actions show **Undo** for 30 seconds afterwards (and *Undo last* in the gear).
Change the priority by dragging cards (or with the keyboard), or select several cards and move them together.

### Plans

<p align="center"><img src="../../assets/screenshots/light-07-plans-overview.jpg" alt="The plan register overview per area" width="800"></p>

The **Plans** room is the plan register. It opens on the **Roadmap**: the plans in horizons (Waiting on you, Now,
Next, Later, Done, and an Inbox for findings nobody has sorted), each with one plain sentence and its status and next
step in words. A wide screen shows the horizons side by side as columns, a narrow one as a list. A click opens the
plan page with the plan document first and the technical facts folded under Details. The **Overview** (one card per
area with priority and maturity, open questions, legal points and stale plans, plus what is being worked on right
now) and the maps below are under **More views**.

<p align="center"><img src="../../assets/screenshots/light-09-priority-map.jpg" alt="The priority map: plan entries per area and priority column" width="800"></p>

The **priority map** puts every plan entry in a grid of area by priority. Drag an entry to another column (or use
the keyboard); changes are collected in a draft you review before anything is saved. **Tree map** and
**Dependencies** show the same entries by size and by order.

### Dark mode

<p align="center">
  <img src="../../assets/screenshots/dark-01-queue.jpg" alt="The queue in dark mode" width="400">
  <img src="../../assets/screenshots/dark-03-dependencies.jpg" alt="The dependency graph in dark mode" width="400">
</p>
<p align="center">
  <img src="../../assets/screenshots/dark-10-plan-tree-map.jpg" alt="The plan tree map in dark mode" width="400">
  <img src="../../assets/screenshots/dark-13-checks.jpg" alt="The Checks tab in dark mode" width="400">
</p>

### Settings

<p align="center"><img src="../../assets/screenshots/light-11-settings.jpg" alt="The settings panel with help, guidance, checks and theme" width="800"></p>

The gear holds the help, the switches for guidance and the Checks tab, the theme, the mascot and the queue's limits (how many tracks run at once, how many heavy
D+ tracks, tracks per domain, daily budget, night pause, automatic compaction). Each setting shows its current
value, the default and, for the track limits, the recommended ceiling that keeps the weekly quota from running out
early.

Below that, every setting is listed in its category (the same list as `ravenseat settings`), basic rows first and the
advanced ones folded under them, each with where it is saved: only for you (queue.json) or for the project
(queue.config.json, commit it). In lite, settings that only matter in full mode are folded away behind one line. A
guard that is weaker than its default is named in a banner. Choosing the weaker option of a guard changes nothing at
first: a dialog explains what the guard protects against, and only a completed slide (drag, or hold the right arrow
key or Enter for a second) sends the change.

Every setting with its default, by the same categories, is in the [configuration tables](queue.md#configuration).
A row marked Advanced is folded away at first, and one marked Full mode only is not used in lite.

More about every tab: [board](board.md). The Checks tab has its own page: [checks](checks.md).

## Safety baseline in full

Agents write and merge a lot of code quickly, so the usual mistakes (a leaked key, a red build on the live site, lost
data) get cheaper to make. These eleven rules work in any stack; take the ones that fit your project:

1. Keep secrets out of git: `.env*` and key files in `.gitignore`, a committed `.env.example` with names only.
2. Scan for secrets before you push and in CI.
3. Run your own checks (build, type check, lint, tests) on every push, and keep them green.
4. Protect the release branch on your git host: no force push, no deletion, changes only with green checks.
5. Agents never deploy and never see production credentials.
6. Staging first; production is a separate, deliberate step.
7. Database changes go forward only, are tried on staging first, with a backup before production.
8. Have backups you have restored once, and know how to take a merged task back out: `ravenseat undo <id>` shows what
   else touches the same files, asks y/N and reverts the merge as one new local commit (`--dry` only shows the plan).
9. Commit the lockfile and audit your dependencies now and then.
10. Keep large and binary files (dumps, exports, builds) out of git.
11. Keep CI cheap: cancel superseded runs, skip docs-only pushes, push in batches.

What Ravenseat checks for you:
- `ravenseat doctor` (offline, read-only): secret files in git or not ignored (a tracked `.env` or private key is a FAIL;
  an ignored local `.env` is fine), empty gates, no CI config, a manifest without its lockfile, `productionBranch`
  equal to `baseBranch`, tracked files over `largeFileMb`, and CI workflows that run on push without cancel or a path
  filter. Its `settings` row names in one line every guard you set weaker than its default (for example the secret
  scan switched off, protected paths left out, or auto-accept of proposals on), also with quiet guidance.
- Weakening a guard is always a deliberate step: `ravenseat settings set`, `ravenseat proposals auto on` and the board
  print what the guard protects against and change nothing until you confirm (`--i-understand --by owner`, or the
  board's slide). Each confirmed change is logged as `setting-weakened`, and none of it can be done from a track.
  Switching an existing full project to lite (`ravenseat mode lite`, `init --lite` or the board) and letting cloud
  sessions be collected without asking (`ravenseat cloud set collect auto`) are such steps too. A new project's first
  `init` still gets lite without a question, and `ravenseat guidance quiet` and `ravenseat kickstart gates` weaken no guard.
- The push guard: no force push and no other branch than `baseBranch` from Claude Code; before a plain push of the
  base branch it scans what is about to be pushed for secrets (gitleaks when it is on your PATH, otherwise a few
  built-in patterns) and asks, naming file and line, never the value. A first push is scanned too, and a scan that
  does not finish asks instead of passing silently. It also asks before any of your `deployCommands`. It only sees
  commands run inside Claude Code, not your own terminal.
- The push, network and write guards cover every subagent, whatever its agent type, not only the queue's own; read-only
  helpers such as Explore keep working, and the main session is never guarded (`agentGuard.enabled`, `agentGuard.except`).
- A git `pre-push` hook stops a push from a track's worktree in git itself, also when the push guard never saw the
  command. It chains to a shell `pre-push` you already have, leaves the main checkout alone, and never counts as a
  change to the git baseline (`agentPushBlock.enabled`). `git push --no-verify` skips it, like any hook.
- File ownership: a path in one task's `shared_patch` that another active task owns in `owned_files` counts as a
  shared file, so the second task waits, and a merge that changes such a path stops with exit 4
  (`ownership.sharedPatchCollides`; turning it off is a weakened guard).
- Migrations: a queue agent writes a migration file but does not run migration commands (the usual tools and your
  `migrations.pushCommand`). An ordinary task that delivers one stops at `ravenseat merge` for you to decide, also with no
  migration flow configured.
- The gates (`gates.quick`, `gates.full`), with results bound to the commit and run by the orchestrator, the base
  gate that stops merges on a red base, and the batch push threshold.
- `receive` and `merge` run the quick gates themselves and never take a green result from the queue file; your
  answers, edits and approvals there are confirmed against the owner log, so a row a track wrote itself stops them
  until you accept it (`ravenseat owner-log accept <id> --by owner`). `gateEvidence.mode external` lets a green CI check
  on the same commit count as the full gate; `off` takes the track's word (`gateEvidence.mode`, `gateEvidence.external`).
  The same holds for a task's done command: `merge` skips it only when ravenseat's own run on the same commit was
  green, never because the `done_check` in the queue file says so (under `off` that record decides, as before).
- `/ravenseat:setup` can write a GitHub Actions workflow that runs your `gates.quick` on push and pull requests (opt-in,
  never over an existing file). On GitLab, Bitbucket and others, add a job that runs the same commands.

## Guarantees and limits

What Ravenseat does, and what you need outside it. The guards are Claude Code hooks that check the commands an agent
runs: guard rails, not a sandbox. An agent runs with your user account: it can read the files and environment
variables your shell can, and reach the network, unless your Claude Code permissions or its sandbox settings say
otherwise. A blocked command can often be written another way. Keep production credentials off the machine the agents
run on, and use Claude Code's permission rules or sandbox when you need a real boundary.

| Ravenseat checks (within Claude Code hooks and its own CLI) | Needs a boundary outside Ravenseat |
| --- | --- |
| Gate results recorded by the orchestrator, bound to the commit | A sandbox or separate machine user, if agents must not read your files or env |
| Locked `done_when` and acceptance, locked file ownership after start | Branch protection and required checks on GitHub, so nothing reaches `main` unreviewed |
| Merge stop on protected paths; a warning at receive for deleted tests, skip markers and test files emptied of assertions | Secrets kept off the machine (a scan finds known patterns, not every secret) |
| Queue agents cannot push or run queue commands outside an allow-list | Network rules, if agents must not reach the internet at all |
| Secret scan of each commit in a base-branch push from Claude Code, ask before `deployCommands` | Separate credentials per environment, so a dev machine cannot deploy to production |

Known gaps in the command guard: it does not read the contents of script files an agent runs (`bash x.sh`, an
`npm run` script), or commands built from string pieces inside an interpreter. Treat it as a strong default, not
as isolation. Within a command line it reads through shell keywords, wrappers (`env`, `sudo`, `bash -c`, `iex` and the
like) and escaped quotes; a command word built at run time (a variable, `$( )`, backticks, `& (gcm git)`) next to a
push word, and an encoded PowerShell command, are treated as a push, and any other part it cannot read in a line that
may push fails closed:
the main session is asked, a queue agent is denied.

Known gaps in the secret scan: it finds known patterns, not every secret, and it fails open on an internal error inside
the hook (the push guard still denies a forced push, a branch delete and `--mirror` then). If the guard process itself
crashes or times out, the call is blocked instead (`guards.onHookFailure`). A scan that does not finish (a diff over 2 MB, a git call over 3 seconds) asks instead of passing. Queue agents
cannot push at all, so these gaps only apply to your own pushes from the main session.

A focus marker (`.only(`, `fit(`, `fdescribe(`) added to a test file stops the merge (`--allow-focus` overrides, logged), since the other tests never ran. Deleted tests, skip markers and a test file left with no assertions do not stop a merge: a skip can be intended. `ravenseat receive` prints a `WARN test
weakening` line and the reviewers decide; for a class K task with no reviewer agent, read that line yourself.
Removing some assertions while one remains is not named. What the red team tests show, and cannot show, is on the
[red team page](redteam.md).

## Not included

This is the queue system only. My own project has more around it, which was too project-specific to include. You
will want your own versions of these:
- **Screenshots and visual checks.** Tasks can carry the label `visual` and land on a manual QA list (`ravenseat qa`), but
  nothing takes screenshots. Either write a small script of your own that opens the app in a headless browser and
  saves screenshots, or use an end-to-end test tool such as Playwright, which can click through flows and take
  screenshots at the same time.
- **Project-specific database tooling** (local database pools, probe runners, migration dry runs). Migration
  numbering is optional and set in `queue.config.json`.
