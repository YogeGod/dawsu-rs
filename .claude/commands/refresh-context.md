---
description: Reload project context (git state, active roadmap slice, branch plan docs, now.md open items) mid-session
allowed-tools: Bash(node:*)
---

Current project context, freshly read:

!`node .claude/hooks/reinject-state.mjs`

Treat this as the up-to-date project state; it replaces any earlier session-context block. Reply with one line naming the active slice, nothing else.
