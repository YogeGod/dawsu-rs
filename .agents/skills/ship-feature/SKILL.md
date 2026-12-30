---
name: ship-feature
description: Plan, build or check one dawsu! feature across sessions using an approved handoff plan.
argument-hint: "plan <feature or tracker item> | build | check"
disable-model-invocation: true
---

# Ship a dawsu! feature

Run one phase per session under [AGENTS.md](../../../AGENTS.md). Use `/ship-feature plan <feature or tracker item>`, `/ship-feature build` or `/ship-feature check`. Without a phase, use `.handoff/PLAN.md` to choose the next step.

| Plan status | Next step |
| --- | --- |
| No plan | Plan |
| **approved, ready for build** | Build |
| **built, ready for check** | Check |
| **checked, ready for the user** | Return the recorded results |

Resolve missing approval or a mismatch between the requested phase and recorded status before advancing.

## Plan

1. Read the tracker item, accepted design, [design guide](../../../docs/DESIGN.md) and [feature coverage](../../../docs/FEATURE-COVERAGE.md). Use `AGENTS.local.md` if present to locate the tracker. Identify the checkout, branch, base commit and starting Git status.
2. Resolve open decisions with a small reproduction or prototype where useful. Present the goal, files, observable finish criteria and checks. Obtain approval unless the same plan is already approved.
3. Use the approved checkout. If the plan requires a new worktree, start it at the recorded base after approval. Prepare any corpus inputs using [verify-dawsu](../verify-dawsu/SKILL.md).
4. In the [ignored handoff directory](../../../.gitignore), write `.handoff/PLAN.md` with **approved, ready for build**. Record the checkout details, approved scope, finish criteria, verification commands and decisions with source links. Leave sections for the build log, results and manual checks. Point `.handoff/HANDOFF.md` at the plan and end the session.

## Build

Confirm the approved status, branch and base against the plan. Read the named files, implement the approved change and log the work. If a new design decision is needed, record the question and return to planning. Run the planned quick checks and record their results. When they pass, set **built, ready for check** and hand back the plan path.

## Check

1. In a fresh session compare the built change with the recorded base and starting status. Include staged, unstaged and new files in scope.
2. Apply [scope-reviewer](../../agents/scope-reviewer.md) to the goal and diff. For map loading, saving, compiling, decompiling or Copy, also apply [format-guardian](../../agents/format-guardian.md). Run [verify-dawsu](../verify-dawsu/SKILL.md).
3. Fix in-scope findings and rerun affected checks. Return to planning for new design decisions. Record commands, counts, results and outstanding manual checks.
4. Once the finish criteria are met, update the tracker and affected feature coverage. Set **checked, ready for the user** and present the results. Wait for explicit Git delivery instructions. If asked to commit, include the design's vault revision when applicable.
