# What it costs in tokens

Every turn in Claude Code sends the whole conversation again (most of it from the prompt cache, which is cheaper but
not free). So a turn costs more the larger the context is, and a session costs roughly **number of turns times
context size**. The system is built around that fact: many short contexts instead of one long one.

**Read these numbers with care.** They come from one large project (mine), one developer and a few months of use. They
are not a benchmark. There is one comparison with a plain chat (below), in two different projects, and it is not
controlled. Most gains below are before and
after comparisons in that project; several changes went in on the same days, so the effect of each one alone is not
known.
- The cost per task is **measured**: the subagent logs record the tokens, and the dollar amounts are what those
  tokens would cost at API prices. All amounts on this page are API-equivalent at list price. On a subscription they
  are quota, not dollars: you pay a flat fee, and the amounts only show relative use.
- **How it is measured:** the usage of each agent is read from its transcript, counted once per message id, and tied
  to a task through the track label (a reviewer counts when its mission names the task id). Tokens are priced at the
  Opus list price per million: input 4 USD, output 20, cache read 0.20, cache write 5 (5-minute cache) or 8 (1-hour
  cache); a row without that split is priced as the 5-minute cache. When the task is set done, the queue stores its
  USD, tokens, turns, agents and the split into build, review and fix round.
- The comparison with one plain chat is **measured** over 19 days, with the last week as the headline; the comparison with
  "many small chats" is **my estimate from experience**.
- Your numbers depend on your codebase, your tasks, your checks and the model, and will differ.

## Measured: the queue against one plain chat

**In short:** a queue turn costs no more than a turn in one chat. The checks come on top, and they cost what your
checks cost. Here they were about a third of what the queue spent, because the measured repo has a very heavy test
suite (over a thousand database security probes and many check scripts) and a reviewer on almost every task; most
projects will spend less. The same suite run by hand in one chat would cost about the same: the queue does not make
tests more expensive, it adds the reviewers and makes sure every task runs the checks before it is merged. How much you pay is
your choice: lighter gates and fewer reviewers cost less and catch less, and no checks at all is how insecure code
gets merged.

Two repos, same developer, same model and settings (automatic compaction at about 270k, 1-hour subagent cache; the
queue repo tried a 5-minute subagent cache from 13 November, so in the last two days of week 3 that setting differed).
One is
a large repo run with the queue, which ran on its own with a heavy test suite and a reviewer on almost every task. The
other is this repo, built from a plain roadmap file in one long main session without a queue, which I followed
closely. That session started many agents of its own, so this compares steering, not parallel work against no parallel
work. Prices are the list prices above (API-equivalent).

Both columns count subagents. Cost per turn is all measured cost in the window (the main session and every agent it
started: in the queue repo the orchestrator plus every track, reviewer and fix agent) divided by all their turns. In
the plain chat, 61 % of the spend was its own subagents.

