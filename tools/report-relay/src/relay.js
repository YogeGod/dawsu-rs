// dawsu! report relay: a Cloudflare Worker that puts public beta reports on GitHub for testers
// without a GitHub account (owner, 2026-12-12: "everything on the GitHub").
//
// POST /report  {kind, title, body, screenshot: bool}  -> 201 {url, number, upload_ticket?}
// POST /media   {ticket, png}                           -> 201 {url}   (the picture, added to that issue)
//
// /media takes a picture only with the one-use ticket that /report gave for the same report, at most
// TICKET_SECONDS later; a stranger cannot fill the media repository. The GitHub tokens live in Worker
// secrets (ISSUES_TOKEN, MEDIA_TOKEN), never in the app or this repository. Every request is
// rate-limited per IP address (REPORT_LIMIT binding) and counted against a daily total (RELAY_STATE
// KV binding), size-capped, and Windows, macOS and Linux user names in paths are replaced by <user>.

export const LIMITS = {
  title: 200,
  // GitHub takes 65,536 characters; the app caps its text at 60,000 and adds a footer.
  body: 65_000,
  // 4 MiB of PNG as base64.
  screenshot: Math.ceil((4 * 1024 * 1024) / 3) * 4,
  request: 6 * 1024 * 1024,
};

/** How long an upload ticket from /report stays good. */
export const TICKET_SECONDS = 600;
/** Daily totals for all callers together, when the Worker vars do not set them. */
export const DAILY_DEFAULTS = { report: 300, media: 100 };

const PNG_BASE64_START = "iVBORw0KGgo";
const KIND_LABEL = { bug: "bug", idea: "idea" };

