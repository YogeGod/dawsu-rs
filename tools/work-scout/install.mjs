#!/usr/bin/env node
// One-time install for work-scout (run by the owner; agents may not write .claude/ files).
// 1. Copies work-scout.agent.md to .claude/agents/work-scout.md.
// 2. Adds a SessionEnd hook running tools/work-scout/run.mjs to .claude/settings.json.
// Idempotent: running it again changes nothing. `--uninstall` reverses both steps.

import { copyFileSync, existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, '..', '..');
const agentDst = join(repo, '.claude', 'agents', 'work-scout.md');
const settingsPath = join(repo, '.claude', 'settings.json');
const hookArg = '${CLAUDE_PROJECT_DIR}/tools/work-scout/run.mjs';
const uninstall = process.argv.includes('--uninstall');

const settings = JSON.parse(readFileSync(settingsPath, 'utf8'));
settings.hooks ??= {};
const groups = (settings.hooks.SessionEnd ??= []);
const isOurs = (g) => g.hooks?.some((h) => h.args?.includes(hookArg));

if (uninstall) {
  settings.hooks.SessionEnd = groups.filter((g) => !isOurs(g));
  if (!settings.hooks.SessionEnd.length) delete settings.hooks.SessionEnd;
  rmSync(agentDst, { force: true });
  console.log('work-scout removed (agent file + SessionEnd hook).');
} else {
  copyFileSync(join(here, 'work-scout.agent.md'), agentDst);
  if (!groups.some(isOurs)) {
    groups.push({ hooks: [{ type: 'command', command: 'node', args: [hookArg], timeout: 10 }] });
  }
  console.log(`work-scout installed: ${agentDst} + SessionEnd hook in ${settingsPath}`);
}
writeFileSync(settingsPath, `${JSON.stringify(settings, null, 2)}\n`);
if (!existsSync(agentDst) && !uninstall) process.exit(1);