Per turn the queue was cheaper in every week. Per commit it was mixed: cheaper in the last week, about 15 % more expensive over
all 19 days (below). Both setups compact at 300k; how much that setting itself changes is measured separately under
[the same project before and after compaction at 300k](#measured-the-same-project-before-and-after-compaction-at-300k).

### The last week, the fairest comparison

10 to 14 November (4.6 days), both repos busy every day. The earlier weeks are shown below but left out of the
headline: this repo was young and small then, and much of its work was splitting and moving large files, which gives
many cheap commits and lines.

| | One plain chat | With the queue |
|---|---|---|
| Cost (USD) | 362 | 1,360 |
| Commits (no merges) | 76 | 409 |
| Cost per turn | 0.068 | 0.059 |
| Cost per commit | 4.76 | 3.33 |
| Cost per 1,000 inserted lines | 11.9 | 11.7 |
| Reading (Read, Grep, Glob, shell reads) | 46 % | 27 % |
| Tests and other runs | 6 % | 16 % |
| Review | a few assessment agents (share not split out by week) | 14 % |

In that week the queue was cheaper per turn and per commit, its checks included, and equal per line. Leave its checks
out and a commit cost about 2.3 USD (an estimate). The week is short (76 commits in this repo), so treat the size of
the gap with care. The 16 % on tests reflects the queue repo's very heavy suite, not the queue: this repo has a light
one, so its 6 % is not a like-for-like saving. The same suite would cost about the same with or without the queue.

### Week by week, and the whole period

| Week | Per commit, plain chat | Per commit, queue | Per 1,000 lines, plain chat | Per 1,000 lines, queue | Per turn, plain chat | Per turn, queue |
|---|---|---|---|---|---|---|
| 1 (10-27 to 11-02) | 2.43 * | 3.37 | 5.5 * | 9.8 | 0.069 | 0.047 |
| 2 (11-03 to 11-09) | 2.59 | 3.74 | 9.7 | 14.7 | 0.106 | 0.085 |
| 3 (11-10 to 11-14) | 4.76 | 3.33 | 11.9 | 11.7 | 0.068 | 0.059 |
| All 19 days | 2.95 * | 3.50 | 7.9 * | 11.9 | 0.077 | 0.061 |

\* Without the first 11 commits (the import of the code and a full translation, 145k lines together), made before the
measured sessions.

Over all 19 days the plain chat was about 15 % cheaper per commit and about a third cheaper per line, and the gap comes
from weeks 1 and 2. The queue was cheaper per turn in every week. Cost per turn rose in both repos in week 2, so
something in the environment changed (cause not checked). Both repos were nearly idle on 9 November; per-day averages
over the whole period would count such days, so none are given here.

Over all 19 days, tests and review were about 33 % of the queue's spend against about 12 % in the plain chat (counting
its assessment agents as review). Steering was about the same size: 10 % against 15 % (14 % against 20 % with text
turns). In the queue it is a manager chat that builds nothing; in the plain chat it is spread through the chat that
builds, and through the owner following it. The plain chat spent more on reading in every week (39 to 46 % against
25 to 29 %); part of that gap is the queue's share diluted by its checks, so fixed missions that name the files are a
possible reason, not a measured one.

**Without the checks.** Take the tests and the review out of both (in the plain chat: its tests and its assessment
agents, 4.3 % and 7.5 % of its spend; in the queue: 17.6 % and 14.9 %) and divide by the same commits and lines. Over
all 19 days the queue then cost 2.36 against 2.60 USD per commit (about 9 % cheaper) and 8.0 against 7.0 USD per 1,000
lines (about 14 % more expensive). That is about cost-neutral at the precision these numbers allow, not a saving. With the
checks out, reading was 40 % of the remaining spend in the queue against 49 % in the plain chat, a smaller gap than the
raw 27 % against 46 %. A test turn's whole cost, its context included, counts as a check here; per turn cannot be
split this way, since there are no turn counts per category.

Limits: two different repos and kinds of work (this repo is a tool with a light test suite), one developer, not a
controlled benchmark. Commits come from `git log --no-merges --shortstat` and include generated files and tests; about
38 commits in this repo were made outside the sessions (README edits on the web), which makes its cost per commit look
lower. Separate test folders for this repo (121 USD over 19 days) are left out.

## Measured: median cost per finished task, subagents only

Tasks by done date 2026-10-06 to 2026-10-27, about 1,200 in all. A task's cost is its own subagents: the track and its
reviewers. The orchestrator is not in it (see below). K tasks were almost never reviewed (about 35 of 639 in the
project, against about 800 of 873 D tasks), so the K median is close to build cost alone.

| Class | n | Median USD (API-equivalent) | Average USD | Median tokens (mostly cache reads) | Median turns |
|---|---|---|---|---|---|
| K (code) | 420 | about 2.5 | about 3.1 | about 10M | about 60 |
| D (database) | 602 | about 5.2 | about 5.7 | about 25M | about 105 |
| D+ (high-risk) | 120 | about 7.4 | about 8.8 | about 36M | about 137 |
| U (investigation) | 67 | about 1.7 | about 2.1 | about 6.5M | about 42 |

**Orchestrator on top.** The orchestrator's cost per finished task halved when its context shrank, with the same
number of steps: 1.36 to 1.57 USD per task on 28 and 30 September, when it ran toward 1M (mean context per turn 480k
to 575k), against 0.64 to 0.80 USD from 7 to 14 October (173k to 196k; compaction at 300k from 8 October), at 9.4 to 13.5 turns per
task throughout. It later rose again: in the 14 days from 2026-11-05 it cost about 563 USD over 8,133 turns for about
376 finished tasks, about 1.5 USD and about 22 turns per finished task, night pulses and dialogue with the developer
included. Measured the same way (all orchestrator turns of the days over the tasks finished in them), it was about 13
turns per task from 7 October to 5 November and about 22 after, a step in the week of 2 November. About half of the
rise came from running fewer tracks in parallel (the cap went from 14 to between 0 and 4, so about 220 coordination
turns a day were spread over 29 finished tasks a day instead of 67), and the rest from more review, fix rounds and
checking per task. The task mix explains none of it, and cost per turn barely moved (0.066 to 0.069 USD).

