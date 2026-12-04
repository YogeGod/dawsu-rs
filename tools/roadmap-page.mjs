#!/usr/bin/env node
// Builds a one-page visual roadmap ("Road to v2.0") for the owner from
// roadmap-tasks.json and the Ravenseat queue. Plain words, osu! colours.
//
//   node tools/roadmap-page.mjs <out.html>
//
// Read-only on both sources. Re-run after a merge and republish the page.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const out = process.argv[2];
if (!out) {
  console.error('usage: node tools/roadmap-page.mjs <out.html>');
  process.exit(2);
}

const roadmap = JSON.parse(fs.readFileSync(path.join(root, 'roadmap-tasks.json'), 'utf8'));
let queue = { tasks: [] };
try {
  queue = JSON.parse(fs.readFileSync(path.join(root, 'scripts/.queue/queue.json'), 'utf8'));
} catch {}

// Stage names and what each stage gives the mapper. Colours follow osu!'s
// star-rating spread, easiest to hardest.
const STAGES = [
  { name: 'Warm-up', diff: 'Easy', color: '#4fc0ff', gives: 'Checked what the app already does before starting.' },
  { name: 'Fix the basics', diff: 'Normal', color: '#7cff4f', gives: 'Hitsounds on time, no AI hit placing, plugin windows behave.' },
  { name: 'Cleaner workspace', diff: 'Hard', color: '#f6f05c', gives: 'Less clutter, loop region on the ruler, edit many lanes at once, smooth timeline.' },
  { name: 'Whole-mapset work', diff: 'Insane', color: '#ff4e6f', gives: 'See every diff at once, copy to all diffs with an honest report, volume curves that become clean green lines.' },
  { name: 'Drum kits & MIDI', diff: 'Expert', color: '#c645b8', gives: 'Bounce a drum plugin into proper osu! samples, smart custom-index packing, Cubase drum maps.' },
  { name: 'Ranking checks & v2.0', diff: 'Expert+', color: '#6563de', gives: 'Built-in RC / Mapset Verifier checks, stable + lazer round-trip proof, the v2.0 release.' },
];

// Plain names for each big step (roadmap slice).
const PLAIN = {
  'P0-01': 'Check where the app stands',
  'P1-01': 'Remove AI drum detection (RC rule); keep stems as a listening aid',
  'P1-02': 'Hitsounds play at 0 ms, no drift after seeking',
  'P1-03': 'Keysound plugins play and retrigger cleanly',
  'P1-04': 'Plugin windows stop covering osu!',
  'P1-05': 'Fix the worst alpha bugs and first-run help',
  'P2-01': 'First-frame drawing, drumstick cursor, bookmarks',
  'P2-01b': 'Play controls centred in the top bar',
  'P2-02': 'Tidy workspace: side panel closed, fewer buttons',
  'P2-03': 'Loop region on the ruler, plays seamlessly',
  'P2-04': 'Select many lanes, edit them together',
  'P2-05': 'Smooth timeline at 144 FPS',
  'P3-01': 'Copy to all diffs with a clear "what landed where" report',
  'P3-02': 'Mapset overview: every diff as a row, star colours',
  'P3-03': 'Spot hits that are missing or orphaned between diffs',
  'P3-04': 'Solo one diff while listening; click song sections',
  'P3-05': 'Draw volume curves; the app writes the fewest green lines',
  'P4-01': 'Bounce a drum plugin into osu! samples by velocity, ghost notes lane',
  'P4-02': 'Pack sounds into custom indices without clashes',
  'P4-03': 'Drum map editing and Cubase drum map import',
  'P4-04': 'Quantize, overlap and controller lanes (non-destructive)',
  'P5-01': 'Live RC and Mapset Verifier checks, backup trash',
  'P5-02': 'Proof that saves work the same in stable and lazer',
  'P5-03': 'Automatic screenshot tests for the whole UI',
  'P5-04': 'Final polish and the v2.0 release',
};

