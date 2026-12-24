---
name: grill-with-pics
description: >
  Visual design interview: grill the user on UI decisions by displaying labeled
  option pictures directly above the choices each round. Use for
  /grill-with-pics, UI/UX layout or style trade-offs, or whenever seeing visual
  options settles a design decision faster than prose.
---

# grill-with-pics

Interview the user relentlessly through a **visual design tree** until every UI decision is settled. Every visual branch on the **frontier** (decisions whose prerequisites are already locked) gets real pictures to compare and click before moving deeper.

## Ground in the codebase first

Finding _facts_ is your job. Before generating options, inspect existing design tokens, UI specs, screenshots, or components in the workspace so every visual option extends the real product rather than generic wireframes. Dispatch a read-only subagent when exploration spans many files; ask non-dependent frontier questions while it runs.

## Round loop

Work the tree in **rounds**. Keep each round focused (1–3 visual questions, 2–4 contrasting options each) so every picture stays large and scannable.

1. **Isolate one design axis per question.** Options `A`, `B`, `C` (and `D` if needed) vary deliberately along one clear dimension (layout structure, navigation model, visual density, surface mood, or component ergonomics) while holding unrelated details steady.
2. **Produce labeled visual options in parallel.**
   - Use **fast HTML/CSS/SVG → PNG** (or `html_preview`) for structural layouts, chrome density, and exact typography/proportions.
   - Use **image generation**, when the host has it, for mood, art direction, lighting, or creative exploration.
   - Stamp a bold, high-contrast corner badge (`A`, `B`, `C`) and short title on every option image, or assemble a single side-by-side contact sheet at equal scale so differences jump out at a glance.
   - Store round images in the conversation scratch directory (or the user's requested mockup folder) using absolute paths.
3. **Show pictures in the turn itself so the user sees them while choosing.**
   - Output the labeled option images directly in your visible reply (`![Round N — Options A, B, C](/abs/path/roundN.png)`) above the concise lettered choices (`A`, `B`, `C`, with `➡️ Recommended` first), then end your turn so the pictures render fully before the user picks (e.g., `A`, `B`, `C`, or a mix like `A + C`).
   - Ask with the host's popup question tool once the pictures are visible: sent mid-turn (`send_to_user`), shown inside the picker itself, or shown in an earlier completed turn. Without one of these, let the user pick in chat: a popup in the same turn as new pictures hides them until after the user answers.
4. **Recompute the frontier.** Each pick locks a branch and unlocks downstream visual questions (macro shell → screen layout → component ergonomics → micro-states). Push dependent questions to later rounds.

## Completion criterion

The interview ends when the frontier is empty: every macro, screen, and component branch has a settled pick with zero silent assumptions. Summarize the locked visual spec (citing the winning option plates) and wait for explicit user confirmation before implementing or writing final mockups.
