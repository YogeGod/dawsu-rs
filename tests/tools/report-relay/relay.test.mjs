// Run: node --test tests/tools/report-relay/relay.test.mjs  (Node 20+; no network, fetch is stubbed)
import { test } from "node:test";
import assert from "node:assert/strict";
import { handle, stripUserNames, quietMentions, LIMITS, TICKET_SECONDS } from "../../../tools/report-relay/src/relay.js";

const PNG = "iVBORw0KGgoAAAANSUhEUg==";
const NOW = () => new Date("2026-12-12T10:00:00Z");

/** A Workers KV stand-in: get, put and delete on a Map. */
function kv() {
  const map = new Map();
  return { map, get: async (k) => map.get(k) ?? null, put: async (k, v) => void map.set(k, v), delete: async (k) => void map.delete(k) };
}

function env(extra = {}) {
  const REPORT_LIMIT = { limit: async () => ({ success: true }) };
  return {
    ISSUES_TOKEN: "issues-secret",
    ISSUE_REPO: "YogeGod/dawsu-rs",
    MEDIA_TOKEN: "media-secret",
    MEDIA_REPO: "YogeGod/dawsu-report-media",
    REPORT_LIMIT,
    RELAY_STATE: kv(),
    ...extra,
  };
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
  const body = JSON.stringify(value);
  const length = String(Buffer.byteLength(body));
  return new Request(`https://relay.example${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", "content-length": length, "cf-connecting-ip": "1.2.3.4", ...headers },
    body,
  });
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

const COMMENT = [201, { id: 1 }];

test("a report that asks for a picture gets a one-use ticket, and /media adds the picture to that issue", async () => {
  const e = env();
  const { fetch, calls } = stub([ISSUE, MEDIA, COMMENT]);
  const res = await handle(post("/report", { kind: "idea", title: "[idea] Dark mode", body: "x", screenshot: true }), e, { fetch, now: NOW });
  assert.equal(res.status, 201);
  const { upload_ticket: ticket, number } = await res.json();
  assert.equal(number, 9);
  assert.match(ticket, /^[0-9a-f-]{36}$/);
  assert.deepEqual(calls[0].body.labels, ["idea", "from-helper", "anonymous"]);

  const up = await handle(post("/media", { ticket, png: PNG }), e, { fetch, now: NOW });
  assert.equal(up.status, 201);
  assert.match((await up.json()).url, /^https:\/\/raw\.githubusercontent\.com\/YogeGod\/dawsu-report-media\//);
  assert.match(calls[1].url, /^https:\/\/api\.github\.com\/repos\/YogeGod\/dawsu-report-media\/contents\/reports\/2026-12\/.+\.png$/);
  assert.equal(calls[1].init.method, "PUT");
  assert.equal(calls[1].init.headers.authorization, "Bearer media-secret", "the media token only writes the media repo");
  assert.equal(calls[1].body.content, PNG);
  assert.equal(calls[2].url, "https://api.github.com/repos/YogeGod/dawsu-rs/issues/9/comments", "the picture goes on the report it came with");
  assert.match(calls[2].body.body, /!\[Screenshot of the dawsu! window\]\(https:\/\/raw\.githubusercontent\.com\//);

  const again = await handle(post("/media", { ticket, png: PNG }), e, { fetch, now: NOW });
  assert.equal(again.status, 403, "a ticket works once");
  assert.equal(calls.length, 3);
});

test("a report without a picture gets no ticket", async () => {
  const { fetch } = stub([ISSUE]);
  const res = await handle(post("/report", { kind: "bug", title: "t", body: "b", screenshot: false }), env(), { fetch, now: NOW });
  assert.equal((await res.json()).upload_ticket, undefined);
});

test("/media refuses a picture without a ticket, with a made-up one, or with an old one", async () => {
  const e = env();
  const { fetch, calls } = stub([ISSUE]);
  const res = await handle(post("/report", { kind: "bug", title: "t", body: "b", screenshot: true }), e, { fetch, now: NOW });
  const { upload_ticket: ticket } = await res.json();
  const later = () => new Date(NOW().getTime() + (TICKET_SECONDS + 1) * 1000);
  assert.equal((await handle(post("/media", { png: PNG }), e, { fetch, now: NOW })).status, 403);
  assert.equal((await handle(post("/media", { ticket: crypto.randomUUID(), png: PNG }), e, { fetch, now: NOW })).status, 403);
  assert.equal((await handle(post("/media", { ticket, png: PNG }), e, { fetch, now: later })).status, 403, "a ticket ends after TICKET_SECONDS");
  assert.equal(calls.length, 1, "nothing reaches the media repository");
});

test("the daily total stops reports and pictures from all callers", async () => {
  const e = env({ REPORTS_PER_DAY: "2", MEDIA_PER_DAY: "1" });
  const { fetch, calls } = stub([ISSUE, ISSUE, MEDIA, COMMENT]);
  const report = () => post("/report", { kind: "bug", title: "t", body: "b", screenshot: true });
  const first = await (await handle(report(), e, { fetch, now: NOW })).json();
  const second = await (await handle(report(), e, { fetch, now: NOW })).json();
  assert.equal((await handle(report(), e, { fetch, now: NOW })).status, 429, "the third report today");
  assert.equal((await handle(post("/media", { ticket: first.upload_ticket, png: PNG }), e, { fetch, now: NOW })).status, 201);
  assert.equal((await handle(post("/media", { ticket: second.upload_ticket, png: PNG }), e, { fetch, now: NOW })).status, 429, "the second picture today");
  assert.equal(calls.length, 4);
  const tomorrow = () => new Date("2026-12-13T10:00:00Z");
  const { fetch: fetch2 } = stub([ISSUE]);
  assert.equal((await handle(report(), e, { fetch: fetch2, now: tomorrow })).status, 201, "a new day starts a new count");
});

test("user names in paths are taken out of the title and body", async () => {
  const { fetch, calls } = stub([ISSUE]);
  await handle(post("/report", { kind: "bug", title: "[bug] C:\\Users\\Alice\\x fails", body: "map at C:/Users/Alice/osu!/Songs and /home/bob/x and /Users/carol/y" }), env(), { fetch, now: NOW });
  assert.equal(calls[0].body.title, "[bug] C:\\Users\\<user>\\x fails");
  assert.equal(calls[0].body.body, "map at C:/Users/<user>/osu!/Songs and /home/<user>/x and /Users/<user>/y");
  assert.equal(stripUserNames("D:\\users\\Bob Smith"), "D:\\users\\<user> Smith", "stops at a space; the app strips the full name first");
});

test("@mentions in the title and body ping nobody", async () => {
  const { fetch, calls } = stub([ISSUE]);
  await handle(post("/report", { kind: "bug", title: "[bug] @octocat look", body: "cc @YogeGod and @org/team, mail me at a@b.com\n@start" }), env(), { fetch, now: NOW });
  assert.equal(calls[0].body.title, "[bug] @\u200boctocat look");
  assert.equal(calls[0].body.body, "cc @\u200bYogeGod and @\u200borg/team, mail me at a@b.com\n@\u200bstart");
  assert.equal(quietMentions("`@code` stays"), "`@code` stays", "inside code it is no mention");
});

test("the app's charset in content-type is fine", async () => {
  const { fetch } = stub([ISSUE]);
  const res = await handle(post("/report", { kind: "bug", title: "t", body: "b" }, { "content-type": "application/json; charset=utf-8" }), env(), { fetch, now: NOW });
  assert.equal(res.status, 201);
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
    [post("/report", { kind: "bug", title: "t", body: "b", screenshot: PNG }), 400],
    [post("/media", { png: "not png" }), 400],
    [new Request("https://relay.example/report", { method: "GET" }), 405],
    [post("/other", {}), 404],
    [new Request("https://relay.example/report", { method: "POST", headers: { "content-type": "application/json", "content-length": "9" }, body: "{not json" }), 400],
    [new Request("https://relay.example/report", { method: "POST", headers: { "content-type": "application/json" }, body: "{}" }), 411],
    [post("/report", { kind: "bug", title: "t", body: "b" }, { "content-type": "text/plain" }), 415],
    [post("/report", { kind: "bug", title: "t", body: "b" }, { "content-type": "application/x-www-form-urlencoded" }), 415],
  ];
  for (const [req, status] of cases) assert.equal((await handle(req, env(), { fetch, now: NOW })).status, status, req.url);
  assert.equal(calls.length, 0);
});

test("without its secrets or its rate limit the relay says it is not set up", async () => {
  const { fetch, calls } = stub([]);
  const req = () => post("/report", { kind: "bug", title: "t", body: "b" });
  assert.equal((await handle(req(), env({ ISSUES_TOKEN: "" }), { fetch, now: NOW })).status, 503);
  assert.equal((await handle(req(), env({ REPORT_LIMIT: undefined }), { fetch, now: NOW })).status, 503, "never runs without a per-IP limit");
  assert.equal((await handle(req(), env({ RELAY_STATE: undefined }), { fetch, now: NOW })).status, 503, "never runs without a daily total");
  assert.equal(calls.length, 0);
});

test("the app's exact request is taken, and its answer has the fields the app reads", async () => {
  // As dawsu-test-helper send_anonymous builds it: kind word, "[kind] first line", body with the
  // footer and marker, screenshot false when the public upload is not ticked. The app reads `url`
  // and `number` back, and `upload_ticket` when it asked for one.
  const body = "### What happened\n\nPlay does nothing\n" + "é".repeat(60_000) + "\n---\nSent from the dawsu! test helper, without a GitHub account.\n<!-- dawsu-helper:bug -->\n";
  const { fetch, calls } = stub([ISSUE]);
  const res = await handle(post("/report", { kind: "bug", title: "[bug] Play does nothing", body, screenshot: false }), env(), { fetch, now: NOW });
  assert.equal(res.status, 201, "a body at the app's 60,000-character cap plus the footer fits");
  const answer = await res.json();
  assert.equal(typeof answer.url, "string");
  assert.equal(typeof answer.number, "number");
  assert.match(calls[0].body.body, /<!-- dawsu-helper:bug -->/);
});

test("a GitHub failure is a 502 and never echoes a token", async () => {
  const { fetch } = stub([[401, { message: "Bad credentials" }]]);
  const res = await handle(post("/report", { kind: "bug", title: "t", body: "b" }), env(), { fetch, now: NOW });
  assert.equal(res.status, 502);
  assert.doesNotMatch(await res.text(), /secret/);
});