Cost per task drifts. By the same done date, the D median went from about 5.2 USD to 6.9 (2026-10-28 to 11-03, n 139)
and 11.9 (2026-11-04 to 11-11, n 131); in that last window K was about 3.8 (n 57), D+ 11.7 (n 24) and U 1.7 (n 7),
with the same estimates. A later look by start date found two causes, and the build agent itself cost about the same
(about 6.6 USD per D task). From 2026-11-02 to 11-07 thinking per turn was two to five times higher for every agent type,
the orchestrator included, with the same model, effort and prompts, and it fell back mid version: most likely a change on
the model side, now over. From 2026-11-08 more agents ran per task: a reviewer picked for nearly every D task instead of
one in six, reviews of fixes, and fix rounds on about a third of D tasks. So a rise in cost per task can come from outside
the project or from how many reviewers run, not only from the work. Read a class median as a snapshot, and run `ravenseat cost` for your own numbers and trend. `ravenseat cost` leads with USD per merged
change: all measured cost in a window divided by the tasks merged in it, fix tasks counted with the change they fix.
That figure came later and has no number from these windows. The classes are explained in
[full mode](full-mode.md#agents-skip-security-and-edge-cases).

## Reading a change in cost

The drift above was found only afterwards. `ravenseat cost` and `set <id> done` now show the numbers that tell the
causes apart while it happens. They are measurements only: none of them stops the queue or a track.

- **Per turn.** Each agent's measurement stores its turns, output per turn, thinking per turn (from
  `output_tokens_details.thinking_tokens` in the transcript) and the Claude Code version it ran on. A transcript without
  the thinking field gives "unknown", never 0, so older measurements do not pull a median down.
- **The 2x warning.** `set <id> done` prints a `WARN` line when an agent's output or thinking per turn is over twice the
  median of its agent type over the last 14 days, once at least 5 agents of that type are in that baseline. `ravenseat
  cost` has a "Per turn" block: per agent type the last 24 hours against the 14 days before, with n, the same warning
  and the Claude Code versions seen. The same jump for several agent types at once points outside the work: the model
  or the client.
- **Build, review and fix round.** The measurement splits the task's cost (`cost.phases`, and `phase` per agent):
  - a reviewer is review;
  - an agent labelled `<id>-r<N>` is a fix round. `ravenseat resume` makes every round, and the track itself is always
    the bare `<id>`, so `-r1` is the first fix round. The exception is a round the task records as a `context`
    continuation (a full context, an adopted track): that is still build;
  - the bare track agent is build, except what it used after the task's first receive when it had already stopped
    before it: that is the same agent sent back with SendMessage to fix the review's findings, and it counts as fix.
    The number of fix rounds counts each round the task records with `mode: "continue"` (`ravenseat resume` continued
    the agent), so two continued rounds count as two; with no such record the growth counts as one round.

  Why this rule: a fix round is work the review caused. Counted inside build, a week with more fix rounds looked like
  harder work. The receive is the line because nothing before it can be a fix of a review finding.
- **By start date.** The per-class figures group tasks by when they started, not when they finished. A week that
  drained a backlog no longer looks expensive, and a change from outside (on given days) lands on the days it happened.
- **Where the cost went.** Merged, cancelled and open tasks, the orchestrator session as its own line, and the
  "unknown" share split by why: no task id in the mission (a helper, Explore or general-purpose agent), a label that is
  no queue task, or no agent type. Then week over week: subagent spend by usage time, the orchestrator, and the tasks
  started each week with n and their median cost.

### Cost measures: expected against measured

