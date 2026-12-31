// Real git in a throwaway repo, real worktrees and the real file watcher.
// Run: node --test tests/tools/code-map/server.test.mjs

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, unlinkSync, utimesSync, writeFileSync } from "node:fs";
import { request } from "node:http";
import { tmpdir, userInfo } from "node:os";
import { basename, dirname, join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { runInNewContext } from "node:vm";
import { startServer } from "../../../tools/code-map/server.mjs";

const temp = realpathSync.native(mkdtempSync(join(tmpdir(), "code-map-")));
const repo = join(temp, "repo");
const work = join(temp, "work");
const auditFile = join(temp, "audit.json");
const PAGE = "<!doctype html>\r\n<style>\r\nb { color: red }\r\n</style>\r\n<script>\r\nlet a = 1;\r\n</script>\r\n";
let server;
let page;

function git(folder, ...args) {
  return execFileSync("git", args, { cwd: folder, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], windowsHide: true }).trim();
}
/** For commands that stop with a conflict. */
function gitStops(folder, ...args) {
  assert.throws(() => git(folder, ...args));
  assert.notEqual(git(folder, "ls-files", "--unmerged"), "");
}
function write(folder, path, text) {
  mkdirSync(dirname(join(folder, path)), { recursive: true });
  writeFileSync(join(folder, path), text);
}
function commit(folder, message = "SECRET-MESSAGE") {
  git(folder, "add", "-A");
  git(folder, "commit", "-qm", message);
}

/** What a visitor of the page gets: every byte, and the events in it. */
async function visit(url) {
  const visitor = { bytes: "", events: [] };
  let rest = "";
  const answer = await new Promise((done, fail) => request(`${url}events`, done).on("error", fail).end());
  answer.on("error", () => {});
  answer.setEncoding("utf8").on("data", (text) => {
    visitor.bytes += text;
    const blocks = (rest + text).split("\n\n");
    rest = blocks.pop();
    for (const block of blocks) {
      const [, name, data] = /^event: (.*)\ndata: (.*)$/.exec(block) ?? [];
      if (name) visitor.events.push({ name, ...JSON.parse(data) });
    }
  });
  visitor.leave = () => answer.destroy();
  visitor.edits = () => visitor.events.filter((event) => event.name === "changes" && !event.first)
    .flatMap((event) => event.changes.map((change) => `${change.branch} ${change.path}`));
  visitor.map = () => visitor.events.findLast((event) => event.name === "map");
  return visitor;
}

async function until(what, check) {
  for (const end = Date.now() + 10_000; Date.now() < end; await sleep(20)) if (check()) return;
  assert.fail(`waited 10 seconds for: ${what}`);
}

/** Waits until the server has nothing left to do and the page has got all of it. */
async function settle() {
  await server.settle();
  const fresh = await visit(server.url);
  await until("both events", () => fresh.events.length >= 2);
  fresh.leave();
  await until("the last edits", () => page.edits().length === fresh.events[1].changes.length);
}

/** Does one thing, and gives the edits the page was told about. */
async function editsOf(action) {
  await settle();
  const from = page.edits().length;
  await action();
  await settle();
  return page.edits().slice(from);
}

let count = 0;
/** Only the watcher can see this edit: nothing asks the server to look. */
async function watcherIsAlive(folder, branch) {
  const from = page.edits().length;
  write(folder, "crates/a/src/alive.rs", `alive ${count += 1}\n`);
  await until("the edit after it", () => page.edits().length > from);
  assert.deepEqual(page.edits().slice(from), [`${branch} crates/a/src/alive.rs`]);
}

