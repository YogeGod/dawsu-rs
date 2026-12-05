# work-scout

Watches how agents work in this repo and drafts skills, scripts, hooks and rule lines that remove repeated steps. Proposals only: nothing is installed without the owner.

## How it runs
1. A `SessionEnd` hook runs `run.mjs`. It returns in under 0.1 s and starts a detached child at most once per 20 h. Track worktrees (`.claude/worktrees/`) never trigger it.
2. The child runs `digest.mjs`. It reads Claude Code transcripts for every `dawsu-rs` project folder since the last run and writes a markdown digest: repeated command signatures, 3-step tool sequences, retry loops, recurring errors, skills and subagents used, and repeated owner requests.
3. If the digest shows at least 50 tool calls, it runs the `work-scout` agent headless: `claude -p` with Opus at medium effort, all hooks off, Read/Grep/Glob plus edits only in the proposals folder, a $3 budget cap and a 30-minute timeout.
4. The agent writes up to 3 files named `<date>-work-scout-<slug>.md` to `E:/Obsidian/Workspace/dawsu-rewrite/agents/context-proposals/` (the owner's default; set `WORK_SCOUT_PROPOSALS_DIR` to use another folder). Each has evidence, savings, risk, a full draft and install steps. The run also posts one line to the Gander board.

State, digests, replies and `runs.log` are in `%LOCALAPPDATA%\dawsu-rs\work-scout\`.

## Commands
- Install (owner, once): `node tools/work-scout/install.mjs`
- Uninstall: `node tools/work-scout/install.mjs --uninstall`
- Run now (skips the 20 h limit): `node tools/work-scout/run.mjs --now`
- Digest only: `node tools/work-scout/digest.mjs --days 7`
- Pause: create the empty file `%LOCALAPPDATA%\dawsu-rs\work-scout\OFF`, or set `WORK_SCOUT_OFF=1`

## Settings (env)
`WORK_SCOUT_HOURS` (20), `WORK_SCOUT_BUDGET_USD` (3), `WORK_SCOUT_PROPOSALS_DIR`, `WORK_SCOUT_STATE_DIR`, `WORK_SCOUT_DRY_RUN=1` (digest only, no agent).

## Cost
About one Opus run a day. The first real run took 6 minutes and stayed under the $3 cap. Unattended runs need a long-lived sign-in (`claude setup-token`), because a normal login expires.
