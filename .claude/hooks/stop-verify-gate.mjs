import { execSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

let payload = {};
try {
  let raw = readFileSync(0, 'utf8');
  if (raw.charCodeAt(0) === 0xfeff) raw = raw.slice(1);
  if (raw.trim()) payload = JSON.parse(raw);
} catch {
  process.exit(0);
}

if (payload.stop_hook_active === true) {
  process.exit(0);
}

const cwd = payload.cwd || process.env.CLAUDE_PROJECT_DIR || process.cwd();

let changed = '';
try {
  changed = execSync('git status --porcelain', { cwd, encoding: 'utf8' }).trim();
} catch {
  process.exit(0);
}

const touchedRust = changed.split(/\r?\n/).some((line) => /\.rs$|Cargo\.toml$/.test(line));
if (touchedRust) {
  try {
    execSync('cargo check --workspace --tests --message-format=short', {
      cwd,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
      timeout: 150000,
    });
  } catch (err) {
    const out = `${err.stdout || ''}\n${err.stderr || ''}`.split(/\r?\n/).slice(0, 45).join('\n');
    process.stdout.write(
      JSON.stringify({
        decision: 'block',
        reason: `Uncommitted Rust changes fail workspace cargo check. Fix errors and complete slice commit before stopping:\n${out}`,
      })
    );
    process.exit(0);
  }
}

if (/roadmap-tasks\.json/.test(changed)) {
  try {
    JSON.parse(readFileSync(join(cwd, 'roadmap-tasks.json'), 'utf8'));
  } catch (err) {
    process.stdout.write(
      JSON.stringify({
        decision: 'block',
        reason: `roadmap-tasks.json is invalid JSON (${err.message}). Repair it before finishing.`,
      })
    );
    process.exit(0);
  }
}

process.exit(0);