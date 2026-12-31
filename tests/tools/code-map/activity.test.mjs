// The paths of the agents: real worktrees, and logs written the way Claude, Codex and Gemini write them.
// Run: node --test tests/tools/code-map/activity.test.mjs

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { appendFileSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { request } from "node:http";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { startServer } from "../../../tools/code-map/server.mjs";

const temp = realpathSync.native(mkdtempSync(join(tmpdir(), "code-map-steps-")));
const repo = join(temp, "repo");
const work = join(temp, "work");
const logs = ["claude", "codex", "gemini"].map((kind) => ({ kind, folder: join(temp, "logs", kind) }));
const ONE = "crates/a/src/one.rs";
const TWO = "crates/a/src/two.rs";
let server;
let page;

const git = (folder, ...args) => execFileSync("git", args, { cwd: folder, stdio: "pipe", windowsHide: true });
function write(file, text) {
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, text);
}
async function until(what, check) {
  for (const end = Date.now() + 10_000; Date.now() < end; await sleep(20)) if (check()) return;
  assert.fail(`waited 10 seconds for: ${what}`);
}

/** Every byte a visitor gets, and the events with steps in it. */
async function visit() {
  const visitor = { bytes: "" };
  const answer = await new Promise((done, fail) => request(`${server.url}events`, done).on("error", fail).end());
  answer.on("error", () => {}).setEncoding("utf8").on("data", (text) => { visitor.bytes += text; });
  visitor.events = () => [...visitor.bytes.matchAll(/^event: steps\ndata: (.*)\n\n/gm)].map((match) => JSON.parse(match[1]));
  await until("the remembered steps", () => visitor.events().length);
  return visitor;
}

const claude = (cwd, name, input, time = Date.now()) => `${JSON.stringify({
  type: "assistant", cwd, timestamp: new Date(time).toISOString(),
  message: { content: [{ type: "text", text: "SECRET" }, { type: "tool_use", id: "x", name, input }] },
})}\n`;
const codex = (item) => `${JSON.stringify({
  timestamp: new Date().toISOString(), type: "event_msg", payload: { type: "item_completed", item: { id: "x", ...item } },
})}\n`;
const gemini = (...calls) => `${JSON.stringify({
  created_at: new Date().toISOString(),
  tool_calls: calls.map(([name, args]) => ({
    name, args: Object.fromEntries(Object.entries(args).map(([key, value]) => [key, JSON.stringify(value)])),
  })),
})}\n`;

/** Adds text to a log and gives the steps up to the marker step that follows it: `agent branch task path`. */
async function stepsOf(kind, name, text) {
  const from = page.events().length;
  appendFileSync(join(temp, "logs", kind, name), text);
  // Another agent looks at a file nobody else touches, after the server has read the text.
  const isMark = (step) => step.path === "crates/a/src/mark.rs";
  const steps = () => page.events().slice(from).flatMap((event) => event.steps);
  await sleep(150);
  appendFileSync(join(temp, "logs/claude/mark.jsonl"), claude(repo, "Read", { file_path: join(repo, "crates/a/src/mark.rs") }));
  await until("the marker step", () => steps().some(isMark));
  return steps().filter((step) => !isMark(step)).map((step) => `${step.branch} ${step.task} ${step.path}`);
}

before(async () => {
  mkdirSync(repo);
  git(repo, "init", "-qb", "main");
  for (const path of [ONE, TWO, "crates/a/src/mark.rs", "apps/native/src/main.rs", "tools/x.mjs"]) write(join(repo, path), "a\n");
  write(join(repo, "SECRET-notes.md"), "a\n");
  write(join(repo, "apps/ui-workbench/src/main.rs"), "a\n");
  write(join(repo, "apps/native/src/theme.rs"), "original\n");
  write(join(repo, "crates/a/src/tied.rs"), "original\n");
  for (const file of ["architecture.rs", "busy_guard.rs"]) write(join(repo, "crates/dawsu-test-support/tests", file), "a\n");
  git(repo, "add", "-A");
  git(repo, "-c", "user.name=a", "-c", "user.email=a@example.com", "-c", "commit.gpgsign=false", "commit", "-qm", "x");
  git(repo, "update-ref", "refs/remotes/origin/main", "main");
  git(repo, "worktree", "add", "-qb", "feat/work", work);
  for (const { folder } of logs) mkdirSync(folder, { recursive: true });
  write(join(temp, "index.html"), "");
  server = await startServer({ repo, port: 0, audit: join(temp, "none.json"), page: join(temp, "index.html"), logs });
  await server.settle(); // a branch is known after the first look
  page = await visit();
});