// Plain words for queue job status.
const JOB = {
  done: { label: 'done', cls: 'done' },
  review: { label: 'being checked', cls: 'check' },
  running: { label: 'being made', cls: 'now' },
  waiting: { label: 'waiting its turn', cls: 'wait' },
  proposed: { label: 'idea, not approved', cls: 'wait' },
};

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const tidy = (t) => t.replace(/^P\d-\d+b?\s+S?\w*:\s*/, '').replace(/^P\d-\d+b?\s+/, '');

const steps = roadmap.tasks;
const doneSteps = steps.filter((t) => t.passes).length;
const current = steps.find((t) => !t.passes);
const currentStage = current ? current.phase : STAGES.length - 1;

function jobsFor(stepId) {
  // Queue job ids look like R-P3-05-S1a or R-P3-02b-SCR-1a.
  const re = new RegExp(`^R-${stepId.replace(/[-]/g, '-')}(b)?-`);
  return (queue.tasks || []).filter((j) => re.test(j.id) && j.status !== 'cancelled');
}

function stepState(t) {
  if (t.passes) return 'done';
  const jobs = jobsFor(t.id);
  if (jobs.some((j) => j.status === 'done' || j.status === 'running' || j.status === 'review')) return 'now';
  return 'next';
}

function stepHtml(t, stage) {
  const state = stepState(t);
  const jobs = jobsFor(t.id);
  const doneJobs = jobs.filter((j) => j.status === 'done').length;
  const mark = state === 'done' ? '✓' : state === 'now' ? '●' : '○';
  let jobHtml = '';
  if (jobs.length && !t.passes) {
    const dots = jobs
      .map((j) => {
        const s = JOB[j.status] || JOB.waiting;
        return `<li class="job ${s.cls}"><span class="dot" aria-hidden="true"></span><span class="jt">${esc(tidy(j.title))}</span><span class="js">${s.label}</span></li>`;
      })
      .join('');
    jobHtml = `<details class="jobs"${state === 'now' ? ' open' : ''}><summary>${doneJobs} of ${jobs.length} small jobs done</summary><ul>${dots}</ul></details>`;
  }
  return `<li class="step ${state}"><span class="mark" aria-hidden="true">${mark}</span><div class="sbody"><div class="stitle">${esc(PLAIN[t.id] || t.title)}</div>${jobHtml}</div></li>`;
}

const stageCards = STAGES.map((s, i) => {
  const mine = steps.filter((t) => t.phase === i);
  const d = mine.filter((t) => t.passes).length;
  const state = d === mine.length ? 'cleared' : i === currentStage ? 'playing' : 'locked';
  const badge = state === 'cleared' ? 'Cleared' : state === 'playing' ? 'Now playing' : 'Coming up';
  return `<section class="stage ${state}" style="--diff:${s.color}" id="stage-${i}">
  <header><span class="diffdot" aria-hidden="true"></span><div><div class="eyebrow">Stage ${i} · ${s.diff}</div><h2>${esc(s.name)}</h2></div><span class="badge">${badge}</span></header>
  <p class="gives">${esc(s.gives)}</p>
  <div class="bar"><span style="width:${mine.length ? (100 * d) / mine.length : 0}%"></span></div>
  <div class="count">${d} of ${mine.length} big steps done</div>
  <ul class="steps">${mine.map((t) => stepHtml(t, s)).join('')}</ul>
</section>`;
}).join('\n');

const path6 = STAGES.map((s, i) => {
  const mine = steps.filter((t) => t.phase === i);
  const d = mine.filter((t) => t.passes).length;
  const st = d === mine.length ? 'cleared' : i === currentStage ? 'playing' : 'locked';
  return `<a class="node ${st}" href="#stage-${i}" style="--diff:${s.color}"><span class="circle">${st === 'cleared' ? '✓' : i}</span><span class="nlabel">${esc(s.name)}</span></a>`;
}).join('<span class="link" aria-hidden="true"></span>');