before(async () => {
  mkdirSync(repo);
  git(repo, "init", "-qb", "main");
  for (const [name, value] of [["user.name", "SECRET-AUTHOR"], ["user.email", "secret@example.com"], ["commit.gpgsign", "false"], ["core.autocrlf", "true"]]) {
    git(repo, "config", name, value);
  }
  write(repo, "crates/a/src/one.rs", "SECRET-CODE\ntwo\nthree\n");
  for (const path of ["crates/a/src/two.rs", "crates/a/src/alive.rs", "tests/crates/a/unit/lib.rs", "tests/crates/a/unit/foo.rs",
    "crates/a/src/contests.rs", "tests/crates/a/x.rs", "crates/dawsu-test-support/src/lib.rs", "crates/dawsu-test-helper/src/lib.rs",
    "tests/ui-workbench/src/main.rs", "tests/ui-workbench/unit/x.rs", "tests/architecture/architecture.rs", "tests/architecture/busy_guard.rs",
    "apps/gui/src/test_helper/mod.rs", "tests/apps/gui/unit/smoke_tests/menu.rs", "tests/tools/x.test.mjs", "tools/make-test-build.ps1", "tools/git-hooks/pre-commit", "README.md"]) {
    write(repo, path, "a\nb\n");
  }
  write(repo, "tools/binary.js", Buffer.from([0, 1, 2, 0]));
  git(repo, "add", "-A");
  const old = new Date(Date.now() - 30 * 86_400_000).toISOString();
  execFileSync("git", ["commit", "-qm", "SECRET-MESSAGE"], { cwd: repo, env: { ...process.env, GIT_COMMITTER_DATE: old } });
  write(repo, "crates/a/src/two.rs", "a\nb\nc\n");
  commit(repo);
  git(repo, "update-ref", "refs/remotes/origin/main", "main");
  git(repo, "worktree", "add", "-qb", "feat/work", work);

  writeFileSync(join(temp, "index.html"), PAGE);
  writeFileSync(auditFile, JSON.stringify({ findings: [
    { file: "crates\\a\\src\\one.rs:12", severity: "Critical", text: "SECRET-FINDING" },
    { path: "crates/a/src/one.rs", severity: "nit" },
    { path: "crates/a/src/one.rs" },
    { file: join(repo, "crates/a/src/one.rs"), severity: "high" },
  ] }));
  server = await startServer({ repo, port: 0, audit: auditFile, page: join(temp, "index.html") });
  page = await visit(server.url);
  await until("both events", () => page.events.length >= 2);
});

