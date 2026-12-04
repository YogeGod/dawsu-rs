#!/usr/bin/env node
// Feeds Ravenseat queue events into Gander's coordination board, so a goose
// pins a post-it on the floor when a track starts, delivers or merges, and an
// open owner question lands in Gander's "Needs you" rail.
//
// Read-only on the queue: it only reads <dataFolder>/queue.json. Its own state
// lives in <dataFolder>/gander-feed-state.json (gitignored with the rest).
//
//   node tools/ravenseat-gander-feed.mjs            poll every 15 s
//   node tools/ravenseat-gander-feed.mjs --once     one tick, then exit
//   node tools/ravenseat-gander-feed.mjs --dry      print instead of posting
//
// Env: GANDER_URL (default http://localhost:3131), GANDER_PROJECT (default
// the repo folder name), FEED_INTERVAL_SEC (default 15).

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const args = new Set(process.argv.slice(2));
const once = args.has('--once');
const dry = args.has('--dry');
const gander = (process.env.GANDER_URL || 'http://localhost:3131').replace(/\/$/, '');
const project = process.env.GANDER_PROJECT || path.basename(root);
const intervalMs = Math.max(5, Number(process.env.FEED_INTERVAL_SEC) || 15) * 1000;

function dataFolder() {
  try {
    const cfg = JSON.parse(fs.readFileSync(path.join(root, 'queue.config.json'), 'utf8'));
    return path.resolve(root, cfg.dataFolder || 'scripts/.queue');
  } catch {
    return path.join(root, 'scripts/.queue');
  }
}

const dir = dataFolder();
const queueFile = path.join(dir, 'queue.json');
const stateFile = path.join(dir, 'gander-feed-state.json');

function readJson(file) {
  try {
    return JSON.parse(fs.readFileSync(file, 'utf8'));
  } catch {
    return null;
  }
}

function writeState(state) {
  const tmp = `${stateFile}.tmp`;
  fs.writeFileSync(tmp, JSON.stringify(state, null, 2));
  fs.renameSync(tmp, stateFile);
}

// What the queue looks like now: task statuses and open owner questions.
function snapshot(q) {
  const tasks = {};
  for (const t of q.tasks || []) tasks[t.id] = { status: t.status, title: t.title || '' };
  const resolved = new Set(Array.isArray(q.resolved) ? q.resolved : Object.keys(q.resolved || {}));
  const open = {};
  for (const [id, qu] of Object.entries(q.question || {})) {
    if (!resolved.has(id)) open[id] = { text: qu.text || '', recommendation: qu.recommendation || '' };
  }
  return { tasks, open };
}

const STATUS_NOTE = {
  running: (id, t) => ['post', `▶ ${id} started: ${t}`],
  review: (id, t) => ['post', `📦 ${id} delivered, in review: ${t}`],
  done: (id, t) => ['finding', `✅ ${id} merged: ${t}`],
};

// Board entries to write for the change from prev to cur.
function diff(prev, cur) {
  const out = [];
  for (const [id, t] of Object.entries(cur.tasks)) {
    const before = prev.tasks[id]?.status;
    if (before === t.status) continue;
    const make = STATUS_NOTE[t.status];
    if (!make) continue;
    const [kind, text] = make(id, t.title);
    out.push({ kind, text, key: `task:${id}:${t.status}` });
  }
  for (const [id, qu] of Object.entries(cur.open)) {
    if (prev.open[id]) continue;
    const rec = qu.recommendation ? ` (recommended: ${qu.recommendation})` : '';
    out.push({ kind: 'escalation', text: `❓ ${id}: ${qu.text}${rec}`, key: `q:${id}` });
  }
  for (const id of Object.keys(prev.open)) {
    if (!cur.open[id]) out.push({ kind: 'resolve', key: `q:${id}` });
  }
  return out;
}

async function call(pathname, body) {
  const res = await fetch(`${gander}${pathname}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(5000),
  });
  if (!res.ok) throw new Error(`${pathname} ${res.status}`);
  return res.json();
}

// Returns true when the event reached Gander (or was printed with --dry).
async function send(ev, state) {
  if (dry) {
    console.log(ev.kind, ev.key, ev.text || '');
    return true;
  }
  try {
    if (ev.kind === 'resolve') {
      const id = state.boardIds[ev.key];
      if (id) await call('/api/board/action', { id, action: 'resolve', agent: 'ravenseat' });
      delete state.boardIds[ev.key];
      return true;
    }
    const type = ev.kind === 'escalation' ? 'escalation' : ev.kind === 'finding' ? 'finding' : 'note';
    const r = await call('/api/board', { project, type, agent: 'ravenseat', text: ev.text.slice(0, 500) });
    if (ev.kind === 'escalation' && r?.entry?.id) state.boardIds[ev.key] = r.entry.id;
    return true;
  } catch (e) {
    console.error(`gander unreachable (${e.message}); will retry`);
    return false;
  }
}

async function tick() {
  const q = readJson(queueFile);
  if (!q) return;
  const cur = snapshot(q);
  const state = readJson(stateFile);
  if (!state) {
    // First run: remember the present without flooding the board.
    writeState({ ...cur, boardIds: {} });
    console.log(`seeded from ${queueFile} (${Object.keys(cur.tasks).length} tasks, ${Object.keys(cur.open).length} open questions)`);
    return;
  }
  state.boardIds ||= {};
  let next = { tasks: { ...state.tasks }, open: { ...state.open } };
  for (const ev of diff(state, cur)) {
    if (!(await send(ev, state))) break; // Gander down: keep the rest for the next tick
    const [kind, id] = ev.key.split(':');
    if (kind === 'task') next.tasks[id] = cur.tasks[id];
    else if (ev.kind === 'resolve') delete next.open[id];
    else next.open[id] = cur.open[id];
  }
  // Statuses with no note (waiting, cancelled ...) are taken over as they are.
  for (const [id, t] of Object.entries(cur.tasks)) if (!STATUS_NOTE[t.status]) next.tasks[id] = t;
  if (!dry) writeState({ ...next, boardIds: state.boardIds });
}

if (once) {
  await tick();
} else {
  console.log(`ravenseat -> gander feed: ${queueFile} -> ${gander} (project ${project}), every ${intervalMs / 1000} s`);
  for (;;) {
    try {
      await tick();
    } catch (e) {
      console.error(`tick failed: ${e.message}`);
    }
    await new Promise((r) => setTimeout(r, intervalMs));
  }
}
