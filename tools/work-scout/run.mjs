#!/usr/bin/env node
// work-scout trigger + runner.
//
// Hook mode (default): wired as a SessionEnd hook. Checks guards, then starts a detached
// child (`--child`) and exits 0 at once so session shutdown never waits.
// Child mode: writes the transcript digest, runs the work-scout agent headless, logs result.
// Manual: `node tools/work-scout/run.mjs --now` runs the child in the foreground, skipping
// the once-a-day limit (kill switch still applies).
//
// Guards: env WORK_SCOUT_CHILD (no recursion), session inside .claude/worktrees (skip tracks),
// kill switch file <state>/OFF or env WORK_SCOUT_OFF=1, lock file, once per WORK_SCOUT_HOURS (20).
// State, digests and logs live in %LOCALAPPDATA%\dawsu-rs\work-scout (never in the repo).

import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync, appendFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, '..', '..');
const base = process.env.LOCALAPPDATA || join(homedir(), '.local', 'share');
const state = process.env.WORK_SCOUT_STATE_DIR || join(base, 'dawsu-rs', 'work-scout');
const proposals = process.env.WORK_SCOUT_PROPOSALS_DIR || 'E:/Obsidian/Workspace/dawsu-rewrite/agents/context-proposals';
const hours = Number(process.env.WORK_SCOUT_HOURS || 20);
const lastRunFile = join(state, 'last-run.txt');
const lockFile = join(state, 'lock');
const logFile = join(state, 'runs.log');
const mode = process.argv.includes('--child') ? 'child' : process.argv.includes('--now') ? 'now' : 'hook';

mkdirSync(state, { recursive: true });
const log = (msg) => appendFileSync(logFile, `${new Date().toISOString()} [${mode}] ${msg}\n`);
const readLastRun = () => {
  try {
    return Date.parse(readFileSync(lastRunFile, 'utf8').trim()) || 0;
  } catch {
    return 0;
  }
};

function skipReason() {
  if (process.env.WORK_SCOUT_CHILD) return 'inside a work-scout child';
  if (process.env.WORK_SCOUT_OFF === '1' || existsSync(join(state, 'OFF'))) return 'kill switch on';
  if (existsSync(lockFile)) {
    // A lock older than 2 h is from a crashed run.
    if (Date.now() - statSync(lockFile).mtimeMs < 2 * 3600000) return 'already running';
    rmSync(lockFile, { force: true });
  }
  return null;
}

if (mode === 'hook') {
  let payload = {};
  try {
    let raw = readFileSync(0, 'utf8');
    if (raw.charCodeAt(0) === 0xfeff) raw = raw.slice(1);
    if (raw.trim()) payload = JSON.parse(raw);
  } catch {
    // Bad or missing stdin: still fine, fall through to the guards.
  }
  const inWorktree = [payload.cwd, process.env.CLAUDE_PROJECT_DIR, process.cwd()]
    .filter(Boolean)
    .some((p) => /\/\.claude\/worktrees\//i.test(`${String(p).replace(/\\/g, '/')}/`));
  const reason = inWorktree
    ? 'track worktree session'
    : skipReason() || (Date.now() - readLastRun() < hours * 3600000 ? `ran within ${hours} h` : null);
  if (reason) {
    process.exit(0);
  }
  const child = spawn(process.execPath, [fileURLToPath(import.meta.url), '--child'], {
    cwd: repo,
    detached: true,
    stdio: 'ignore',
    windowsHide: true,
    env: { ...process.env, WORK_SCOUT_CHILD: '' },
  });
  child.unref();
  log(`started child pid ${child.pid}`);
  process.exit(0);
}

// child / now
const reason = skipReason();
if (reason) {
  log(`skip: ${reason}`);
  process.exit(0);
}
writeFileSync(lockFile, String(process.pid));
try {
  const since = new Date(readLastRun() || Date.now() - 7 * 86400000).toISOString();
  const day = new Date().toISOString().slice(0, 10);
  const digest = spawnSync(process.execPath, [join(here, 'digest.mjs'), '--since', since], {
    cwd: repo,
    encoding: 'utf8',
    maxBuffer: 16 * 1024 * 1024,
  });
  if (digest.status !== 0) throw new Error(`digest failed: ${digest.stderr}`);
  const digestPath = join(state, `digest-${day}.md`);
  writeFileSync(digestPath, digest.stdout);
  const calls = Number(/tool calls: (\d+)/.exec(digest.stdout)?.[1] || 0);
  // Record the run before the agent starts so a crash cannot cause a retry storm.
  writeFileSync(lastRunFile, new Date().toISOString());
  if (calls < 50) {
    log(`skip agent: only ${calls} tool calls since ${since}`);
  } else if (process.env.WORK_SCOUT_DRY_RUN === '1') {
    log(`dry run: digest ${digestPath} (${calls} calls); agent not started`);
  } else {
    mkdirSync(proposals, { recursive: true });
    const before = new Set(readdirSync(proposals));
    const prompt = [
      `Digest file: ${digestPath}`,
      `Proposals folder: ${proposals}`,
      `Today: ${day}. Read the digest, follow your instructions, write at most 3 proposals.`,
    ].join('\n');
    const fwd = (p) => p.replace(/\\/g, '/');
    // Define the agent inline from the checked-in file so the run works without .claude/agents.
    const agentMd = readFileSync(join(here, 'work-scout.agent.md'), 'utf8').replace(/\r\n/g, '\n');
    const [, front = '', body = agentMd] = /^---\n([\s\S]*?)\n---\n([\s\S]*)$/.exec(agentMd) || [];
    const description = /^description:\s*(.+)$/m.exec(front)?.[1] || 'work-scout';
    const agents = JSON.stringify({ 'work-scout': { description, prompt: body, tools: ['Read', 'Grep', 'Glob', 'Write'] } });
    const result = spawnSync(
      process.env.WORK_SCOUT_CLAUDE || 'claude',
      [
        '-p', prompt,
        '--agents', agents,
        '--agent', 'work-scout',
        '--model', 'opus',
        '--effort', 'medium',
        '--permission-mode', 'dontAsk',
        '--allowedTools', `Read Grep Glob Edit(//${fwd(proposals).replace(/^\/+/, '')}/**)`,
        '--add-dir', fwd(proposals), fwd(state),
        '--settings', JSON.stringify({ disableAllHooks: true }),
        '--no-session-persistence',
        '--max-budget-usd', process.env.WORK_SCOUT_BUDGET_USD || '3',
      ],
      {
        cwd: repo,
        encoding: 'utf8',
        timeout: 30 * 60000,
        windowsHide: true,
        maxBuffer: 16 * 1024 * 1024,
        env: { ...process.env, WORK_SCOUT_CHILD: '1' },
      },
    );
    const added = readdirSync(proposals).filter((f) => !before.has(f));
    writeFileSync(join(state, `reply-${day}.md`), `${result.stdout || ''}\n${result.stderr || ''}`);
    log(`agent exit ${result.status}${result.error ? ` (${result.error.message})` : ''}; new proposals: ${added.join(', ') || 'none'}`);
    const board = join(homedir(), '.claude/plugins/cache/gander/gander/0.1.0/scripts/board.js');
    if (added.length && existsSync(board)) {
      spawnSync(process.execPath, [board, 'find', '--project', 'dawsu-rs', '--agent', 'work-scout', '--text',
        `work-scout drafted ${added.length} automation proposal(s) in ${proposals}: ${added.join(', ')}`], { windowsHide: true });
    }
  }
} catch (err) {
  log(`error: ${err.message}`);
} finally {
  rmSync(lockFile, { force: true });
}
