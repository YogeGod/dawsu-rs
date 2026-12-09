---
description: Reload project context (git state, branch plan docs, and vault open items) mid-session
allowed-tools: Bash(node:*)
---

Current project context, freshly read:

!`node .claude/hooks/reinject-state.mjs`

Treat this as the up-to-date project state; it replaces any earlier session-context block. Reply with one line summarizing the active branch and open focus, nothing else.
