#!/usr/bin/env node
// The live code map: a page with every code file of origin/main as a box, which shows at once
// where an agent changes a file in any worktree of this repo.
//
// Usage: node tools/code-map/server.mjs [--port 7270] [--audit file] [--open]
//
// It only reads. It never writes in the repo, never fetches and never takes a git lock.

import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync, watch } from "node:fs";
import { createServer } from "node:http";
import { dirname, join, posix, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual, parseArgs } from "node:util";
import { followLogs, realLogs, refreshPaths, REMEMBER_MS, SOURCE, sourceOf } from "./activity.mjs";

const here = dirname(fileURLToPath(import.meta.url));

const EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const GONE = "deleted";
const pathKey = path => process.platform === "win32" ? path.toLowerCase() : path;
// The original controls and theme moved to dawsu-ui. Their new desktop wrappers are separate files.
const MOVES = [
  ...["colour", "controls", "fit", "theme", "volume_bubble"].map(name =>
    [`apps/native/src/${name}.rs`, `crates/dawsu-ui/src/${name}.rs`, false]),
  ["apps/native", "apps/gui", true],
  ["apps/ui-workbench", "tests/ui-workbench", true],
  ["tests/ui-workbench/tests/unit", "tests/ui-workbench/unit", true],
  ...["", "/architecture.rs", "/busy_guard.rs"].map(suffix =>
    ["crates/dawsu-test-support/tests" + suffix, "tests/architecture" + suffix, false]),
].flatMap(([a, b, subtree]) => [[a, b, subtree], [b, a, subtree]]);