`ravenseat cost` (and `--json`, field `measures`) lists each cost measure with the effect it was expected to have and
the effect measured so far: a warm fix round, the review that reads only the new commits, and the outline in a read
denial. The expected figure is a rough target from the design, written next to the measure in `lib/costMeasures.js`
(`COST_MEASURES`). The measured figure is the median of the measure's metric for the runs in the 14 days before it
shipped against the 14 days after (tasks by start date, agents by their last time log row). With fewer than 5 runs on
either side it says `not enough runs yet` and gives the counts, never a number. A measure whose setting is off says
`off here`. Before and after is no controlled test: other changes in the same days count too, and measures shipped
the same day are measured together. No setting: it is a view only and changes nothing.

### Turns and tools

`ravenseat cost` (and `--json`, field `turnsAndTools`) has a "Turns and tools" block that says how the turns were
spent, so a change to how agents wait, read or hand over can be measured before and after. It reads the transcripts
of the cost window itself (the main session files and `subagents/agent-<id>.jsonl` under the project's Claude Code
transcripts folder), with the same transcript reader as the time log hook (`lib/timeCost.js`, `lib/turnTools.js`). The
groups are the orchestrator session (a main session the status line marks as the orchestrator), other main sessions,
and each subagent type (from the time log, or the transcript's `.meta.json`). A turn is one model response (one
message id); only turns with a timestamp in the window count.

- **Calls per turn.** The tool calls in each turn: median and p90 over all turns (a closing text turn counts as 0),
  and "parallel" = the share of turns with a call that make more than one.
- **Serial single reads.** A read turn makes only read calls: Read, Grep, Glob, LS, NotebookRead, or a Bash command
  whose every part only reads (cat, head, tail, grep, rg, ls, wc, `sed -n` without `-i`, `find` without `-delete` or
  `-exec`, `git log/show/diff/status`, ...; no output redirection). A run is consecutive turns that each make exactly
  one read call; runs of 3 or more are counted, with their turns as a share of all read turns. A high share means
  reads that could have gone in one turn.
- **Output per tool.** The characters of each tool result's text, per tool: count, total and median, top 5 by total.
  Characters, not tokens: about 4 characters make a token, which is only an approximation. Images add nothing.
- **Above and below the context threshold.** Each turn's context (input plus cache read plus cache write) against
  `cost.contextThresholdK` thousand tokens (default 200, Advanced). The share of cost from turns above it. The cost of
  a turn is its own usage at its model's list price.
- **After notifications.** Turns whose last real prompt was a background task notification (Claude Code marks it as
  `task-notification`; older transcripts are matched on `<task-notification>` or "Background command ... completed"),
  the number of notifications and the turns' share of cost: what waking up after a background wait cost. A system
  reminder is no prompt.
- **REPL (Code Mode).** Only when a group has any: the `REPL` calls (the tool that runs the code Claude writes in
  Claude Code's experimental Code Mode), the turns that make one and their share of cost, and the inner calls the code
  made, from the result row's `toolsUsed` when the transcript has it ("toolsUsed in N of M"; where Claude Code writes
  that list in the transcript is not documented, so a missing list counts nothing). Calls whose id starts with `repl_`
  or `toolu_cc_` (the documented prefix of a call from code) are counted too, if such rows appear. A REPL call stays one
  call in its turn, so calls per turn and "parallel" keep their meaning. JSON field `repl`. No setting: measurement only.
  `ravenseat doctor` shows one INFO row while Code Mode is on (`codeMode.policy`).
