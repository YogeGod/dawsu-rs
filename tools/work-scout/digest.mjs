#!/usr/bin/env node
// Work digest for the work-scout agent.
// Reads Claude Code transcripts for this repo (main checkout + worktrees) newer than
// --since (ISO) and prints a compact markdown digest of repeated work patterns:
// command signatures, 3-step tool sequences, retry loops, recurring errors,
// skills/agents used and repeated user requests. Deterministic, read-only, no network.
//
// Usage: node tools/work-scout/digest.mjs [--since 2026-12-01T00:00:00Z] [--days 7]

import { readdirSync, readFileSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const args = process.argv.slice(2);
const arg = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const days = Number(arg('--days') || 7);
const since = arg('--since') ? Date.parse(arg('--since')) : Date.now() - days * 86400000;

const projectsRoot = process.env.WORK_SCOUT_PROJECTS_DIR || join(homedir(), '.claude', 'projects');
const dirs = readdirSync(projectsRoot, { withFileTypes: true })
  .filter((d) => d.isDirectory() && /dawsu-rs/i.test(d.name))
  .map((d) => join(projectsRoot, d.name));

const files = [];
for (const dir of dirs) {
  for (const name of readdirSync(dir)) {
    if (!name.endsWith('.jsonl')) continue;
    const path = join(dir, name);
    if (statSync(path).mtimeMs >= since) files.push(path);
  }
}

const count = (map, key, n = 1) => map.set(key, (map.get(key) || 0) + n);
const commands = new Map();
const sequences = new Map();
const errors = new Map();
const skills = new Map();
const agents = new Map();
const prompts = new Map();
const retries = new Map();
let toolCalls = 0;
let sessions = 0;

// Normalise a shell command to a reusable signature: program + subcommand + flags,
// with paths, numbers, hashes and quoted strings collapsed.
export function signature(cmd) {
  const first = String(cmd).split(/\r?\n/)[0].replace(/^cd\s+\S+\s*(&&|;)\s*/, '');
  return first
    .replace(/"[^"]*"|'[^']*'/g, '<s>')
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 6)
    .map((t) =>
      /^-/.test(t)
        ? t.replace(/=.*/, '=<v>')
        : /[\\/]/.test(t)
          ? '<path>'
          : /^[0-9a-f]{7,40}$/i.test(t) || /^\d+$/.test(t)
            ? '<n>'
            : t,
    )
    .join(' ')
    .slice(0, 120);
}

function toolKey(name, input) {
  if (name === 'Bash' || name === 'PowerShell') return `${name}: ${signature(input?.command || '')}`;
  if (name === 'Skill') return `Skill: ${input?.skill || '?'}`;
  if (name === 'Agent') return `Agent: ${input?.subagent_type || 'general'}`;
  return name;
}

function firstErrorLine(content) {
  const text = Array.isArray(content)
    ? content.map((c) => (typeof c === 'string' ? c : c?.text || '')).join('\n')
    : String(content || '');
  const line = text
    .split(/\r?\n/)
    .map((l) => l.trim())
    .find((l) => /error|failed|panicked|not found|denied|exit code [1-9]/i.test(l));
  return line ? line.replace(/[A-Z]:[\\/][^\s:]+/g, '<path>').replace(/\d+/g, 'N').slice(0, 140) : null;
}

for (const file of files) {
  let raw;
  try {
    raw = readFileSync(file, 'utf8');
  } catch {
    continue;
  }
  sessions += 1;
  const history = [];
  const lastByKey = new Map();
  for (const line of raw.split('\n')) {
    if (!line) continue;
    let ev;
    try {
      ev = JSON.parse(line);
    } catch {
      continue;
    }
    if (ev.timestamp && Date.parse(ev.timestamp) < since) continue;
    if (ev.isSidechain) continue;
    const content = ev.message?.content;
    if (ev.type === 'assistant' && Array.isArray(content)) {
      for (const c of content) {
        if (c?.type !== 'tool_use') continue;
        toolCalls += 1;
        const key = toolKey(c.name, c.input);
        if (c.name === 'Bash' || c.name === 'PowerShell') count(commands, key);
        if (c.name === 'Skill') count(skills, c.input?.skill || '?');
        if (c.name === 'Agent') count(agents, c.input?.subagent_type || 'general');
        history.push(key);
        if (history.length >= 3) count(sequences, history.slice(-3).join('  ->  '));
        // Same signature re-run within 4 calls = a retry loop worth automating away.
        const last = lastByKey.get(key);
        if (last !== undefined && history.length - last <= 4 && key.includes(': ')) count(retries, key);
        lastByKey.set(key, history.length);
      }
    } else if (ev.type === 'user') {
      if (typeof content === 'string') {
        const p = content.trim();
        if (p && !p.startsWith('<') && p.length < 600) {
          count(prompts, p.toLowerCase().replace(/\s+/g, ' ').slice(0, 90));
        }
      } else if (Array.isArray(content)) {
        for (const c of content) {
          if (c?.type === 'tool_result' && c.is_error) {
            const e = firstErrorLine(c.content);
            if (e) count(errors, e);
          }
        }
      }
    }
  }
}

const top = (map, n, min = 2) =>
  [...map.entries()]
    .filter(([, v]) => v >= min)
    .sort((a, b) => b[1] - a[1])
    .slice(0, n)
    .map(([k, v]) => `- ${v}x \`${k.replace(/`/g, "'")}\``)
    .join('\n') || '- (none)';

process.stdout.write(
  [
    `# Work digest (since ${new Date(since).toISOString()})`,
    `Sessions: ${sessions} | tool calls: ${toolCalls} | transcript dirs: ${dirs.length}`,
    '',
    '## Repeated shell command signatures',
    top(commands, 25, 3),
    '',
    '## Repeated 3-step tool sequences',
    top(sequences, 20, 3),
    '',
    '## Retry loops (same signature re-run within 4 calls)',
    top(retries, 15),
    '',
    '## Recurring tool errors',
    top(errors, 15),
    '',
    '## Skills invoked',
    top(skills, 20, 1),
    '',
    '## Subagents spawned',
    top(agents, 20, 1),
    '',
    '## Repeated user requests (first 90 chars)',
    top(prompts, 15),
    '',
  ].join('\n'),
);