after(async () => {
  await server?.close();
  rmSync(temp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

test("GUI, workbench and architecture paths highlight their own packages on the map", () => {
  const html = readFileSync(new URL("../../../tools/code-map/index.html", import.meta.url), "utf8");
  const model = html.slice(html.indexOf("const TOP ="), html.indexOf("// ---- The view ----"));
  const { nodeOf, isCrate } = runInNewContext(model + "\nbuild(data); ({ nodeOf, isCrate })", { data: page.map() });
  const highlight = (path) => {
    let node = nodeOf(path);
    assert.equal(node.id, path);
    while (node.parent && !isCrate(node)) node = node.parent;
    return [node.id, node.count];
  };
  for (const path of ["tests/crates/a/unit/lib.rs", "tests/crates/a/x.rs"])
    assert.deepEqual(highlight(path), ["crates/a", 7]);
  for (const path of ["apps/gui", "apps/gui/src/test_helper/mod.rs", "tests/apps/gui/unit/smoke_tests/menu.rs"])
    assert.deepEqual(highlight(path), ["apps/gui", 2]);
  for (const path of ["tests/ui-workbench", "tests/ui-workbench/src/main.rs", "tests/ui-workbench/unit/x.rs"])
    assert.deepEqual(highlight(path), ["tests/ui-workbench", 2]);
  for (const path of ["tests/architecture", "tests/architecture/busy_guard.rs", "crates/dawsu-test-support/src/lib.rs"])
    assert.deepEqual(highlight(path), ["crates/dawsu-test-support", 3]);
});

test("changes and retained test pulses resolve against each successive map", () => {
  const html = readFileSync(new URL("../../../tools/code-map/index.html", import.meta.url), "utf8");
  const model = html.slice(html.indexOf("const TOP ="), html.indexOf("// ---- The view ----"));
  const { build, nodeOf, light } = runInNewContext(model + "\n({ build, nodeOf, light })");
  const old = ["apps/native", "apps/ui-workbench", "crates/dawsu-test-support/tests"];
  const moved = ["apps/gui", "tests/ui-workbench", "tests/architecture"];
  const paths = ([gui, bench, tests]) => [`${gui}/src/main.rs`, `${bench}/src/main.rs`, `${tests}/architecture.rs`, `${tests}/busy_guard.rs`];
  const show = list => build({ ...page.map(), audit: [], files: [...list, "tools/a.mjs"].map(path => ({ path, lines: 1 })) });
  show(["native/vst3-host/host.cpp", "tests/native/vst3-host/host.rs"]);
  assert.equal(nodeOf("tests/native/vst3-host/host.rs").parent.parent.id, "native/vst3-host");
  for (const [before, after] of [
    ["apps/gui/tests/unit/menu.rs", "tests/apps/gui/unit/menu.rs"],
    ["crates/a/tests/x.rs", "tests/crates/a/x.rs"],
    ["tests/ui-workbench/tests/unit/x.rs", "tests/ui-workbench/unit/x.rs"],
    ["tools/x.test.mjs", "tests/tools/x.test.mjs"],
  ]) {
    show([before]);
    assert.equal(nodeOf(after).id, before);
    show([after]);
    assert.equal(nodeOf(before).id, after);
  }
  for (const [from, to] of [[old, moved], [moved, old]]) {
    show([...paths(from), ...paths(to)]);
    for (const path of paths(from)) assert.equal(nodeOf(path).id, path);
    const pulse = { task: "test", path: nodeOf(from[1]).id };
    assert.equal(pulse.path, from[1]);
    show([...paths(to), `${to[2]}/other.rs`]);
    assert.equal(nodeOf(pulse.path).id, to[1]);
    paths(from).forEach((path, i) => {
      const change = { path: path.replaceAll("/", "\\"), time: 1 };
      light(change);
      assert.equal(nodeOf(paths(to)[i]).live, change);
    });
    assert.equal(nodeOf(`${from[0]}/src/main.rs/new.rs`).id, `${to[0]}/src`);
    assert.equal(nodeOf(`${from[2]}/other.rs`).id, to[2]);
    assert.notEqual(nodeOf(`${from[0]}-extra/src/main.rs`).id, paths(to)[0]);
  }
  for (const name of ["colour", "controls", "fit", "theme", "volume_bubble"]) {
    const original = `apps/native/src/${name}.rs`, shared = `crates/dawsu-ui/src/${name}.rs`, desktop = `apps/gui/src/${name}.rs`;
    show([original]);
    assert.equal(nodeOf(shared).id, original);
    show([desktop, shared]);
    assert.equal(nodeOf(original).id, shared);
    assert.equal(nodeOf(desktop).id, desktop);
  }
});

function stepView(now = Date.now) {
  const html = readFileSync(new URL("../../../tools/code-map/index.html", import.meta.url), "utf8");
  const model = html.slice(html.indexOf("const TASKS ="), html.indexOf("function curve("));
  return runInNewContext(model + "\n({ paths, receiveSteps })", { Date: { now } });
}

test("refreshing a map preserves the arrival time of a late test pulse", () => {
  const { paths, receiveSteps } = stepView();
  const pulse = { agent: 1, branch: "work", task: "test", path: "apps/ui-workbench", time: Date.now() - 60_000 };
  receiveSteps({ first: false, steps: [pulse] });
  const seen = paths.get(1)[0].seen;
  assert.ok(seen > pulse.time);
  receiveSteps({ first: true, steps: [{ ...pulse, path: "tests/ui-workbench" }] });
  assert.equal(paths.get(1).length, 1);
  assert.equal(paths.get(1)[0].path, "tests/ui-workbench");
  assert.equal(paths.get(1)[0].seen, seen);
});

test("a late test stays active across a refresh even when the server sorts it before an earlier read", () => {
  for (const count of [1, 8]) {
    let now = 100_000;
    const live = stepView(() => now);
    const pulse = { agent: 1, branch: "work", task: "test", path: "apps/ui-workbench", time: now - 9000 };
    const reads = Array.from({ length: count }, (_, i) =>
      ({ ...pulse, task: "read", path: `crates/a/src/${i}.rs`, time: now - 5000 + i }));
    live.receiveSteps({ first: false, steps: reads });
    now += 61_000;
    live.receiveSteps({ first: false, steps: [pulse] });
    const refresh = { first: true, steps: [{ ...pulse, path: "tests/ui-workbench" }, ...reads] };
    now += 5;
    live.receiveSteps(refresh);
    const latest = live.paths.get(1).at(-1);
    assert.equal(latest.path, "tests/ui-workbench");
    assert.equal(now - latest.seen, 5);
    const fresh = stepView(() => now);
    fresh.receiveSteps(refresh);
    assert.equal(fresh.paths.get(1).at(-1).seen, reads.at(-1).time);
  }
});

test("a compound command keeps its step order and last eight paths when the map moves", () => {
  for (const count of [1, 7]) {
    const live = stepView(() => 100_000);
    const read = { agent: 1, branch: "work", task: "read", path: "apps/native/src/main.rs", time: 95_000 };
    const testStep = { ...read, task: "test", path: "apps/ui-workbench" };
    const tail = Array.from({ length: count }, (_, i) => ({ ...read, path: `crates/a/src/${i}.rs` }));
    live.receiveSteps({ first: false, steps: [read, testStep, ...tail] });
    const moved = [{ ...read, path: "apps/gui/src/main.rs" }, { ...testStep, path: "tests/ui-workbench" }, ...tail];
    live.receiveSteps({ first: true, steps: moved });
    assert.deepEqual(Array.from(live.paths.get(1), step => step.path), moved.slice(-8).map(step => step.path));
  }
});

test("separate reports in the same millisecond keep their own arrival positions", () => {
  for (const [task, count] of [["search", 1], ["search", 7], ["edit", 7]]) {
    let now = 100_000;
    const live = stepView(() => now);
    const first = { agent: 1, branch: "work", task: "edit", path: "apps/native/src/main.rs", time: now };
    const second = { ...first, path: "crates/a/src/b.rs", time: now + 1000 };
    const delayed = Array.from({ length: count }, (_, i) => ({ ...first, task, path: `crates/a/src/${i}.rs` }));
    live.receiveSteps({ first: false, steps: [first] });
    now += 1000;
    live.receiveSteps({ first: false, steps: [second] });
    now += 60_000;
    live.receiveSteps({ first: false, steps: delayed });
    const moved = { ...first, path: "apps/gui/src/main.rs" };
    const refresh = { first: true, steps: [moved, ...delayed, second] };
    for (let i = 0; i < 2; i++) {
      now += 5;
      live.receiveSteps(refresh);
      assert.deepEqual(Array.from(live.paths.get(1), step => step.path), [moved, second, ...delayed].slice(-8).map(step => step.path));
      assert.equal(live.paths.get(1).at(-1).seen, 161_000);
    }
  }
});

test("the viewer keeps receipt times for the same 500 newest events as the server", () => {
  for (const count of [499, 500, 501]) {
    let now = 100_000;
    const live = stepView(() => now);
    const pulse = { agent: 1, branch: "work", task: "test", path: "apps/ui-workbench", time: now - 70_000 };
    const reads = Array.from({ length: count }, (_, i) =>
      ({ agent: 2, branch: "other", task: "read", path: `src/${i}.rs`, time: now - 80_000 + Math.floor(i / 10) }));
    live.receiveSteps({ first: false, steps: [pulse] });
    now += 2;
    live.receiveSteps({ first: false, steps: reads });
    now += 3;
    const refresh = { first: true, steps: [...reads, { ...pulse, path: "tests/ui-workbench" }].slice(-500) };
    live.receiveSteps(refresh);
    assert.equal(live.paths.get(1).at(-1).seen, 100_000);
    assert.equal(live.paths.get(2).at(-1).seen, 100_002);
    const fresh = stepView(() => now);
    fresh.receiveSteps(refresh);
    assert.equal(fresh.paths.get(1).at(-1).seen, pulse.time);
  }
});

test("the map shows the code files of origin/main and follows it", async () => {
  const map = page.map();
  const kinds = Object.fromEntries(map.files.map((file) => [file.path, `${file.kind} ${file.lines}`]));
  assert.deepEqual(kinds, {
    "crates/a/src/one.rs": "app 3",
    "crates/a/src/two.rs": "app 3",
    "crates/a/src/alive.rs": "app 2",
    "crates/a/src/contests.rs": "app 2",
    "crates/dawsu-test-helper/src/lib.rs": "app 2",
    "apps/gui/src/test_helper/mod.rs": "app 2",
    "tests/apps/gui/unit/smoke_tests/menu.rs": "test 2",
    "tests/crates/a/unit/lib.rs": "test 2",
    "tests/crates/a/unit/foo.rs": "test 2",
    "tests/crates/a/x.rs": "test 2",
    "crates/dawsu-test-support/src/lib.rs": "test 2",
    "tests/ui-workbench/src/main.rs": "app 2",
    "tests/ui-workbench/unit/x.rs": "test 2",
    "tests/architecture/architecture.rs": "test 2",
    "tests/architecture/busy_guard.rs": "test 2",
    "tests/tools/x.test.mjs": "test 2",
    "tools/make-test-build.ps1": "tool 2",
    "tools/git-hooks/pre-commit": "tool 2",
  });
  const time = Number(git(repo, "log", "-1", "--format=%ct", "main")) * 1000;
  assert.equal(map.main, time);
  assert.deepEqual(map.files.filter((file) => file.changed).map((file) => [file.path, file.changed]), [["crates/a/src/two.rs", time]]);
  assert.deepEqual(map.audit, [{ path: "crates/a/src/one.rs", big: 1, medium: 1, small: 1 }]);

  // A merge counts as one step onto main, with the time of the merge.
  git(repo, "switch", "-qc", "side");
  write(repo, "crates/a/src/new.rs", "n\n");
  commit(repo);
  git(repo, "switch", "-q", "main");
  git(repo, "merge", "-q", "--no-ff", "-m", "SECRET-MESSAGE", "side");
  git(repo, "update-ref", "refs/remotes/origin/main", "main");
  await until("a new map", () => page.map() !== map);
  const added = page.map().files.find((file) => file.path === "crates/a/src/new.rs");
  assert.deepEqual(added, { path: "crates/a/src/new.rs", lines: 1, kind: "app", changed: page.map().main });
});

test("an edit is reported once, with its branch", async () => {
  await settle();
  const from = page.edits().length;
  write(work, "crates/a/src/one.rs", "edited\n");
  await until("the edit", () => page.edits().length > from);
  await settle();
  assert.deepEqual(page.edits().slice(from), ["feat/work crates/a/src/one.rs"]);

  assert.deepEqual(await editsOf(() => write(work, "crates/a/src/brand new.rs", "x\n")), ["feat/work crates/a/src/brand new.rs"]);
  assert.deepEqual(await editsOf(() => unlinkSync(join(work, "crates/a/src/contests.rs"))), ["feat/work crates/a/src/contests.rs"]);
  assert.deepEqual(await editsOf(() => write(work, "README.md", "no code\n")), []);
  assert.deepEqual(await editsOf(() => commit(work)), [], "committing what was already reported");
  await watcherIsAlive(work, "feat/work");
  commit(work);

  assert.deepEqual(await editsOf(() => {
    write(work, "crates/a/src/two.rs", "committed at once\n");
    commit(work);
  }), ["feat/work crates/a/src/two.rs"]);

  assert.deepEqual(await editsOf(() => git(work, "checkout", "-qb", "feat/next")), []);
  assert.deepEqual(await editsOf(() => write(work, "crates/a/src/two.rs", "after the new branch\n")), ["feat/next crates/a/src/two.rs"]);
  commit(work);
});

test("what git writes itself stays silent", async () => {
  const quiet = async (name, action) => {
    assert.deepEqual(await editsOf(action), [], name);
    const branch = git(work, "branch", "--show-current") || "topic"; // only a rebase has none here
    await watcherIsAlive(work, branch);
    git(work, "checkout", "-q", "HEAD", "--", "crates/a/src/alive.rs");
  };
  const one = "crates/a/src/one.rs";
  const two = "crates/a/src/two.rs";

  await quiet("checkout", () => git(work, "checkout", "-q", "-b", "topic", "side"));
  await quiet("fast-forward", () => git(work, "merge", "-q", "--ff-only", "origin/main"));
  await quiet("reset --hard", () => git(work, "reset", "-q", "--hard", "origin/main"));
  write(work, "crates/a/src/topic.rs", "topic\n");
  commit(work);
  await quiet("reset --soft", () => git(work, "reset", "-q", "--soft", "HEAD~1"));
  commit(work);
  await quiet("merge", () => git(work, "merge", "-q", "--no-ff", "-m", "m", "feat/work"));
  await quiet("undo the merge", () => git(work, "reset", "-q", "--hard", "HEAD~1"));
  await quiet("rebase", () => git(work, "rebase", "-q", "feat/work"));

  write(work, one, "topic's version\n");
  write(work, two, "topic's version\n");
  commit(work);
  await quiet("a merge solved with their version and committed at once", () => {
    gitStops(work, "merge", "feat/next");
    git(work, "checkout", "-q", "--theirs", one, two);
    commit(work);
  });
  git(work, "reset", "-q", "--hard", "HEAD~1");
  await quiet("conflicted merge", () => gitStops(work, "merge", "feat/next"));
  assert.deepEqual(await editsOf(() => write(work, two, "both\n")), [`topic ${two}`], "solving the conflict");
  await quiet("committing the merge", () => commit(work));
  git(work, "reset", "-q", "--hard", "HEAD~1");
  await quiet("conflicted rebase", () => gitStops(work, "rebase", "feat/next"));
  assert.deepEqual(await editsOf(() => write(work, two, "both\n")), [`topic ${two}`], "solving it in a rebase");
  await quiet("rebase --abort", () => git(work, "rebase", "--abort"));

  assert.deepEqual(await editsOf(() => write(work, one, "to the stash\n")), [`topic ${one}`]);
  await quiet("stash push", () => git(work, "stash", "push", "-q"));
  await quiet("stash apply", () => git(work, "stash", "apply", "-q"));
  await quiet("checkout -- file", () => git(work, "checkout", "-q", "--", one));

  write(work, one, "staged\n");
  git(work, "add", one);
  await settle();
  write(work, one, "not staged\n");
  await quiet("checkout -- file with a staged version", () => git(work, "checkout", "-q", "--", one));

  await quiet("checkout origin/main -- file, right after a fetch", () => {
    write(repo, one, "newer main\n");
    commit(repo);
    git(repo, "update-ref", "refs/remotes/origin/main", "main");
    git(work, "checkout", "-q", "origin/main", "--", one);
  });
  await quiet("new time stamps", () => utimesSync(join(work, two), new Date(), new Date()));

  const added = join(temp, "added");
  await quiet("a new worktree", () => git(repo, "worktree", "add", "-qb", "feat/added", added));
  await watcherIsAlive(added, "feat/added");
});

test("joining older commits into one at once stays silent", async () => {
  const folder = join(temp, "joining");
  git(repo, "worktree", "add", "-qb", "feat/joining", folder);
  for (const path of ["crates/a/src/one.rs", "crates/a/src/joined.rs"]) {
    write(folder, path, "joined\n");
    commit(folder);
  }
  assert.deepEqual(await editsOf(() => {
    git(folder, "reset", "-q", "--soft", "HEAD~2");
    commit(folder);
  }), []);
  await watcherIsAlive(folder, "feat/joining");
});

test("a watched worktree can be removed", async () => {
  const folder = join(temp, "leaving");
  git(repo, "worktree", "add", "-qb", "feat/leaving", folder);
  await settle();
  await watcherIsAlive(folder, "feat/leaving");
  const watching = () => page.events.findLast((event) => event.name === "changes").watching;
  const many = watching();
  git(repo, "worktree", "remove", "--force", folder);
  assert.equal(existsSync(folder), false);
  await until("one worktree less", () => watching() === many - 1);
  write(work, "crates/a/src/one.rs", "still here\n");
  await until("an edit elsewhere", () => page.edits().at(-1) === "topic crates/a/src/one.rs");
});

test("HTTP gives the page and the events, and nothing private", async () => {
  const ask = (path, options) => new Promise((done, fail) => request(`${server.url}${path}`, options, (answer) => {
    let body = "";
    answer.on("data", (text) => { body += text; }).on("end", () => done({ status: answer.statusCode, headers: answer.headers, body }));
  }).on("error", fail).end());

  const main = await ask("");
  assert.equal(main.status, 200);
  assert.equal(main.body, PAGE.replaceAll("\r\n", "\n"));
  const hash = (text) => `'sha256-${createHash("sha256").update(text).digest("base64")}'`;
  assert.equal(main.headers["content-security-policy"], `default-src 'none'; script-src ${hash("\nlet a = 1;\n")}; `
    + `style-src ${hash("\nb { color: red }\n")}; connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`);

  const others = [
    [404, await ask("server.mjs")],
    [404, await ask("..%2f..%2fREADME.md")],
    [405, await ask("", { method: "POST" })],
    [403, await ask("", { headers: { host: "evil.example" } })],
    [403, await ask("events", { headers: { host: "127.0.0.1.evil.example" } })],
    [200, await ask("", { headers: { host: "pc.tail1234.ts.net" } })],
  ];
  for (const [status, answer] of others) {
    assert.equal(answer.status, status);
    assert.equal(answer.headers["x-content-type-options"], "nosniff");
    assert.equal(answer.headers["referrer-policy"], "no-referrer");
    assert.equal(answer.headers["cross-origin-resource-policy"], "same-origin");
    assert.equal(answer.headers["cache-control"], "no-store");
    assert.equal(answer.headers["access-control-allow-origin"], undefined);
  }

  // A broken audit file must not send its error text either.
  writeFileSync(auditFile, "SECRET-FINDING {");
  await until("a map without findings", () => page.map().audit === null);
  const late = await visit(server.url);
  await until("both events", () => late.events.length >= 2);
  assert.deepEqual(late.events.map((event) => [event.name, event.first]), [["map", undefined], ["changes", true]]);
  assert.deepEqual(late.events[1].changes.map((change) => `${change.branch} ${change.path}`), page.edits());

  const everything = [page.bytes, late.bytes, ...[main, ...others.map(([, answer]) => answer)]
    .map((answer) => JSON.stringify(answer.headers) + answer.body)].join("\n").toLowerCase();
  for (const secret of [basename(temp), tmpdir(), userInfo().username, "SECRET", git(repo, "rev-parse", "main")]) {
    for (const form of [secret, secret.replaceAll("\\", "/"), JSON.stringify(secret).slice(1, -1)]) {
      assert.ok(!everything.includes(form.toLowerCase()), `"${form}" left the server`);
    }
  }
});