- **Worked in another repo.** A main session whose tool calls mostly point outside the project is listed on its own
  line with its cost (from the status line, otherwise from the transcript) and left out of the groups and of the
  orchestration figures above it. The rule is conservative on purpose: only calls with a path count (a tool's
  `file_path` or `path`, and absolute paths in a shell command; a relative path in a file tool counts as inside, a shell
  command without an absolute path not at all); paths under the main tree or a git worktree are inside, temp folders
  and the Claude config folder are neutral; and it takes at least 10 such calls, at least 60 % of them outside, and one
  other folder (at the project root's depth) holding at least half of those. The session's subagents stay where the
  time log put them.

Limits: reading the transcripts takes time on a large project (about 1 GB took several minutes), so at most 256 MB is
read per run (the newest first);
the block says how many files were read and how many were skipped. A transcript larger than 300 MB is skipped, as the
time log hook does. Transcripts that Claude Code has already deleted (its cleanup period) are not there to read. The
read classification and the other-repo rule are heuristics: a script that writes, run through `cat`, is not seen, and
a session that changed directory with `cd` and then used relative paths does not count as elsewhere. Measurement
only: nothing in the block stops the queue.

### Whole-file reads

`ravenseat cost --reads [--since 7d] [--limit 15] [--json]` lists the files that tracks most often read whole, across
tracks. A file many tracks read whole is a candidate for a catalog excerpt ([catalog.md](catalog.md)) or for splitting
into smaller files, so a track reads only the part it needs. It prints only this view, not the rest of the cost report.

```
Whole-file reads by tracks (last 28 days; 14 track(s), 24 whole read(s), 514 excerpt read(s); 176 transcript(s)):
  tracks whole excerpt  size                   file
       2     2      21  1246 lines, 100 KB     plugin/scripts/orchestrator/lib/settingsRegistry.js
       1     1       0  328 lines, 22 KB       README.md
  (18 more file(s); --limit 20 shows all.)
  Left out: 267 read(s) outside the repo, 374 read(s) of files no longer in the main tree.
Hint: a file many tracks read whole is a candidate for a catalog excerpt (docs/catalog.md) or for splitting ...
```

- **The data** is the subagent transcripts of the cost window, the same files, reader and read budget as "Turns and
  tools" above. Nothing new is logged. A main session is no track and is left out. A transcript's track is the
  `track` of its agent's start row in the time log, else the track its mission names, else the agent itself (a helper
  or Explore agent then counts as its own track). Two agents of one track (a fix round, a reviewer) count once.
- **Whole or excerpt.** A Read with no `offset`, `limit` or `pages` is whole; any of them makes it an excerpt. A whole
  read the read guard turned down still counts, since the agent asked for the whole file. Grep and shell reads are not
  counted, and images are left out (Read shows them whole by nature, and they can be neither excerpted nor split).
- **Per file:** the tracks that read it whole, the whole reads, the excerpt reads, and the size in the main tree now
  (lines and KB, an approximation; lines only up to 16 MB). Sorted by tracks, then whole reads, then path; the top
  `--limit` (default 15, 1 to 1000) are shown, and the line under them says how many more there are.
- **Paths** are repo-relative. A relative path is resolved against the transcript's working directory. The roots are
  the main tree, its git worktrees and that working directory, since a track's worktree is usually gone after its merge.
  A path under no root counts as "outside the repo" and is never printed, and a path that is no file in the main tree
  now (deleted, renamed, or a folder that was not this repo) is counted as "no longer in the main tree" and is not
  printed either.
- **No data** gives one line, `Whole-file reads by tracks (last 28 days): nothing yet.` `--json` gives the same report
  as one object (`files`, `files_total`, `tracks`, `whole_reads`, `excerpt_reads`, `outside`, `gone`, `limit`, `scan`).
- **No setting:** it is a view only and changes nothing.

Limits: the transcripts are only those under this project's Claude Code transcripts folder. Tracks started from a
session in another folder have their transcripts there (`QUEUE_TRANSCRIPTS` points the view at another folder). The
read budget means a long window on a busy project reads the newest transcripts first, and the header says how many
were skipped.

## Measured: compacting the orchestrator against starting a new chat

The orchestrator runs in one chat, and Claude Code compacts it automatically (`autoCompactWindow`, set to 300,000).
In 10 orchestrator sessions with about 6,000 turns (late September to early October):
- **Cost:** at the same size, compacting cost about the same as starting a new chat by hand and reading the handover
  note in again. The new chat then carries a little more context (about 16k tokens) for the rest of the cycle.
- **Back to work:** after a compaction, the first agent started after about 6 turns, against about 17 turns in a new
  chat (26 compactions against 9 new chats). In 80 compactions in the 14 days from 2026-11-05 the median was 5 turns.
- **The size is the lever, not the method.** How large the chat gets before it is reset matters more than how it is
  reset. The same study found a reset at about 200k about 7 % cheaper for the orchestrator than at 300k, and the best
  point near 150k (about 15 % cheaper, at about 17 resets a day). So smaller windows do save tokens, by compaction or by
  a new chat. Setup writes 300k; a lower `autoCompactWindow` in `.claude/settings.json` is your call.
- **Units:** this study counted weighted tokens (input 1, cache read 0.1, 1-hour cache write 2, output 5), not USD.
  Those weights fit the Opus 4.x models of the time. On Opus 5.5 a cache read weighs 0.05, so reads are cheaper and the
  best reset point is probably somewhat higher than 150k; that is not measured.
