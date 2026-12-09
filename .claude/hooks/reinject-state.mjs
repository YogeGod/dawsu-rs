import { execSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const root = process.env.CLAUDE_PROJECT_DIR || process.cwd();
const lines = ['=== SESSION CONTEXT (auto, .claude/hooks/reinject-state.mjs) ==='];

try {
  const branch = execSync('git branch --show-current', { cwd: root, encoding: 'utf8' }).trim();
  const status = execSync('git status --short', { cwd: root, encoding: 'utf8' }).trim();
  const log = execSync('git log --oneline -5', { cwd: root, encoding: 'utf8' }).trim();
  lines.push(`Branch: ${branch}`, `Recent commits:\n${log}`, `Working tree:\n${status || '(clean)'}`);
} catch {
  lines.push('Git state unavailable.');
}

// Plan docs this branch touched (paths only; read one when needed).
try {
  const plans = execSync('git diff --name-only main...HEAD -- docs/plans', { cwd: root, encoding: 'utf8' }).trim();
  if (plans) lines.push(`Plan docs changed on this branch:\n${plans}`);
} catch {
  // no main ref (fresh clone, detached CI): skip
}

// Open items of the active sprint from the design vault (set DAWSU_VAULT locally; skipped when unset).
const vault = (process.env.DAWSU_VAULT || '').trim();
if (vault) {
  const nowPath = join(vault, 'now.md');
  let text = '';
  try {
    if (existsSync(nowPath)) text = readFileSync(nowPath, 'utf8');
  } catch {
    lines.push(`Warning: could not read ${nowPath}.`);
  }
  // Open runs to the next "## " heading, or to the end of the file when it is the last section.
  const open = text.match(/^## Open\r?\n([\s\S]*?)(?=^## |(?![\s\S]))/m)?.[1] ?? '';
  const items = open.split(/\r?\n/).filter((l) => /^###|^- \[ \]/.test(l));
  const MAX = 40;
  if (items.length) {
    lines.push(`Active sprint (${nowPath}, Open):\n${items.slice(0, MAX).join('\n')}`);
    if (items.length > MAX) lines.push(`(${items.length - MAX} more open lines in now.md)`);
  }
}

process.stdout.write(lines.join('\n') + '\n');
process.exit(0);