// Worktrees on either side of the root test move may be open together.
function movesFor(files) {
  const moves = [...MOVES];
  const owners = new Set();
  for (const { path } of files) {
    const owner = path.match(/^(?:tests\/)?((?:apps|crates)\/[^/]+)\//)?.[1];
    if (owner) owners.add(owner);
    const tool = path.match(/^(?:tests\/)?(tools\/(?:.*\/)?(?:[^/]+\.test\.mjs|test_[^/]+\.py))$/)?.[1];
    if (tool) {
      const name = tool.replace("tools/report-relay/test/", "tools/report-relay/");
      const old = name.replace("tools/report-relay/", "tools/report-relay/test/");
      moves.push([old, "tests/" + name, false], ["tests/" + name, old, false]);
    }
  }
  for (const owner of owners) moves.push([`${owner}/tests`, `tests/${owner}`, true], [`tests/${owner}`, `${owner}/tests`, true]);
  return moves;
}

// Git leaves one of these behind when it stops with changed files in the folder.
const MARKERS = ["MERGE_HEAD", "AUTO_MERGE", "CHERRY_PICK_HEAD", "REVERT_HEAD", "REBASE_HEAD", "SQUASH_MSG"];

const CODE = /\.(rs|c|cc|cpp|h|hpp|cs|js|mjs|cjs|ts|tsx|jsx|svelte|html|css|wgsl|py|ps1|psm1|sh|bat|cmd|iss)$|(^|\/)pre-commit$/i;
const TEST = new RegExp([
  String.raw`(^|/)(tests?|smoke_tests|mockups)/`,
  String.raw`^crates/dawsu-test-support/`,
  String.raw`(^|[/_.-])tests?\.[^/.]+$`,
  String.raw`(^|/)(tests_[^/]*\.rs|test_[^/]*\.py|ux_smoke\.rs)$`,
].join("|"));

function kindOf(path) {
  if (path.startsWith("tests/ui-workbench/unit/")) return "test";
  path = path.replace(/^tests\/ui-workbench\//, "apps/ui-workbench/");
  if (TEST.test(path)) return "test";
  return /^(crates|apps|native)\//.test(path) ? "app" : "tool";
}

const said = new Set();
// The console of this PC is the only place for problems. The same one is told once.
function complain(text) {
  if (!said.has(text)) console.error(text);
  said.add(text);
}

function git(cwd, args, input) {
  return new Promise((done, fail) => {
    const child = execFile("git", ["-c", "core.fsmonitor=false", ...args], {
      cwd,
      windowsHide: true,
      env: { ...process.env, GIT_OPTIONAL_LOCKS: "0" },
      timeout: 60_000,
      maxBuffer: 256 * 1024 * 1024,
    }, (error, out) => (error ? fail(error) : done(out)));
    child.stdin.on("error", () => {}); // git may end before it has read everything
    child.stdin.end(input ?? "");
  });
}

const modified = (file) => statSync(file, { throwIfNoEntry: false })?.mtimeMs;
const orGone = (id) => (/^0+$/.test(id) ? GONE : id);

/** Every code file that differs between two commits: path -> { old, id }. */
async function changedBetween(folder, from, to) {
  const [a, b] = [from, to].map((id) => (/^0+$/.test(id) ? EMPTY_TREE : id));
  const parts = (await git(folder, ["diff-tree", "-r", "-z", "--no-renames", a, b])).split("\0");
  const files = new Map();
  for (let i = 0; i + 1 < parts.length; i += 2) {
    const [, , old, id] = parts[i].split(" ");
    if (CODE.test(parts[i + 1])) files.set(parts[i + 1], { old: orGone(old), id: orGone(id) });
  }
  return files;
}

/** What git's own files say, without starting git. */
function cheapState({ folder, gitDir }) {
  // `git worktree remove` deletes this file early. A git started now would keep the folder from going away.
  if (!existsSync(join(folder, ".git"))) throw new Error("the folder is gone");
  return {
    locked: existsSync(join(gitDir, "index.lock")),
    head: readFileSync(join(gitDir, "HEAD"), "utf8"),
    log: statSync(join(gitDir, "logs/HEAD"), { throwIfNoEntry: false })?.size ?? 0,
    markers: MARKERS.map((name) => modified(join(gitDir, name))),
  };
}

/** The ids git would give these files as they are on the disk. */
async function hashFiles(folder, paths) {
  // Git stops at a file that is gone. When one goes while git reads, this look fails and the next poll tries again.
  const there = paths.filter((path) => existsSync(join(folder, path)));
  const out = there.length ? await git(folder, ["hash-object", "--stdin-paths"], `${there.join("\n")}\n`) : "";
  const ids = out.split("\n");
  return new Map(paths.map((path) => [path, ids[there.indexOf(path)] ?? GONE]));
}

/** The commit, and each code file that differs from it: path -> { id, head, index }. */
async function filesNotAsInHead(folder) {
  const out = await git(folder, ["status", "--porcelain=v2", "-z", "--branch", "--no-ahead-behind",
    "--untracked-files=all", "--no-renames", "--ignore-submodules=all"]);
  const files = new Map();
  let commit = "";
  for (const record of out.split("\0")) {
    if (record.startsWith("# branch.oid ")) commit = record.slice(13);
    const field = record.split(" ");
    const path = field.slice({ 1: 8, u: 10, "?": 1 }[field[0]] ?? Infinity).join(" ");
    if (!CODE.test(path)) continue;
    if (field[0] === "1") {
      const index = orGone(field[7]);
      const id = { ".": index, D: GONE }[field[1][1]];
      files.set(path, { id, head: orGone(field[6]), index });
    } else if (field[0] === "u") {
      files.set(path, { id: field[6] === "000000" ? GONE : undefined, head: orGone(field[8]) });
    } else {
      // After `git rm --cached` a file is listed twice: gone from the index, and untracked.
      files.set(path, { head: files.get(path)?.head ?? GONE });
    }
  }
  const ids = await hashFiles(folder, [...files].filter(([, file]) => !file.id).map(([path]) => path));
  for (const [path, id] of ids) files.get(path).id = id;
  return { commit, files };
}

function branchOf({ gitDir }, head) {
  for (const name of ["rebase-merge/head-name", "rebase-apply/head-name"]) {
    const file = join(gitDir, name);
    if (existsSync(file)) head = readFileSync(file, "utf8");
  }
  return /refs\/heads\/(.+)/.exec(head)?.[1] ?? null;
}

function auditCounts(file, onMap) {
  if (!existsSync(file)) return null;
  const counts = new Map();
  try {
    const data = JSON.parse(readFileSync(file, "utf8"));
    for (const finding of Array.isArray(data) ? data : data.findings) {
      const path = String(finding?.file ?? finding?.path ?? "").replaceAll("\\", "/").replace(/:\d+$/, "");
      if (!onMap.has(path)) continue;
      const word = String(finding.severity).toLowerCase();
      const size = /^(big|critical|high|important)$/.test(word) ? "big" : /^(small|low|nit)$/.test(word) ? "small" : "medium";
      if (!counts.has(path)) counts.set(path, { path, big: 0, medium: 0, small: 0 });
      counts.get(path)[size] += 1;
    }
  } catch (error) {
    complain(`The audit file cannot be read, so the map shows no findings: ${error.message}`);
    return null;
  }
  return [...counts.values()];
}

export async function startServer({
  repo = resolve(here, "../.."), port = 7270, audit = join(here, "audit.json"), page = join(here, "index.html"), logs = [],
} = {}) {
  const trees = new Map(); // folder -> worktree
  const visitors = new Set();
  let remembered = [];
  let steps = [];
  let main = { commit: "", ids: new Map() };
  let mapText = "";
  let commonDir;
  let folders = [];
  let closed = false;

  // ---- What the page gets ----

  function send(visitor, name, text) {
    visitor.write(`event: ${name}\ndata: ${text}\n\n`);
    if (visitor.writableLength > 1024 * 1024) visitor.destroy();
  }
  const sendAll = (name, text) => visitors.forEach((visitor) => send(visitor, name, text));
  const changesText = (first, changes) => JSON.stringify({ first, watching: trees.size, changes });

  const recentSteps = () => steps.filter((step) => step.time > Date.now() - REMEMBER_MS).sort((a, b) => a.time - b.time).slice(-500);
  const stepsText = () => JSON.stringify({ first: true, steps: recentSteps() });
  // An edit made by a script looks like reading in the log, so the agent that named the file last made it.
  // The log line often comes after the change, so only the times count.
  function editOf({ branch, time, [SOURCE]: source }) {
    const step = steps.findLast((other) => other.branch === branch && other.time <= time && other[SOURCE] === source);
    // Keep the log step's display path. It may name only a known parent folder.
    return step && step.task !== "edit" && time - step.time < 60_000 ? { ...step, task: "edit", time } : null;
  }
  function addSteps(more, changes = remembered) {
    steps = [...steps, ...more];
    steps = recentSteps();
    for (const change of changes) {
      const edit = editOf(change);
      if (!edit) continue;
      const later = more.findIndex((step) => step.time > edit.time);
      // Out-of-order logs can put a tied read after a later step. Keep ties ahead of the edit, as in replay.
      const tail = later < 0 ? [] : more.splice(later);
      for (const step of tail) if (step.time === edit.time) more.push(step);
      more.push(edit);
      for (const step of tail) if (step.time !== edit.time) more.push(step);
      steps.push(edit);
      steps = recentSteps();
    }
    if (more.length) sendAll("steps", JSON.stringify({ first: false, steps: more }));
  }

  // ---- The map of origin/main ----

  async function loadMain() {
    const [commit, time] = (await git(commonDir, ["log", "-1", "--format=%H %ct", "origin/main"])).trim().split(" ");
    if (commit === main.commit) return;
    const [diff, log] = await Promise.all([
      git(commonDir, ["diff", "--raw", "--numstat", "--abbrev=40", "-z", "--no-renames", "--no-ext-diff",
        "--no-textconv", EMPTY_TREE, commit]),
      git(commonDir, ["log", "--first-parent", "-m", "--since-as-filter=7 days ago", "--no-renames", "--name-only",
        "-z", "--format=%x01%ct", commit]),
    ]);
    const changed = new Map();
    for (const step of log.split("\x01").slice(1)) {
      const [seconds, ...paths] = step.split("\0");
      for (const path of paths) {
        const name = path.replace(/^\n/, "");
        changed.set(name, Math.max(changed.get(name) ?? 0, seconds * 1000));
      }
    }
    const ids = new Map();
    const files = [];
    const parts = diff.split("\0");
    for (let i = 0; i < parts.length; i += 1) {
      if (parts[i].startsWith(":")) {
        ids.set(parts[i + 1], parts[i].split(" ")[3]);
        i += 1;
        continue;
      }
      const [lines, , path] = parts[i].split("\t");
      if (!path || lines === "-" || !CODE.test(path)) continue;
      files.push({ path, lines: Number(lines), kind: kindOf(path), changed: changed.get(path) ?? 0 });
    }
    const moves = movesFor(files);
    const known = new Map(); // every file and folder on the map, for the paths of the agents
    for (const { path } of files) {
      for (let part = path; part !== "."; part = posix.dirname(part)) {
        const key = pathKey(part);
        known.set(key, part); // Real paths always win over aliases.
        if (part !== path) known.set(key + "/", part); // Only folders qualify as ancestors.
        for (const [from, to, subtree] of moves) {
          if (key !== from && !(subtree && key.startsWith(from + "/"))) continue;
          const alias = to + key.slice(from.length);
          // Prefer the actual path, then a specific file move, then a directory move.
          const existing = known.get(alias);
          if (!existing || (!subtree && pathKey(existing) !== alias)) known.set(alias, part);
          if (part !== path && !known.has(alias + "/")) known.set(alias + "/", part);
        }
      }
    }
    main = { commit, ids, files, known, moves, time: time * 1000 };
  }

  // ---- One worktree ----

  let free = 4;
  const waiting = [];
  async function withSlot(work) {
    if (free > 0) free -= 1;
    else await new Promise((go) => waiting.push(go));
    try {
      return await work();
    } finally {
      if (waiting.length) waiting.shift()();
      else free += 1;
    }
  }

  async function snapshot(tree) {
    const lock = join(tree.gitDir, "index.lock");
    // Git is at work while the lock is there. An old one was left behind by a crash.
    const gitIsBusy = () => Date.now() - (modified(lock) ?? 0) < 10_000;
    for (;;) {
      while (gitIsBusy()) await sleep(250);
      const result = await withSlot(async () => {
        const before = cheapState(tree);
        if (gitIsBusy()) return null;
        const found = await filesNotAsInHead(tree.folder);
        const branch = branchOf(tree, before.head);
        return isDeepStrictEqual(before, cheapState(tree)) ? { ...before, ...found, branch } : null;
      });
      if (result) return result;
    }
  }

  /** The files somebody edited between two snapshots. */
  async function editedFiles(tree, last, now) {
    const edited = new Map();
    const moved = last.commit === now.commit ? new Map() : await changedBetween(commonDir, last.commit, now.commit);
    const leftByGit = now.markers.some((time, i) => time && time !== last.markers[i]);
    for (const [path, file] of now.files) {
      const before = last.files.get(path);
      const earlier = before?.id ?? moved.get(path)?.old ?? file.head;
      // `git checkout -- file` puts the staged version back, when there is one.
      const putBack = file.id === file.index && file.id === before?.index;
      if (!leftByGit && !putBack && file.id !== earlier) edited.set(path, file.id);
    }

    // An edit that was committed at once is only visible in the commit.
    const log = now.log > last.log ? readFileSync(join(tree.gitDir, "logs/HEAD")).subarray(last.log, now.log) : "";
    for (const line of String(log).split("\n")) {
      const [, from, to] = /^(\w+) (\w+) [^\t]*\tcommit(?! \(merge\))/.exec(line) ?? [];
      if (!to) continue;
      // Older commits joined into one (`git reset --soft`, then a commit) hold nothing new since the last look.
      const sinceLast = await changedBetween(commonDir, last.commit, to);
      for (const [path, { id }] of await changedBetween(commonDir, from, to)) {
        if (id !== (last.files.get(path)?.id ?? sinceLast.get(path)?.old ?? id)) edited.set(path, id);
      }
    }

    // Somebody took over the version of main. The map may be older than the fetch just before that.
    if (edited.size) await poll();
    return [...edited].filter(([path, id]) => id !== main.ids.get(path)).map(([path]) => path);
  }

  async function look(tree) {
    tree.since = null;
    try {
      const now = await snapshot(tree);
      const paths = tree.last ? await editedFiles(tree, tree.last, now) : [];
      tree.last = now;
      tree.failed = false;
      if (paths.length) {
        const changes = paths.map((path) => ({ branch: now.branch, path, time: Date.now(), [SOURCE]: sourceOf(tree, path) }));
        remembered = [...remembered, ...changes].slice(-200);
        sendAll("changes", changesText(false, changes));
        addSteps([], changes);
      }
    } catch (error) {
      tree.failed = true; // the next poll tries again
      if (existsSync(join(tree.folder, ".git"))) complain(`Could not look at ${tree.folder}: ${error.message}`);
    }
  }

  function trigger(tree) {
    tree.since ??= Date.now();
    if (tree.looking || tree.gone) return;
    clearTimeout(tree.timer);
    tree.timer = setTimeout(async () => {
      tree.timer = null;
      tree.looking = look(tree);
      await tree.looking;
      tree.looking = null;
      if (tree.since) trigger(tree);
    }, Math.max(0, Math.min(400, tree.since + 2000 - Date.now())));
  }

  function onEvent(tree, name) {
    const [first, second] = (name ?? "").split(/[\\/]/);
    if ([".git", "target", "node_modules"].includes(first) || (first === ".claude" && second === "worktrees")) return;
    trigger(tree);
  }

  function drop(tree) {
    tree.gone = true;
    tree.watcher.close();
    clearTimeout(tree.timer);
    tree.timer = null;
    trees.delete(tree.folder);
  }

  function add(folder) {
    const dotGit = join(folder, ".git");
    const gitDir = statSync(dotGit).isDirectory() ? dotGit
      : resolve(folder, readFileSync(dotGit, "utf8").replace(/^gitdir:/, "").trim());
    const tree = { folder, gitDir };
    tree.watcher = watch(folder, { recursive: true }, (_, name) => onEvent(tree, name));
    tree.watcher.on("error", () => {
      if (tree.gone) return;
      drop(tree);
      seen.trees = ""; // the folder may come back under the same name
    });
    trees.set(folder, tree);
    trigger(tree);
  }

  async function loadTrees() {
    const list = (await git(commonDir, ["worktree", "list", "--porcelain", "-z"])).split("\0\0");
    folders = list.filter((entry) => entry && !entry.split("\0").includes("bare"))
      .map((entry) => entry.split("\0")[0].replace(/^worktree /, ""));
    const alive = folders.filter((folder) => existsSync(join(folder, ".git")));
    for (const tree of [...trees.values()]) if (!alive.includes(tree.folder)) drop(tree);
    for (const folder of alive) {
      if (trees.has(folder)) continue;
      try {
        add(folder);
      } catch (error) {
        complain(`Could not watch ${folder}: ${error.message}`);
      }
    }
    sendAll("changes", changesText(false, []));
  }

  // ---- Cheap checks every 2 seconds; git runs only when one of them shows something new ----

  const seen = {};
  async function whenNew(name, read, act) {
    try {
      const value = String(read());
      if (value === seen[name]) return;
      await act();
      seen[name] = value;
    } catch (error) {
      complain(`Could not refresh the ${name}: ${error.message}`);
    }
  }
  async function pollOnce() {
    if (closed) return;
    await whenNew("map", () => ["refs/remotes/origin/main", "packed-refs"].map((name) => modified(join(commonDir, name))), loadMain);
    await whenNew("trees", () => {
      const names = join(commonDir, "worktrees");
      return [existsSync(names) ? readdirSync(names) : [], folders.map((folder) => existsSync(join(folder, ".git")))];
    }, loadTrees);
    await whenNew("page data", () => [main.commit, modified(audit)], () => {
      if (!main.files) return;
      const { time, files } = main;
      const onMap = new Set(files.map((file) => file.path));
      mapText = JSON.stringify({ main: time, files, moves: main.moves, audit: auditCounts(audit, onMap) });
      sendAll("map", mapText);
      if (refreshPaths(steps, main.known)) sendAll("steps", stepsText());
    });
    for (const tree of trees.values()) if (tree.failed) trigger(tree);
  }
  let polls = Promise.resolve();
  const poll = () => (polls = polls.then(pollOnce));

  // ---- HTTP ----

  function servePage(answer) {
    // A browser turns CRLF into LF before it checks the hashes, so do the same first.
    const html = readFileSync(page, "utf8").replaceAll("\r\n", "\n");
    const hash = (tag) => {
      const text = new RegExp(`<${tag}>(.*?)</${tag}>`, "s").exec(html)?.[1] ?? "";
      return `'sha256-${createHash("sha256").update(text).digest("base64")}'`;
    };
    answer.setHeader("Content-Security-Policy", `default-src 'none'; script-src ${hash("script")}; style-src ${hash("style")}; `
      + "connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'");
    answer.setHeader("Content-Type", "text/html; charset=utf-8");
    answer.end(html);
  }

  const http = createServer((request, answer) => {
    const refuse = (status, text) => {
      answer.writeHead(status, { "Content-Type": "text/plain; charset=utf-8" });
      answer.end(text);
    };
    answer.setHeader("X-Content-Type-Options", "nosniff");
    answer.setHeader("Referrer-Policy", "no-referrer");
    answer.setHeader("Cross-Origin-Resource-Policy", "same-origin");
    answer.setHeader("Cache-Control", "no-store");
    // Another website could point its own name at this PC. Its name gives it away.
    if (!/^(127\.0\.0\.1|localhost|[a-z0-9.-]+\.ts\.net)(:\d+)?$/i.test(request.headers.host ?? "")) return refuse(403, "Forbidden");
    if (request.method !== "GET" && request.method !== "HEAD") {
      answer.setHeader("Allow", "GET, HEAD");
      return refuse(405, "Method not allowed");
    }
    const path = request.url.split("?")[0];
    if (path === "/") {
      try {
        return servePage(answer);
      } catch (error) {
        complain(`The page cannot be read: ${error.message}`);
        return refuse(404, "Not found");
      }
    }
    if (path !== "/events") return refuse(404, "Not found");
    answer.setHeader("Content-Type", "text/event-stream");
    if (request.method === "HEAD") return answer.end();
    answer.on("close", () => visitors.delete(answer));
    send(answer, "map", mapText);
    send(answer, "changes", changesText(true, remembered));
    if (logs.length) send(answer, "steps", stepsText());
    visitors.add(answer);
  });

  commonDir = (await git(repo, ["rev-parse", "--path-format=absolute", "--git-common-dir"])).trim();
  await poll();
  if (!mapText) throw new Error("There is no map of origin/main.");
  await new Promise((done, fail) => http.once("error", fail).listen(port, "127.0.0.1", done));
  const stopLogs = followLogs(logs, {
    trees,
    known: () => main.known,
    // The last look can be old: `git switch -c` changes no file.
    branch: (tree) => branchOf(tree, readFileSync(join(tree.gitDir, "HEAD"), "utf8")),
    report: addSteps,
  });
  const timers = [setInterval(poll, 2000), setInterval(() => visitors.forEach((visitor) => visitor.write(": ping\n\n")), 25_000)];

  return {
    url: `http://127.0.0.1:${http.address().port}/`,
    async close() {
      closed = true;
      timers.forEach(clearInterval);
      stopLogs();
      await polls;
      const looking = [...trees.values()].map((tree) => tree.looking);
      [...trees.values()].forEach(drop);
      http.close();
      http.closeAllConnections();
      await Promise.all(looking);
    },
    /** For the tests: looks at everything once more and waits until nothing is left to do. */
    async settle() {
      await poll();
      for (const tree of trees.values()) {
        tree.since = 1; // long ago, so it does not wait for quiet first
        trigger(tree);
      }
      const busy = () => [...trees.values()].some((tree) => tree.timer || tree.looking);
      while (busy()) await sleep(20);
    },
  };
}

function openInBrowser(url) {
  if (process.platform === "win32") execFile("explorer.exe", [url], () => {});
}

async function main() {
  const { values } = parseArgs({
    options: { port: { type: "string", default: "7270" }, audit: { type: "string" }, open: { type: "boolean" } },
  });
  const port = Number(values.port);
  try {
    const server = await startServer({ port, audit: values.audit && resolve(values.audit), logs: realLogs() });
    console.log(`The code map is running: ${server.url}\nPress Ctrl+C to stop it.`);
    if (values.open) openInBrowser(server.url);
  } catch (error) {
    if (error.code === "EADDRINUSE") {
      console.error(`Port ${port} is taken. The code map is probably already running: http://127.0.0.1:${port}/`);
      if (values.open) openInBrowser(`http://127.0.0.1:${port}/`);
    } else {
      console.error(`The code map could not start: ${error.message}`);
    }
    process.exit(1); // the folders are already being watched
  }
}

const thisFile = fileURLToPath(import.meta.url);
const entryFile = process.argv[1] ? resolve(process.argv[1]) : "";
const isEntry = process.platform === "win32"
  ? entryFile.toLowerCase() === thisFile.toLowerCase()
  : entryFile === thisFile;
if (isEntry) {
  await main();
}