- **When:** compaction started at about 268k tokens of context (the median of 122 compactions in the 14 days from
  2026-10-28), not at 300k.
- **Limit:** the compaction call itself is not in the transcript, so its cost is an estimate. It assumes the call reads
  from the prompt cache; if it misses the cache, compacting costs clearly more than a new chat.

## Measured: where tokens were wasted, and what the plugin does about it

These shares are from the first measured days (late September), before the changes below, with ten tracks in
parallel and a 5-minute subagent cache. The changes went in together, so how much each one saved is not measured.

- Turns taken while a track's context was above about 300k tokens were about 61% of track cost. So a track stops at
  about 300k: it commits, writes a handover note, and a fresh agent continues. A track may compact once; at the second
  compaction it delivers PARTIAL. A SubagentStop gate (`hook-track-end.mjs`) sends a track back once if it stops with
  neither a commit nor a RESULT line.
- The orchestrator's handover note grew to thousands of lines that every takeover read in full. So it has a short
  "Now" part and a dated log; `ravenseat handover archive` moves old log entries to a monthly archive, and only "Now" is read
  after compaction and at takeover. A status line (`ravenseat setup --settings`) shows context, cost, quota and running
  tracks while you work.
- Prompt cache expiry while waiting was about 23% of the spend in the first measured day (29 to 30 September, with a
  5-minute subagent cache). So there are no sleep or polling loops, and setup gives subagents a 1-hour cache. That
  choice is from the polling era: with the loops gone, few waits pass 5 minutes, and a 1-hour write costs 2x the input
  price against 1.25x for 5 minutes. So 5 minutes can be cheaper. Measure your own mix with `ravenseat cost` before you
  choose (`subagentPromptCacheTtl`).
- How long the cache lasts depends on the account: 1 hour for the main session on a subscription, 5 minutes with an API
  key, and for subagents what `subagentPromptCacheTtl` says.
- A fix round continues the agent that delivered within `fixRound.continueWithinMin` (60 minutes), so it reads the fix
  list on its existing context. That context is still cached only with a 1-hour subagent cache. Otherwise a new agent gets a short mission (the fix list and a pointer to the original
  mission), so a fix does not pay for the whole build context again. The review after it reads only the new commits.
  These are design choices; what they save is not measured yet.
- Fixed overhead per track (setup, reading, checks, report) was about 60% of a small K task and 30 to 40% of a D or
  D+ task. So task sizes are set per class, and small tasks are bundled.

## Measured: the same project before and after compaction at 300k

