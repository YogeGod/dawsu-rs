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

const progressPath = join(root, 'claude-progress.txt');
if (existsSync(progressPath)) {
  const tail = readFileSync(progressPath, 'utf8').split(/\r?\n/).slice(-35).join('\n');
  lines.push(`Last progress ledger entries:\n${tail}`);
}

const tasksPath = join(root, 'roadmap-tasks.json');
if (existsSync(tasksPath)) {
  try {
    const data = JSON.parse(readFileSync(tasksPath, 'utf8'));
    const next = (data.tasks || []).find((t) => !t.passes);
    if (next) lines.push(`Active/Next incomplete slice: ${next.id} — ${next.title}`);
  } catch {
    lines.push('Warning: roadmap-tasks.json failed to parse!');
  }
}

// Plan docs this branch touched (paths only; Claude reads one when needed).
try {
  const plans = execSync('git diff --name-only main...HEAD -- docs/plans', { cwd: root, encoding: 'utf8' }).trim();
  if (plans) lines.push(`Plan docs changed on this branch:\n${plans}`);
} catch {
  // no main ref (fresh clone, detached CI): skip
}

// Open items of the active sprint from the design vault (machine-local; skipped when absent).
const vault = process.env.DAWSU_VAULT || 'E:/Obsidian/Workspace/dawsu-rewrite';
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

process.stdout.write(lines.join('\n') + '\n');
process.exit(0);