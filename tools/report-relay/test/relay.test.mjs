// Run: node --test tools/report-relay/test/relay.test.mjs  (Node 20+; no network, fetch is stubbed)
import { test } from "node:test";
import assert from "node:assert/strict";
import { handle, stripUserNames, LIMITS } from "../src/relay.js";

const PNG = "iVBORw0KGgoAAAANSUhEUg==";
const NOW = () => new Date("2026-12-12T10:00:00Z");

function env(extra = {}) {
  const REPORT_LIMIT = { limit: async () => ({ success: true }) };
  return { ISSUES_TOKEN: "issues-secret", ISSUE_REPO: "YogeGod/dawsu-rs", MEDIA_TOKEN: "media-secret", MEDIA_REPO: "YogeGod/dawsu-report-media", REPORT_LIMIT, ...extra };
}

function stub(answers) {
  const calls = [];
  const fetch = async (url, init) => {
    calls.push({ url, init, body: init.body ? JSON.parse(init.body) : null });
    const [status, value] = answers.shift() ?? [500, {}];
    return new Response(JSON.stringify(value), { status });
  };
  return { fetch, calls };
}

function post(path, value, headers = {}) {
  return new Request(`https://relay.example${path}`, { method: "POST", headers: { "content-type": "application/json", "cf-connecting-ip": "1.2.3.4", ...headers }, body: JSON.stringify(value) });
}

const ISSUE = [201, { html_url: "https://github.com/YogeGod/dawsu-rs/issues/9", number: 9 }];
const MEDIA = [201, { content: { download_url: "https://raw.githubusercontent.com/YogeGod/dawsu-report-media/main/reports/2026-12/a.png" } }];

test("a report becomes an anonymous issue with the owner's token", async () => {
  const { fetch, calls } = stub([ISSUE]);
  const res = await handle(post("/report", { kind: "bug", title: "[bug] Play does nothing", body: "### What happened\n\nPlay does nothing" }), env(), { fetch, now: NOW });
  assert.equal(res.status, 201);
  assert.deepEqual(await res.json(), { url: "https://github.com/YogeGod/dawsu-rs/issues/9", number: 9 });
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, "https://api.github.com/repos/YogeGod/dawsu-rs/issues");
  assert.equal(calls[0].init.headers.authorization, "Bearer issues-secret");
  assert.deepEqual(calls[0].body.labels, ["bug", "from-helper", "anonymous"]);
});