after(async () => {
  await server?.close();
  rmSync(temp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

test("the log of each tool gives the steps of its agent", async () => {
  const [first, second] = [claude(work, "Edit", { file_path: join(work, ONE) }), claude(work, "Write", { file_path: join(work, "crates/a/src/deep/new.rs") })];
  assert.deepEqual(await stepsOf("claude", "one.jsonl", claude(work, "Read", { file_path: join(work, TWO) })
    + claude(work, "Grep", { pattern: "SECRET", path: join(work, "crates/a") }) + first + second.slice(0, 40)),
  [`feat/work read ${TWO}`, "feat/work search crates/a", `feat/work edit ${ONE}`]);
  assert.deepEqual(await stepsOf("claude", "one.jsonl", second.slice(40)), ["feat/work edit crates/a/src"], "the second half of a line");

  assert.deepEqual(await stepsOf("codex", "two.jsonl", codex({ type: "CommandExecution", cwd: pathToFileURL(work).href, command: ["bash", "-lc", `cat ${ONE}`] })
    + codex({ type: "FileChange", changes: { [join(repo, TWO)]: { type: "update", unified_diff: "SECRET" } } })),
  [`feat/work read ${ONE}`, `main edit ${TWO}`]);

  mkdirSync(join(temp, "logs/gemini/chat"));
  assert.deepEqual(await stepsOf("gemini", "chat/transcript.jsonl", gemini(["read_file", { Path: join(work, ONE) }], ["edit_file", { Path: join(work, TWO) }],
    ["run_command", { CommandLine: "rg SECRET crates/a/src" }])),
  [`feat/work read ${ONE}`, `feat/work edit ${TWO}`, "feat/work search crates/a/src"]);
  assert.deepEqual(await stepsOf("gemini", "chat/transcript_full.jsonl", gemini(["read_file", { Path: join(work, ONE) }])), []);

  const agents = new Map(page.events().flatMap((event) => event.steps).filter((step) => step.path !== "crates/a/src/mark.rs")
    .map((step) => [`${step.agent} ${step.branch} ${step.task} ${step.path}`, step.agent]));
  assert.equal(new Set(agents.values()).size, 3, "three logs are three agents");
});

test("commands are taken apart", async () => {
  const slashes = work.replaceAll("\\", "/");
  const bash = process.platform === "win32" ? slashes.replace(/^([A-Z]):/i, (_, drive) => `/${drive.toLowerCase()}`) : slashes;
  const run = (command, cwd = work) => stepsOf("claude", "commands.jsonl", claude(cwd, "Bash", { command }));

  assert.deepEqual(await run(`cd ${bash} && sed -n 1,80p ${ONE} | grep x`, repo), [`feat/work read ${ONE}`]);
  assert.deepEqual(await run("cat one.rs && head ../../../tools/x.mjs", join(work, "crates/a/src")), [`feat/work read ${ONE}`, "feat/work read tools/x.mjs"]);
  assert.deepEqual(await run(`git show origin/main:${ONE}; rg "a|b" crates/a/src; grep -n x ${ONE}:12`),
    [`feat/work read ${ONE}`, "feat/work search crates/a/src", `feat/work search ${ONE}`]);
  assert.deepEqual(await run("cargo test -p a -p dawsu-native && node --test tools/x.mjs"),
    ["feat/work test crates/a", "feat/work test apps/native", "feat/work test tools/x.mjs"]);
  assert.deepEqual(await run(`sed -i 's/a/b/' ${ONE} ${ONE}\nperl -pi -e 1 '${TWO}'`), [`feat/work edit ${ONE}`, `feat/work edit ${TWO}`]);
  assert.deepEqual(await run(`cat "${join(repo, ONE)}"; cat ${TWO}; cat ${slashes}/${ONE}`, temp),
    [`main read ${ONE}`, `main read ${TWO}`, `feat/work read ${ONE}`], "two worktrees in one log");
  assert.deepEqual(await run(`cat ${ONE}; cargo test -p a`, temp), [], "another project with the same folder names");
});

test("nothing private leaves, and a new visitor gets the last 5 minutes", async () => {
  write(join(temp, "SECRET-outside.rs"), "SECRET\n");
  assert.deepEqual(await stepsOf("claude", "private.jsonl", claude(work, "Read", { file_path: join(temp, "SECRET-outside.rs") })
    + claude(work, "Read", { file_path: join(work, "SECRET-notes.md") })
    + claude(work, "Edit", { file_path: join(work, "SECRET-folder/SECRET.rs"), new_string: "SECRET" })
    + claude(work, "Grep", { path: join(work, "SECRET-folder") })
    + claude(work, "Bash", { command: `SECRET=1 cat SECRET-notes.md ../SECRET-outside.rs crates/a/SECRET.rs && echo SECRET ${ONE}`, description: "SECRET" })
    + "SECRET is no JSON\n"
    + claude(work, "Read", { file_path: join(work, TWO) }, Date.now() - 6 * 60_000)), [`feat/work read ${ONE}`]);

  const late = await visit();
  const all = page.events().flatMap((event) => event.steps);
  assert.equal(late.events()[0].first, true);
  assert.deepEqual(late.events()[0].steps, all.sort((a, b) => a.time - b.time));
  assert.deepEqual(Object.keys(all[0]), ["agent", "branch", "task", "path", "time"]);
  for (const secret of ["secret", basename(temp).toLowerCase()]) assert.ok(!(page.bytes + late.bytes).toLowerCase().includes(secret), `${secret} left the server`);
});

test("a file that a script changes becomes an edit of the agent that named it", async () => {
  const command = `python - <<'EOF'\nopen('${ONE}', 'w').write('b')\nEOF\nnode tools/verify-handoff.mjs tools/x.mjs`;
  assert.deepEqual(await stepsOf("claude", "script.jsonl", claude(work, "Bash", { command })),
    [`feat/work read ${ONE}`, "feat/work test tools/x.mjs"]);
  const from = page.events().length;
  const { agent } = page.events().flatMap((event) => event.steps).findLast((step) => step.path === ONE);

  write(join(work, "crates/a/src/unnamed.rs"), "b\n");
  write(join(work, "apps/native/src/main.rs"), "b\n");
  write(join(work, ONE), "b\n");
  await until("the edit", () => page.events().length > from);
  await server.settle();
  write(join(work, ONE), "c\n"); // the newest step is an edit already
  await server.settle();
  assert.deepEqual(await stepsOf("claude", "script.jsonl", ""), []);
  const steps = page.events().slice(from).flatMap((event) => event.steps).filter((step) => step.path !== "crates/a/src/mark.rs");
  assert.deepEqual(steps.map(({ time, ...step }) => step), [{ agent, branch: "feat/work", task: "edit", path: ONE }]);
});

test("an inferred edit keeps a new file's activity on its known folder", async () => {
  const file = join(work, "crates/a/src/not-on-map.rs");
  assert.deepEqual(await stepsOf("claude", "folder.jsonl", claude(work, "Read", { file_path: file })), ["feat/work read crates/a/src"]);
  const from = page.events().length;
  write(file, "new file\n");
  await server.settle();
  await stepsOf("claude", "folder.jsonl", "");
  const edits = page.events().slice(from).flatMap(event => event.steps).filter(step => step.task === "edit");
  assert.deepEqual(edits.map(step => step.path), ["crates/a/src"]);
});

test("a log line that comes after the change still makes it an edit", async () => {
  const file = "apps/native/src/main.rs";
  const times = () => [...page.bytes.matchAll(/"branch":"feat\/work","path":"apps\/native\/src\/main\.rs","time":(\d+)/g)].map((match) => Number(match[1]));
  const before = times().length;
  write(join(work, file), "late\n");
  await until("the change", () => times().length > before);
  const changed = times().at(-1);
  const read = (time) => stepsOf("claude", "late.jsonl", claude(work, "Read", { file_path: join(work, file) }, time));

  assert.deepEqual(await read(changed + 1), [`feat/work read ${file}`], "named after the change");
  assert.deepEqual(await read(changed - 1), [`feat/work read ${file}`, `feat/work edit ${file}`]);
  const steps = page.events().flatMap((event) => event.steps).filter((step) => step.path === file);
  assert.deepEqual(steps.map((step) => step.time), [changed + 1, changed - 1, changed]);
  assert.equal(new Set(steps.map((step) => step.agent)).size, 1);
});

test("live and replayed steps put an inferred edit after its same-time read", async () => {
  const file = "crates/a/src/tied.rs";
  write(join(work, file), "changed\n");
  const change = () => [...page.bytes.matchAll(/^event: changes\ndata: (.*)$/gm)]
    .flatMap(match => JSON.parse(match[1]).changes).find(item => item.path === file);
  await until("the watched change", change);
  const { time } = change();
  await stepsOf("claude", "tied.jsonl", claude(work, "Bash", { command: "cargo test -p a" }, time + 1)
    + claude(work, "Read", { file_path: file }, time));
  const agent = page.events().flatMap(event => event.steps).find(step => step.path === file).agent;
  for (const visitor of [page, await visit()]) {
    const steps = visitor.events().flatMap(event => event.steps).filter(step => step.agent === agent);
    assert.deepEqual(steps.map(step => [step.task, step.path]), [["read", file], ["edit", file], ["test", "crates/a"]]);
  }
});

test("odd calls do not hide the others", async () => {
  const cutOff = JSON.parse(gemini(["read_file", { Path: join(work, TWO) }], ["run_command", { CommandLine: `cat ${ONE} && echo and much more` }]));
  cutOff.tool_calls[1].args.CommandLine = cutOff.tool_calls[1].args.CommandLine.slice(0, -10);
  assert.deepEqual(await stepsOf("gemini", "chat/transcript.jsonl", `${JSON.stringify(cutOff)}\n`), [`feat/work read ${TWO}`, `feat/work read ${ONE}`]);

  const line = JSON.parse(claude(work, "Bash", { command: `echo xx:file:bar && cat ${ONE}` }));
  line.message.content.push({ type: "tool_use", id: "y", name: "Read", input: { file_path: "file://%" } },
    { type: "tool_use", id: "z", name: "Read", input: { file_path: join(work, TWO) } });
  assert.deepEqual(await stepsOf("claude", "odd.jsonl", `${JSON.stringify(line)}\n`), [`feat/work read ${ONE}`, `feat/work read ${TWO}`]);

  for (const command of ["Set-Location -Path crates/a/src; cat one.rs", "cd -P crates/a/src && cat one.rs"]) {
    assert.deepEqual(await stepsOf("claude", "odd.jsonl", claude(work, "PowerShell", { command })), [`feat/work read ${ONE}`], command);
  }
});

test("a script can name two distinct files that share one box on the old map", async () => {
  const wrapper = "apps/gui/src/theme.rs", shared = "crates/dawsu-ui/src/theme.rs";
  const mapped = "apps/native/src/theme.rs";
  const from = page.events().length;
  await stepsOf("claude", "reader.jsonl", claude(work, "Read", { file_path: wrapper }));
  const command = `python sync.py ${shared} ${wrapper} ${wrapper}`;
  await stepsOf("claude", "sync.jsonl", claude(work, "Bash", { command }));
  write(join(work, wrapper), "desktop wrapper\n");
  await server.settle();
  await stepsOf("claude", "sync.jsonl", "");
  const steps = page.events().slice(from).flatMap(event => event.steps).filter(step => step.path === mapped);
  const [reader, script] = steps;
  assert.notEqual(reader.agent, script.agent);
  assert.deepEqual(steps.filter(step => step.task === "edit").map(step => step.agent), [script.agent]);
  assert.equal(steps.filter(step => step.task === "read").length, 3, "only the repeated wrapper is a duplicate");
});

test("direct paths and Cargo packages follow moves in either direction", async () => {
  const before = ["apps/native", "apps/ui-workbench", "crates/dawsu-test-support/tests"];
  const after = ["apps/gui", "tests/ui-workbench", "tests/architecture"];
  // Keep the agent's steps separate from the main checkout that commits the moves below.
  const direct = ([gui, bench, tests]) => stepsOf("claude", "moves.jsonl",
    claude(work, "Bash", { command: `rg fn ${gui}/src/main.rs ${tests}/architecture.rs ${tests}/SECRET.rs ${gui}-extra/src/main.rs` })
    + claude(work, "Read", { file_path: join(work, bench, "src/main.rs") })
    + claude(work, "Edit", { file_path: join(work, tests, "busy_guard.rs") })
    + claude(work, "Write", { file_path: join(work, gui, "src/main.rs/SECRET.rs") }));
  const expected = ([gui, bench, tests]) => [
    `feat/work search ${gui}/src/main.rs`, `feat/work search ${tests}/architecture.rs`, `feat/work read ${bench}/src/main.rs`,
    `feat/work edit ${tests}/busy_guard.rs`, `feat/work edit ${gui}/src`,
  ];
  const first = await direct(after);
  const shared = "crates/dawsu-ui/src/theme.rs";
  const wrapper = "apps/gui/src/theme.rs";
  const lastReader = () => page.events().flatMap(event => event.steps).findLast(step => step.path === "apps/native/src/theme.rs").agent;
  await stepsOf("claude", "wrapper.jsonl", claude(work, "Bash", { command: `python tool.py ${wrapper}` }));
  const wrapperAgent = lastReader();
  const theme = (path) => stepsOf("claude", "theme.jsonl", claude(work, "Read", { file_path: join(work, path) }));
  const onOldMap = await theme(shared);
  const sharedAgent = lastReader();
  const run = () => stepsOf("claude", "workbench.jsonl", claude(repo, "Bash", { command: "cargo test -p dawsu-ui-workbench --package dawsu-native" }));
  const old = await run();
  git(repo, "mv", "apps/native", "apps/gui");
  mkdirSync(join(repo, "crates/dawsu-ui/src"), { recursive: true });
  git(repo, "mv", "apps/gui/src/theme.rs", shared);
  write(join(repo, "apps/gui/src/theme.rs"), "desktop wrapper\n");
  git(repo, "add", "apps/gui/src/theme.rs");
  mkdirSync(join(repo, "tests"));
  git(repo, "mv", "apps/ui-workbench", "tests/ui-workbench");
  git(repo, "mv", before[2], after[2]);
  git(repo, "-c", "user.name=a", "-c", "user.email=a@example.com", "-c", "commit.gpgsign=false", "commit", "-qm", "move");
  git(repo, "update-ref", "refs/remotes/origin/main", "main");
  await server.settle();
  await until("moved workbench on the map", () => /^event: map\ndata: .*tests\/ui-workbench\/src\/main\.rs/m.test(page.bytes));
  write(join(work, wrapper), "new wrapper\n");
  await server.settle();
  await stepsOf("claude", "wrapper.jsonl", "");
  for (const visitor of [page, await visit()]) {
    const events = visitor.events();
    const steps = events.slice(events.findLastIndex(event => event.first)).flatMap(event => event.steps);
    const activity = agent => steps.filter(step => step.agent === agent).map(step => `${step.task} ${step.path}`);
    assert.deepEqual(activity(wrapperAgent), [`read ${wrapper}`, `edit ${wrapper}`]);
    assert.deepEqual(activity(sharedAgent), [`read ${shared}`]);
    assert.doesNotMatch(visitor.bytes, /SECRET|code-map-steps-/i);
  }
  assert.deepEqual([old, await run()], [
    ["main test apps/ui-workbench", "main test apps/native"],
    ["main test tests/ui-workbench", "main test apps/gui"],
  ]);
  assert.deepEqual([first, await direct(before)], [expected(before), expected(after)]);
  assert.deepEqual(onOldMap, ["feat/work read apps/native/src/theme.rs"]);
  assert.deepEqual(await theme("apps/native/src/theme.rs"), [`feat/work read ${shared}`]);
  assert.deepEqual(await theme("apps/gui/src/theme.rs"), ["feat/work read apps/gui/src/theme.rs"]);

  await checkScriptEdit(work, work, "feat/work", "apps/ui-workbench/src/main.rs", "tests/ui-workbench/src/main.rs");
});

test("a reader in another detached worktree cannot claim a script edit", async () => {
  const writer = join(temp, "SECRET-writer"), reader = join(temp, "SECRET-reader");
  for (const folder of [writer, reader]) git(repo, "worktree", "add", "--detach", folder);
  await server.settle();
  await checkScriptEdit(writer, reader, null, TWO, TWO);
});

async function checkScriptEdit(writer, reader, branch, file, mapped) {
  const reads = [`${branch} read ${mapped}`];
  assert.deepEqual(await stepsOf("claude", "script-move.jsonl", claude(writer, "Bash", { command: `python tool.py ${file}` })), reads);
  const lastReader = () => page.events().flatMap(event => event.steps).findLast(step => step.path === mapped).agent;
  const agent = lastReader();
  assert.deepEqual(await stepsOf("claude", "reader.jsonl", claude(reader, "Bash", { command: `git show HEAD:${mapped}` })), reads);
  assert.notEqual(lastReader(), agent);
  write(join(writer, file), "script edit\n");
  await server.settle();
  await stepsOf("claude", "script-move.jsonl", "");
  for (const visitor of [page, await visit()]) {
    const edits = visitor.events().flatMap(event => event.steps)
      .filter(step => step.task === "edit" && step.path === mapped && step.branch === branch);
    assert.deepEqual(edits.map(({ time, ...step }) => step), [{ agent, branch, task: "edit", path: mapped }]);
    assert.doesNotMatch(visitor.bytes, /SECRET|code-map-steps-/i);
    for (const [, data] of visitor.bytes.matchAll(/^event: changes\ndata: (.*)$/gm)) {
      for (const change of JSON.parse(data).changes) assert.deepEqual(Object.keys(change), ["branch", "path", "time"]);
    }
  }
}

test("a new branch on the same commit counts at once", async () => {
  await server.settle();
  git(work, "switch", "-qc", "feat/fresh");
  assert.deepEqual(await stepsOf("claude", "fresh.jsonl", claude(work, "Read", { file_path: join(work, ONE) })), [`feat/fresh read ${ONE}`]);
});