const activeJobs = (queue.tasks || []).filter((j) => j.status === 'running' || j.status === 'review');
const nowList = activeJobs.length
  ? activeJobs.map((j) => `<li><b>${esc(tidy(j.title))}</b> — ${(JOB[j.status] || JOB.waiting).label}</li>`).join('')
  : '<li>Nothing is being made right now.</li>';

const stamp = new Date().toISOString().slice(0, 16).replace('T', ' ');
const pct = Math.round((100 * doneSteps) / steps.length);

const html = `<title>Road to dawsu v2.0</title>
<meta name="claude:viewport-fit-sides" content="cover">
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Exo+2:wght@500;700;800&family=Inter:wght@400;500;600&display=swap">
<style>
/* Layout: a play-path of six stages (osu! difficulty colours), then one card per stage, current stage open. */
:root{--bg:#f4f3f8;--panel:#ffffff;--fg:#1d1b2a;--muted:#5d5a72;--line:#dcd9e8;--accent:#ff66aa;
--done:#2e9e5b;--now:#ff66aa;--wait:#9a97ad;--display:'Exo 2',Inter,system-ui,sans-serif;--body:Inter,system-ui,sans-serif}
@media (prefers-color-scheme:dark){:root:not([data-theme="light"]){--bg:#17151f;--panel:#221f2e;--fg:#ecebf5;--muted:#a7a3bd;--line:#353148;--accent:#ff66aa;--done:#5fd38d;--now:#ff7bb8;--wait:#77738c;color-scheme:dark}}
:root[data-theme="dark"]{--bg:#17151f;--panel:#221f2e;--fg:#ecebf5;--muted:#a7a3bd;--line:#353148;--accent:#ff66aa;--done:#5fd38d;--now:#ff7bb8;--wait:#77738c;color-scheme:dark}
body{background:var(--bg);color:var(--fg);font-family:var(--body);line-height:1.5}
.wrap{max-width:980px;margin:0 auto;padding-block:28px 48px;padding-left:max(16px,env(safe-area-inset-left,0px));padding-right:max(16px,env(safe-area-inset-right,0px));display:grid;gap:22px}
h1,h2{font-family:var(--display);margin:0;text-wrap:balance}
h1{font-size:clamp(1.8rem,4vw,2.6rem);font-weight:800}
.sub{color:var(--muted);margin:4px 0 0}
.total{display:grid;gap:6px}
.total .bar{height:14px}
.total .count{font-variant-numeric:tabular-nums}
.bar{height:8px;border-radius:99px;background:var(--line);overflow:hidden}
.bar span{display:block;height:100%;background:linear-gradient(90deg,var(--accent),var(--diff,var(--accent)));border-radius:99px}
.path{display:flex;align-items:flex-start;overflow-x:auto;padding:6px 2px 4px}
.node{display:grid;justify-items:center;gap:6px;text-decoration:none;color:var(--fg);flex:0 0 auto;width:92px;text-align:center}
.node:focus-visible{outline:2px solid var(--accent);outline-offset:4px;border-radius:8px}
.circle{width:44px;height:44px;border-radius:50%;display:grid;place-items:center;font-family:var(--display);font-weight:800;border:4px solid var(--diff);background:var(--panel)}
.node.cleared .circle{background:var(--diff);color:#1d1b2a}
.node.playing .circle{box-shadow:0 0 0 5px color-mix(in srgb,var(--diff) 35%,transparent);animation:pulse 1.6s ease-in-out infinite}
.node.locked{opacity:.6}
.nlabel{font-size:.8rem;line-height:1.25}
.link{flex:1 0 18px;height:4px;background:var(--line);margin-top:20px;border-radius:2px}
@keyframes pulse{50%{box-shadow:0 0 0 9px color-mix(in srgb,var(--diff) 15%,transparent)}}
@media (prefers-reduced-motion:reduce){.node.playing .circle{animation:none}}
.now{background:var(--panel);border:1px solid var(--line);border-radius:12px;padding:14px 18px}
.now h2{font-size:1.1rem}
.now ul{margin:8px 0 0;padding-left:20px}
.stages{display:grid;gap:14px}
.stage{background:var(--panel);border:1px solid var(--line);border-left:6px solid var(--diff);border-radius:12px;padding:16px 18px;display:grid;gap:8px;min-width:0}
.stage header{display:flex;align-items:center;gap:12px}
.stage header>div{flex:1;min-width:0}
.diffdot{width:14px;height:14px;border-radius:50%;background:var(--diff);flex:0 0 auto}
.eyebrow{font-size:.75rem;letter-spacing:.06em;text-transform:uppercase;color:var(--muted)}
.stage h2{font-size:1.3rem}
.badge{font-size:.8rem;font-weight:600;padding:3px 10px;border-radius:99px;border:1px solid var(--line);white-space:nowrap}
.stage.cleared .badge{color:var(--done);border-color:var(--done)}
.stage.playing .badge{color:var(--now);border-color:var(--now)}
.stage.locked{opacity:.78}
.gives{margin:0;color:var(--muted)}
.count{font-size:.85rem;color:var(--muted)}
.steps{list-style:none;margin:4px 0 0;padding:0;display:grid;gap:6px}
.step{display:flex;gap:10px;align-items:flex-start}
.mark{width:22px;flex:0 0 auto;text-align:center;font-weight:700}
.step.done .mark{color:var(--done)}
.step.now .mark{color:var(--now)}
.step.next .mark{color:var(--wait)}
.step.done .stitle{color:var(--muted)}
.step.now .stitle{font-weight:600}
.sbody{min-width:0;flex:1}
.jobs summary{cursor:pointer;font-size:.85rem;color:var(--muted);margin-top:2px}
.jobs ul{list-style:none;padding:6px 0 4px;margin:0;display:grid;gap:4px}
.job{display:grid;grid-template-columns:12px 1fr auto;gap:8px;align-items:center;font-size:.88rem}
.job .dot{width:10px;height:10px;border-radius:50%;background:var(--wait)}
.job.done .dot{background:var(--done)}.job.check .dot{background:#f0a020}.job.now .dot{background:var(--now)}
.job.done .jt{color:var(--muted)}
.js{color:var(--muted);font-size:.8rem;white-space:nowrap}
.key{display:flex;flex-wrap:wrap;gap:14px;font-size:.85rem;color:var(--muted)}
.key span{display:inline-flex;align-items:center;gap:6px}
.key i{width:10px;height:10px;border-radius:50%;display:inline-block}
@media (max-width:520px){.job{grid-template-columns:12px 1fr}.js{grid-column:2}}
</style>
<div class="wrap">
  <div>
    <h1>Road to dawsu v2.0</h1>
    <p class="sub">Six stages, easiest to hardest, like a mapset spread. Updated ${esc(stamp)}.</p>
  </div>
  <div class="total">
    <div class="bar" style="--diff:#6563de"><span style="width:${pct}%"></span></div>
    <div class="count">${doneSteps} of ${steps.length} big steps done (${pct}%). Now in stage ${currentStage}: ${esc(STAGES[currentStage].name)}.</div>
  </div>
  <nav class="path" aria-label="Stages">${path6}</nav>
  <div class="now">
    <h2>Right now</h2>
    <ul>${nowList}</ul>
  </div>
  <div class="key"><span><i style="background:var(--done)"></i>done</span><span><i style="background:#f0a020"></i>being checked</span><span><i style="background:var(--now)"></i>being made</span><span><i style="background:var(--wait)"></i>waiting its turn</span></div>
  <div class="stages">
${stageCards}
  </div>
</div>
`;

fs.writeFileSync(out, html);
console.log(`wrote ${out}: ${doneSteps}/${steps.length} steps, stage ${currentStage}`);