Without a setting of your own, Claude Code runs Opus 4.7 and later, the Fable models, Sonnet 5 and later and Haiku
5.5 with a 1M window and compacts at about 967k tokens
([Claude Code docs, default auto-compact thresholds](https://code.claude.com/docs/en/model-config#default-auto-compact-thresholds)).
So a chat grows to almost 1M before it compacts. `ravenseat setup --settings` writes `autoCompactWindow: 300000` to
the project's `.claude/settings.json`, which every session in the project reads: your own chats, the orchestrator and
all subagents (subagents compact as their own window fills and inherit the session's window,
[Claude Code docs, subagent auto-compaction](https://code.claude.com/docs/en/sub-agents)).

**The cost line.** In the larger private project above, the orchestrator's turns from 5 to 19 November 2026 (n 8,031,
Opus 5.5, turns without a long pause, list prices) fit: a turn costs about 0.020 USD plus about 0.0215 USD per 100k
tokens of context. The fit covers contexts up to about 270k; above that it is an extrapolation.

The same project, Opus 5.5 only, before and after the setting:

| | 25 to 30 September 2026, compacting near 1M | 8 October to 15 November 2026, compacting at 300k |
|---|---|---|
| Main chat: median context per turn | 464k | 183k |
| Main chat: cost per turn | 0.157 USD (n 5,689) | 0.065 USD (n 27,771) |
| Subagents: median context per turn | 215k | 122k |
| Subagents: largest context | 907k | 293k (under 275k from 16 October) |
| Subagents: cost per turn | 0.109 USD (n 41,498) | 0.056 USD (n 225,907) |

So a main-chat turn cost about 2.4 times less after the change, and a subagent turn about 1.9 times less. The two
halves of the after window give 0.062 and 0.073 USD (main) and 0.051 and 0.070 (subagents); early November had a
thinking spike from outside the project (see the drift under the median cost per task).

**How much of that is context size.** The cost line predicts about 2.0 times for the main chat (464k against 190k), so
context size accounts for most of the main-chat gain. For subagents it predicts only about 1.45 times (215k against
120k) against the 1.9 measured; the rest fits the 1-hour subagent cache and the lower effort per agent type, which
cannot be split from each other. The changes landed close together: the 1-hour subagent cache and effort per agent type
(before, every track and reviewer ran at the highest effort) on 1 October, target task sizes on 6 October, the track
context guard on 7 October, the 300k window on 8 October, and the short handover note on 30 October. **Read the table
as the combined effect of the setup, not of the setting alone.**

The largest subagent context fell from 907k to under 275k, which matches the window applying to subagents in practice
(a track compacts at about 267k, `hook-track-context.mjs`; on 9 October, 21 track compactions at 267k to 275k all
delivered correctly). Ravenseat adds its own cap on top: a track delivers PARTIAL at its second compaction or at 280k.

**What it means if you come from a 1M chat.** Most of the saving comes from compaction at 300k, which setup turns on
and which you could also set by hand. The queue itself is about cost-neutral for building and steering against a chat
already compacted at 300k (see [without the checks](#week-by-week-and-the-whole-period)); the checks come on top, as
much as you choose to run.

- **Method.** Reconstructed from the per-turn usage export of the project's transcripts; each turn is counted and
  priced exactly as in [cost per turn by context size](#measured-cost-per-turn-by-context-size). Main sessions (rows
  with no agent id) and subagents are kept apart, Opus 5.5 turns only. The export also holds this repo's own
  development chat; it is left out of the main-chat figures. Opus 5.5 main-chat turns start on 25 September, so the
  before window is six days. The week from 1 to 7 October, before the window changed, is left out of both columns.

## Measured: cost per turn by context size

A turn costs more the more context it carries. This table is the measurement behind that.

**The fairest figure.** With compaction at 300k a chat climbs to about 268k, compacts and starts again, so a single
band is the wrong reference: the fair comparison is the average turn over the whole setup. That is 0.157 USD per
main-chat turn in late September against 0.065 from 8 October (the before and after table above), about 2.4 times. The
deepest turns cost the most: a turn at 800k to 1M cost 0.272 USD (n 808), about 4 times the 300k setup's average turn,
and a turn at 500k to 800k 0.189 USD (n 1,832). Within late September alone, a turn at 500k or more cost about 2.2
times a turn at 200k to 300k and about 2.9 times one at 100k to 200k (Opus 5.5, n 2,640 against 829 and 738). The
cost line above, extended that far, gives about 3.1 times at 500k to 800k and about 4.1 times at 800k to 1M against a
turn at 150k: the same shape from November data.

**Across months.** The main sessions (the developer's own chats and the orchestrator) of the larger private project,
Opus 5.5 only, this repo's development chat left out: 35,491 turns from 25 September to mid-November 2026. The largest
context seen was 999,695 tokens. Almost every turn above 500k is from September and most turns at 100k to 200k are from
October and November, so this table mixes context size with period; read the ratios with that in mind.

| Context per turn | Turns (n) | Of them in September | Mean USD per turn | Against 100k to 200k |
|---|---|---|---|---|
| under 100k | 1,391 | 62 | 0.078 | 1.3 |
| 100k to 200k | 16,962 | 738 | 0.059 | 1.0 |
| 200k to 300k | 12,450 | 829 | 0.075 | 1.3 |
| 300k to 500k | 1,820 | 1,420 | 0.125 | 2.1 |
| 500k to 800k | 2,060 | 1,832 | 0.190 | 3.2 |
| 800k to 1M | 808 | 808 | 0.272 | 4.6 |

These ratios explain why a chat that grows toward 1M costs more; they are not the queue's saving. They are means, and
they include resume turns that write the whole context to the cache again.
- **How a turn's cost is computed.** A turn is one message id, counted once (the largest value of each usage field
  over the transcript rows of that id). Context = input + cache write + cache read. Cost = input x 4 + output x 20 +
  cache read x 0.20 + 5-minute cache write x 5 + 1-hour cache write x 8, in USD per million tokens (the Opus list
  prices at the top of this page, as `lib/timeCost.js` prices them). A main-session turn is a row with no agent id. The
  mean of each band is divided by the mean of the 100k to 200k band.
- **Rerunning it.** The split by band was a one-off script over an export of the project's transcripts, not part of the
  plugin. Any reader of Claude Code transcripts that follows the rules above gives the same table;
  `ravenseat cost` already shows the share of cost from turns above `cost.contextThresholdK` (default 200k), with the
  same counting ([turns and tools](#turns-and-tools)).

## Measured: your own long sessions

In one large project, from August to early October, the long main sessions (the developer's own and the
orchestrator's, mixed models) were about 66% of all usage, about twice as much as all the agents together. A main-chat
turn in those long sessions cost about 2.4 times a turn with compaction at 300k, in the same model
([cost per turn by context size](#measured-cost-per-turn-by-context-size)). Resuming a long session after more than an hour away wrote the
whole context to the cache again, about 15% of those sessions' cost; in the orchestrator from 2026-10-28 to 11-11 it
was 2.9%. Let the session compact well before the context is full (the project state lives outside the chat, so
compaction is safe), and do not pick up a long session after a long break.

## Claude's instructions

Claude Code loads `CLAUDE.md`, `CLAUDE.local.md`, the files they import with `@`, the `.claude/rules/` files without
`paths:` and your own `~/.claude/CLAUDE.md` at the start of every session, and every track and subagent loads them again.
So each character there is paid on every turn of every agent, and a long file is followed less well than a short one.
An `@` import saves nothing: the imported file loads with the one that names it.

- `ravenseat doctor` has an `instructions` row: the size in tokens and characters, with the share of the project, your
  `~/.claude`, Ravenseat (`CLAUDE.queue.md`) and the organization. It warns when a file is over 200 lines (the target in
  the Claude Code docs) or the total is over 40,000 characters, where Claude Code itself warns. Quiet guidance hides it.
- An `instructions-cut` row says when a file that loads on demand (a rule with `paths:`, a `CLAUDE.md` in a subfolder) is
  over 40,000 characters: Claude sees only the start of it. That is a fact, so quiet does not hide it.
- The first time the total passes the limit you get one message in the chat, and again only when it has grown by more
  than a tenth. It goes to you, not into Claude's context.
- The Checks tab has a suggestion in "Claude's instructions" with a text to give Claude in your own session.
- `ravenseat instructions` shows what loads, where each section could go (a `.claude/rules/<topic>.md` with `paths:` for
  one area, a skill for a procedure, nothing for what Claude reads from the code) and the lines that stand in two files.
  `--plan` writes that as a plan in the queue's data folder. It changes none of your files: the split is yours to make.
- A rule with `paths:` loads when Claude reads, edits or writes a matching file, a new file too, in the main session and
  in tracks (tested on Claude Code 2.1.319), so an area rule is not missed when a track creates the first file there.
- The `ask` helper starts without `CLAUDE.md` (`omitClaudeMd: true`): it answers from the bundle about an earlier track
  and needs none of your rules. Tracks, reviewers, triage and `researcher` always load them.

`instructionSize.mode` (`warn` or `off`), `instructionSize.maxLines` and `instructionSize.maxChars` are under Advanced in
`ravenseat settings`. Off removes both doctor rows, the chat message and the suggestion. It is no weakening: this is advice about cost, not a
guard, and nothing else depends on it.

## Estimated, not measured: the alternatives

- *One long chat.* With Claude Code's default it grows toward its full window before it compacts, and each turn pays
  for the whole history: a main-chat turn cost about 2.4 times a turn with compaction at 300k, in the same model
  (measured above), and quality dropped as the context filled (not measured). With compaction at about 300k a
  turn costs a little more than a queue turn (measured above); what it still costs is your presence, since the work
  moves only while you are in the chat.
- *Many small chats by hand.* The context stays small, and at the same size a new chat costs about what a compaction
  does ([measured above](#measured-compacting-the-orchestrator-against-starting-a-new-chat)), so small chats do not
  cost more in tokens. What they cost is the work around them: a handover by hand each time, the overview spread over many
  chats, and no safe way to run them in parallel (no shared queue, no file ownership, no review step, and merge
  conflicts when chats overlap).

Run `ravenseat cost` in your own project to see where your tokens go.