/** Replaces the user name in Windows, macOS and Linux home paths with <user>. */
export function stripUserNames(text) {
  return String(text)
    .replace(/([A-Za-z]:[\\/]+(?:Users|Documents and Settings)[\\/]+)[^\\/\s"'<>`|]+/gi, "$1<user>")
    .replace(/(\/(?:Users|home)\/)[^/\s"'<>`|]+/g, "$1<user>");
}

/**
 * Stops GitHub @mentions: a zero-width space after an @ that starts a mention, so a report never
 * pings a user or a team. E-mail addresses (a letter before the @) stay as they are.
 */
export function quietMentions(text) {
  return String(text).replace(/(^|[^A-Za-z0-9_`])@(?=[A-Za-z0-9])/g, "$1@\u200b");
}

function json(status, value) {
  return new Response(JSON.stringify(value), { status, headers: { "content-type": "application/json" } });
}

function github(fetchImpl, token, url, method, body) {
  return fetchImpl(url, {
    method,
    headers: {
      authorization: `Bearer ${token}`,
      accept: "application/vnd.github+json",
      "x-github-api-version": "2022-11-28",
      "content-type": "application/json",
      "user-agent": "dawsu-report-relay",
    },
    body: JSON.stringify(body),
  });
}

function isPng(b64) {
  return typeof b64 === "string" && b64.length <= LIMITS.screenshot && b64.startsWith(PNG_BASE64_START) && /^[A-Za-z0-9+/]+={0,2}$/.test(b64);
}

/** Puts one PNG in the media repository; returns its web address. */
async function uploadPng(env, fetchImpl, b64, now) {
  const month = now.toISOString().slice(0, 7);
  const name = `${now.toISOString().replace(/[:.]/g, "-")}-${crypto.randomUUID().slice(0, 8)}.png`;
  const path = `reports/${month}/${name}`;
  const res = await github(fetchImpl, env.MEDIA_TOKEN, `https://api.github.com/repos/${env.MEDIA_REPO}/contents/${path}`, "PUT", {
    message: `Screenshot for a dawsu! report (${name})`,
    content: b64,
  });
  if (res.status !== 201 && res.status !== 200) throw new Error(`media upload: ${res.status}`);
  const out = await res.json();
  return out?.content?.download_url ?? `https://raw.githubusercontent.com/${env.MEDIA_REPO}/main/${path}`;
}

async function readJson(request) {
  // A body without its length could be endless: ask for the length first.
  const length = request.headers.get("content-length");
  if (length === null || !/^\d+$/.test(length)) return { noLength: true };
  const type = (request.headers.get("content-type") ?? "").split(";")[0].trim().toLowerCase();
  if (type !== "application/json") return { wrongType: true };
  if (Number(length) > LIMITS.request) return { tooBig: true };
  const text = await request.text();
  if (text.length > LIMITS.request) return { tooBig: true };
  try {
    return { value: JSON.parse(text) };
  } catch {
    return { bad: true };
  }
}

/**
 * Counts one request against today's total for its route. False when the total is reached.
 * KV is not atomic: two requests at the same moment can both pass, so the cap is approximate.
 */
async function underDailyCap(env, route, now) {
  const cap = Number(env[route === "/media" ? "MEDIA_PER_DAY" : "REPORTS_PER_DAY"] ?? DAILY_DEFAULTS[route === "/media" ? "media" : "report"]);
  const key = `count:${route}:${now.toISOString().slice(0, 10)}`;
  const count = Number((await env.RELAY_STATE.get(key)) ?? 0);
  if (count >= cap) return false;
  await env.RELAY_STATE.put(key, String(count + 1), { expirationTtl: 2 * 24 * 60 * 60 });
  return true;
}

/** Makes a one-use upload ticket for one issue. */
async function newTicket(env, issue, now) {
  const ticket = crypto.randomUUID();
  const expires = now.getTime() + TICKET_SECONDS * 1000;
  await env.RELAY_STATE.put(`ticket:${ticket}`, JSON.stringify({ issue, expires }), { expirationTtl: TICKET_SECONDS });
  return ticket;
}

/** Takes a ticket (it works once); returns its issue number, or null. */
async function takeTicket(env, ticket, now) {
  if (typeof ticket !== "string" || !/^[0-9a-f-]{36}$/.test(ticket)) return null;
  const key = `ticket:${ticket}`;
  const saved = await env.RELAY_STATE.get(key);
  if (!saved) return null;
  await env.RELAY_STATE.delete(key);
  const { issue, expires } = JSON.parse(saved);
  return Number.isInteger(issue) && now.getTime() <= expires ? issue : null;
}

/**
 * Handles one request. `deps.fetch` is the outgoing fetch (stubbed in tests), `deps.now` the clock.
 */
export async function handle(request, env, deps = {}) {
  const fetchImpl = deps.fetch ?? fetch;
  const now = deps.now ? deps.now() : new Date();
  const { pathname } = new URL(request.url);
  if (request.method !== "POST") return json(405, { error: "POST only" });
  if (pathname !== "/report" && pathname !== "/media") return json(404, { error: "not found" });
  if (!env.ISSUES_TOKEN || !env.ISSUE_REPO || !env.MEDIA_TOKEN || !env.MEDIA_REPO) return json(503, { error: "relay not set up" });

  // No rate limit or state binding: refuse rather than run without a per-IP limit and a daily total.
  if (!env.REPORT_LIMIT || !env.RELAY_STATE) return json(503, { error: "relay not set up" });
  const ip = request.headers.get("cf-connecting-ip") ?? "unknown";
  const { success } = await env.REPORT_LIMIT.limit({ key: `${pathname}:${ip}` });
  if (!success) return json(429, { error: "too many reports, wait a minute" });

  const { value, tooBig, bad, noLength, wrongType } = await readJson(request);
  if (noLength) return json(411, { error: "content-length is needed" });
  if (wrongType) return json(415, { error: "send application/json" });
  if (tooBig) return json(413, { error: "too big" });
  if (bad || typeof value !== "object" || value === null) return json(400, { error: "not JSON" });

  try {
    if (pathname === "/media") {
      if (!isPng(value.png)) return json(400, { error: "not a PNG" });
      const issue = await takeTicket(env, value.ticket, now);
      if (issue === null) return json(403, { error: "no valid upload ticket" });
      if (!(await underDailyCap(env, pathname, now))) return json(429, { error: "the daily limit is reached, try tomorrow" });
      const url = await uploadPng(env, fetchImpl, value.png, now);
      const res = await github(fetchImpl, env.ISSUES_TOKEN, `https://api.github.com/repos/${env.ISSUE_REPO}/issues/${issue}/comments`, "POST", {
        body: `### Screenshot\n\n![Screenshot of the dawsu! window](${url})\n`,
      });
      if (res.status !== 201) return json(502, { error: `GitHub said ${res.status}` });
      return json(201, { url });
    }

    const label = KIND_LABEL[value.kind];
    const title = typeof value.title === "string" ? value.title.trim() : "";
    const body = typeof value.body === "string" ? value.body : "";
    if (!label || !title) return json(400, { error: "kind and title are needed" });
    // Counted in characters (code points), as the app and GitHub count them.
    if ([...title].length > LIMITS.title || [...body].length > LIMITS.body) return json(413, { error: "too big" });
    if (value.screenshot != null && typeof value.screenshot !== "boolean") return json(400, { error: "screenshot is true or false" });
    if (!(await underDailyCap(env, pathname, now))) return json(429, { error: "the daily limit is reached, try tomorrow" });

    const res = await github(fetchImpl, env.ISSUES_TOKEN, `https://api.github.com/repos/${env.ISSUE_REPO}/issues`, "POST", {
      title: quietMentions(stripUserNames(title)),
      body: quietMentions(stripUserNames(body)),
      labels: [label, "from-helper", "anonymous"],
    });
    if (res.status !== 201) return json(502, { error: `GitHub said ${res.status}` });
    const issue = await res.json();
    const answer = { url: issue.html_url, number: issue.number };
    if (value.screenshot === true) answer.upload_ticket = await newTicket(env, issue.number, now);
    return json(201, answer);
  } catch {
    return json(502, { error: "GitHub could not be reached" });
  }
}

export default {
  fetch(request, env) {
    return handle(request, env);
  },
};