test("the screenshot goes to the media repo and into the issue as an image", async () => {
  const { fetch, calls } = stub([MEDIA, ISSUE]);
  const res = await handle(post("/report", { kind: "idea", title: "[idea] Dark mode", body: "x", screenshot: PNG }), env(), { fetch, now: NOW });
  assert.equal(res.status, 201);
  assert.match(calls[0].url, /^https:\/\/api\.github\.com\/repos\/YogeGod\/dawsu-report-media\/contents\/reports\/2026-12\/.+\.png$/);
  assert.equal(calls[0].init.method, "PUT");
  assert.equal(calls[0].init.headers.authorization, "Bearer media-secret", "the media token only writes the media repo");
  assert.equal(calls[0].body.content, PNG);
  assert.match(calls[1].body.body, /!\[Screenshot of the dawsu! window\]\(https:\/\/raw\.githubusercontent\.com\//);
  assert.deepEqual(calls[1].body.labels, ["idea", "from-helper", "anonymous"]);
});

test("user names in paths are taken out of the title and body", async () => {
  const { fetch, calls } = stub([ISSUE]);
  await handle(post("/report", { kind: "bug", title: "[bug] C:\\Users\\Alice\\x fails", body: "map at C:/Users/Alice/osu!/Songs and /home/bob/x and /Users/carol/y" }), env(), { fetch, now: NOW });
  assert.equal(calls[0].body.title, "[bug] C:\\Users\\<user>\\x fails");
  assert.equal(calls[0].body.body, "map at C:/Users/<user>/osu!/Songs and /home/<user>/x and /Users/<user>/y");
  assert.equal(stripUserNames("D:\\users\\Bob Smith"), "D:\\users\\<user> Smith", "stops at a space; the app strips the full name first");
});

test("the rate limit answers 429 and sends nothing", async () => {
  const { fetch, calls } = stub([ISSUE]);
  const seenKeys = [];
  const REPORT_LIMIT = { limit: async ({ key }) => (seenKeys.push(key), { success: false }) };
  const res = await handle(post("/report", { kind: "bug", title: "t", body: "b" }), env({ REPORT_LIMIT }), { fetch, now: NOW });
  assert.equal(res.status, 429);
  assert.equal(calls.length, 0);
  assert.deepEqual(seenKeys, ["/report:1.2.3.4"]);
});

test("size caps answer 413", async () => {
  const { fetch, calls } = stub([ISSUE]);
  const big = await handle(post("/report", { kind: "bug", title: "t", body: "x".repeat(LIMITS.body + 1) }), env(), { fetch, now: NOW });
  assert.equal(big.status, 413);
  const huge = await handle(post("/report", { kind: "bug", title: "t", body: "b" }, { "content-length": String(LIMITS.request + 1) }), env(), { fetch, now: NOW });
  assert.equal(huge.status, 413);
  assert.equal(calls.length, 0);
});

test("bad input is refused before GitHub is called", async () => {
  const { fetch, calls } = stub([]);
  const cases = [
    [post("/report", { kind: "spam", title: "t", body: "b" }), 400],
    [post("/report", { kind: "bug", title: "", body: "b" }), 400],
    [post("/report", { kind: "bug", title: "t", body: "b", screenshot: "PHNjcmlwdD4=" }), 400],
    [post("/media", { png: "not png" }), 400],
    [new Request("https://relay.example/report", { method: "GET" }), 405],
    [post("/other", {}), 404],
    [new Request("https://relay.example/report", { method: "POST", body: "{not json" }), 400],
  ];
  for (const [req, status] of cases) assert.equal((await handle(req, env(), { fetch, now: NOW })).status, status, req.url);
  assert.equal(calls.length, 0);
});

test("without its secrets or its rate limit the relay says it is not set up", async () => {
  const { fetch, calls } = stub([]);
  const req = () => post("/report", { kind: "bug", title: "t", body: "b" });
  assert.equal((await handle(req(), env({ ISSUES_TOKEN: "" }), { fetch, now: NOW })).status, 503);
  assert.equal((await handle(req(), env({ REPORT_LIMIT: undefined }), { fetch, now: NOW })).status, 503, "never runs without a per-IP limit");
  assert.equal(calls.length, 0);
});

test("the app's exact request is taken, and its answer has the fields the app reads", async () => {
  // As dawsu-test-helper send_anonymous builds it: kind word, "[kind] first line", body with the
  // footer and marker, screenshot null when unticked. The app reads `url` and `number` back.
  const body = "### What happened\n\nPlay does nothing\n" + "é".repeat(60_000) + "\n---\nSent from the dawsu! test helper, without a GitHub account.\n<!-- dawsu-helper:bug -->\n";
  const { fetch, calls } = stub([ISSUE]);
  const res = await handle(post("/report", { kind: "bug", title: "[bug] Play does nothing", body, screenshot: null }), env(), { fetch, now: NOW });
  assert.equal(res.status, 201, "a body at the app's 60,000-character cap plus the footer fits");
  const answer = await res.json();
  assert.equal(typeof answer.url, "string");
  assert.equal(typeof answer.number, "number");
  assert.match(calls[0].body.body, /<!-- dawsu-helper:bug -->/);
});

test("/media returns the picture's address for signed-in testers", async () => {
  const { fetch } = stub([MEDIA]);
  const res = await handle(post("/media", { png: PNG }), env(), { fetch, now: NOW });
  assert.equal(res.status, 201);
  assert.match((await res.json()).url, /^https:\/\/raw\.githubusercontent\.com\/YogeGod\/dawsu-report-media\//);
});

test("a GitHub failure is a 502 and never echoes a token", async () => {
  const { fetch } = stub([[401, { message: "Bad credentials" }]]);
  const res = await handle(post("/report", { kind: "bug", title: "t", body: "b" }), env(), { fetch, now: NOW });
  assert.equal(res.status, 502);
  assert.doesNotMatch(await res.text(), /secret/);
});
