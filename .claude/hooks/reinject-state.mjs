import { execSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const root = process.env.CLAUDE_PROJECT_DIR || process.cwd();
const lines = ['=== POST-COMPACTION DYNAMIC STATE ==='];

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

process.stdout.write(lines.join('\n') + '\n');
process.exit(0);